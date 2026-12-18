use super::parse_cli_line;
use super::QueryEvent;

fn args_of(options: &super::QueryOptions) -> Vec<String> {
    super::command(options)
        .unwrap()
        .as_std()
        .get_args()
        .map(|a| a.to_str().unwrap().to_owned())
        .collect()
}

/// BNLE-83: a bruh's private folders reach Codex as a named permission
/// profile, never with `--sandbox`, which would override it.
#[test]
fn hidden_folders_run_on_a_named_profile_instead_of_the_sandbox_flag() {
    use super::super::types::{ApprovalPolicy, CodexAccess, SandboxMode};
    let folders: Vec<std::path::PathBuf> = vec![
        "/data/core/imports".into(),
        "/Users/a/Library/Application Support/x \"y\"".into(),
        "/data/bruhs/*/browser/".into(),
    ];
    for (sandbox, parent) in [
        (SandboxMode::ReadOnly, ":read-only"),
        (SandboxMode::WorkspaceWrite, ":workspace"),
    ] {
        let mut options = super::QueryOptions::new("hi");
        options.access = CodexAccess::Sandboxed {
            sandbox,
            approval: ApprovalPolicy::Never,
        };
        options.deny_read = folders.clone();
        let args = args_of(&options);
        assert!(!args.iter().any(|a| a.starts_with("--sandbox")), "{args:?}");
        assert!(
            args.iter()
                .any(|a| a == "--config=default_permissions=\"bruhs_hidden\""),
            "{args:?}"
        );
        let expected = format!(
            "--config=permissions.bruhs_hidden={{extends=\"{parent}\", filesystem={{\
                 \"/data/core/imports\"=\"none\", \
                 \"/Users/a/Library/Application Support/x \\\"y\\\"\"=\"none\", \
                 \"/data/bruhs/*/browser\"=\"none\", \
                 \"/data/bruhs/*/browser/**\"=\"none\"}}, \
                 network={{enabled=false}}}}"
        );
        assert!(args.contains(&expected), "{expected}\n{args:?}");
        // The profile comes before `exec`, as every global override does.
        let exec = args.iter().position(|a| a == "exec").unwrap();
        let profile = args.iter().position(|a| *a == expected).unwrap();
        assert!(profile < exec);

        options.deny_read.clear();
        let args = args_of(&options);
        assert!(args.contains(&format!("--sandbox={}", sandbox.as_str())));
        assert!(!args.iter().any(|a| a.contains("bruhs_hidden")), "{args:?}");
    }
    // No sandbox to narrow: nothing is added.
    let mut options = super::QueryOptions::new("hi");
    options.access = CodexAccess::DangerouslyUnsandboxed;
    options.deny_read = folders;
    assert!(!args_of(&options).iter().any(|a| a.contains("bruhs_hidden")));
}

/// A folder TOML can't name stops the turn rather than run it unhidden.
#[cfg(unix)]
#[test]
fn a_folder_that_is_not_utf8_stops_the_turn() {
    use std::os::unix::ffi::OsStrExt;
    let mut options = super::QueryOptions::new("hi");
    options.deny_read = vec![std::path::PathBuf::from(std::ffi::OsStr::from_bytes(
        b"/data/\xff",
    ))];
    assert!(super::command(&options).is_none());
    assert!(matches!(
        super::query(options),
        Err(super::Error::InvalidDenyReadPath)
    ));
}

/// The profile the turn gets keeps the installed CLI's own sandbox out
/// of a hidden folder while the rest still reads (and, for
/// workspace-write, writes in the workspace only). Run by hand:
/// `cargo test -p bruhs-core codex_keeps_out -- --ignored`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs the installed codex CLI (0.175 or later)"]
fn codex_keeps_out_of_hidden_folders_in_its_sandbox() {
    use super::super::types::SandboxMode;
    let root = bruhs_os::temp::tempdir().unwrap();
    let root = std::fs::canonicalize(root.path()).unwrap();
    let (hidden, work) = (root.join("imports"), root.join("work"));
    std::fs::create_dir_all(hidden.join("batch")).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(hidden.join("batch/batch.json"), "canary").unwrap();
    std::fs::write(work.join("open.txt"), "open").unwrap();
    // Every bruh's browser profile, by pattern.
    let profiles = root.join("bruhs/*/browser");
    std::fs::create_dir_all(root.join("bruhs/b1/browser")).unwrap();
    std::fs::write(root.join("bruhs/b1/browser/Cookies"), "cookie").unwrap();
    std::fs::write(root.join("bruhs/b1/notes.md"), "notes").unwrap();
    for sandbox in [SandboxMode::ReadOnly, SandboxMode::WorkspaceWrite] {
        let profile = super::hidden_profile(sandbox, &[hidden.clone(), profiles.clone()]).unwrap();
        let run = |script: &str| {
            std::process::Command::new("codex")
                .args(["sandbox", "--permission-profile", super::HIDDEN_PROFILE])
                .arg("--cd")
                .arg(&work)
                .arg(format!(
                    "--config=permissions.{}={profile}",
                    super::HIDDEN_PROFILE
                ))
                .args(["--", "/bin/sh", "-c", script])
                .output()
                .unwrap()
        };
        let read = run(&format!(
            "cat {}",
            hidden.join("batch/batch.json").display()
        ));
        assert!(!read.status.success(), "{sandbox:?} read the hidden file");
        assert!(!String::from_utf8_lossy(&read.stdout).contains("canary"));
        let list = run(&format!("ls {}", hidden.display()));
        assert!(
            !list.status.success(),
            "{sandbox:?} listed the hidden folder"
        );
        let open = run("cat open.txt");
        assert_eq!(String::from_utf8_lossy(&open.stdout), "open", "{sandbox:?}");
        let cookie = run(&format!(
            "cat {}",
            root.join("bruhs/b1/browser/Cookies").display()
        ));
        assert!(
            !cookie.status.success(),
            "{sandbox:?} read a browser profile"
        );
        let notes = run(&format!("cat {}", root.join("bruhs/b1/notes.md").display()));
        assert_eq!(
            String::from_utf8_lossy(&notes.stdout),
            "notes",
            "{sandbox:?}"
        );
        let write = run("echo x > written.txt");
        assert_eq!(
            write.status.success(),
            sandbox == SandboxMode::WorkspaceWrite,
            "{sandbox:?}"
        );
        let _ = std::fs::remove_file(work.join("written.txt"));
        let into_hidden = run(&format!("echo x > {}", hidden.join("x").display()));
        assert!(
            !into_hidden.status.success(),
            "{sandbox:?} wrote the hidden folder"
        );
    }
}

#[test]
fn fresh_and_resumed_turns_attach_each_image_to_the_selected_command() {
    use super::{QueryOptions, Session};
    for session in [Session::Ephemeral, Session::Resume("id".into())] {
        let mut options = QueryOptions::new("name this");
        options.session = session.clone();
        options.images = vec!["/tmp/a b.png".into(), "/tmp/c.png".into()];
        let cmd = super::command(&options).unwrap();
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_str().unwrap())
            .collect();
        let end = if matches!(session, Session::Resume(_)) {
            vec![
                "resume",
                "--image=/tmp/a b.png",
                "--image=/tmp/c.png",
                "--",
                "id",
                "-",
            ]
        } else {
            vec!["--image=/tmp/a b.png", "--image=/tmp/c.png", "--", "-"]
        };
        assert!(args.ends_with(&end));
    }
}

#[test]
fn parse_cli_line_should_emit_init_when_thread_starts() {
    let line = r#"{"type":"thread.started","thread_id":"thread_123"}"#;

    let event = parse_cli_line(line);

    assert!(matches!(event, QueryEvent::Init { thread_id } if thread_id == "thread_123"));
}

#[test]
fn parse_cli_line_should_emit_text_when_agent_message_completes() {
    let line =
        r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"pong"}}"#;

    let event = parse_cli_line(line);

    assert!(matches!(event, QueryEvent::Text(text) if text == "pong"));
}

#[test]
fn parse_cli_line_should_emit_tool_call_when_command_starts() {
    let line = r#"{"type":"item.started","item":{"id":"item_0","type":"command_execution","command":"/bin/zsh -lc pwd","aggregated_output":"","exit_code":null,"status":"in_progress"}}"#;

    let event = parse_cli_line(line);

    assert!(
        matches!(event, QueryEvent::ToolCall { id, tool, input } if id == "item_0" && tool == "Bash" && input["command"] == "/bin/zsh -lc pwd")
    );
}

#[test]
fn parse_cli_line_should_emit_tool_result_when_command_completes() {
    let line = r#"{"type":"item.completed","item":{"id":"item_0","type":"command_execution","command":"/bin/zsh -lc pwd","aggregated_output":"/repo\n","exit_code":0,"status":"completed"}}"#;

    let event = parse_cli_line(line);

    assert!(
        matches!(event, QueryEvent::ToolResult { tool_use_id, content, is_error } if tool_use_id == "item_0" && content == "/repo\n" && !is_error)
    );
}

#[test]
fn file_changes_pair_even_without_a_start_event() {
    for has_start in [true, false] {
        let mut pending = std::collections::HashSet::new();
        let mut json = serde_json::json!({"type":"item.started","item":{"id":"patch","type":"file_change","changes":[{"kind":"update","path":"a.rs"}]}});
        let mut events = vec![];
        if has_start {
            events.extend(super::file_change_events(&json, &mut pending).unwrap());
        }
        json["type"] = "item.completed".into();
        events.extend(super::file_change_events(&json, &mut pending).unwrap());
        assert!(
            matches!(events.as_slice(), [QueryEvent::ToolCall { id, .. }, QueryEvent::ToolResult { tool_use_id, content, .. }] if id == tool_use_id && content == "update a.rs")
        );
    }
}

#[test]
fn mcp_calls_keep_the_server_tool_and_literal_arguments() {
    let line = r#"{"type":"item.started","item":{"id":"item_1","type":"mcp_tool_call","server":"bruhs_secrets","tool":"request_secret","arguments":{"name":"Diagnostic","env_var":"SMOKE_CREDENTIAL","command":["/usr/bin/true"]},"result":null,"error":null,"status":"in_progress"}}"#;
    assert!(
        matches!(parse_cli_line(line), QueryEvent::ToolCall { id, tool, input }
            if id == "item_1" && tool == "mcp__bruhs_secrets__request_secret"
            && input["command"] == serde_json::json!(["/usr/bin/true"]))
    );
}

#[test]
fn mcp_text_results_and_operation_errors_reach_the_transcript() {
    for (status, code, is_error) in [("completed", 0, false), ("completed", 41, true)] {
        let content = serde_json::json!({"status":status,"exit_code":code}).to_string();
        let line = serde_json::json!({
            "type":"item.completed", "item": {
                "id":"item_1", "type":"mcp_tool_call", "status":"completed", "error":null,
                "result":{"content":[{"type":"text","text":content}],"isError":is_error}
            }
        })
        .to_string();
        assert!(
            matches!(parse_cli_line(&line), QueryEvent::ToolResult { tool_use_id, content: actual, is_error: failed }
                if tool_use_id == "item_1" && actual == content && failed == is_error)
        );
    }
}

#[test]
fn mcp_approval_denials_are_tool_failures() {
    let line = r#"{"type":"item.completed","item":{"id":"item_1","type":"mcp_tool_call","server":"bruhs_secrets","tool":"request_secret","result":null,"error":{"message":"MCP tool call requires approval, but approval policy is never"},"status":"failed"}}"#;
    assert!(
        matches!(parse_cli_line(line), QueryEvent::ToolResult { tool_use_id, content, is_error }
            if tool_use_id == "item_1" && content == "MCP tool call requires approval, but approval policy is never" && is_error)
    );
}

#[test]
fn turn_failed_reason_is_plain_text() {
    let nested =
        r#"{"type":"turn.failed","error":{"message":"stream disconnected before completion"}}"#;
    assert!(
        matches!(parse_cli_line(nested), QueryEvent::Error(m) if m == "stream disconnected before completion")
    );
    let bare = r#"{"type":"turn.failed","error":"quota exceeded"}"#;
    assert!(matches!(parse_cli_line(bare), QueryEvent::Error(m) if m == "quota exceeded"));
    let unknown = r#"{"type":"turn.failed"}"#;
    assert!(matches!(parse_cli_line(unknown), QueryEvent::Error(m) if m == "Codex turn failed"));
}

#[test]
fn top_level_error_events_are_stream_errors() {
    let line = r#"{"type":"error","message":"Reconnecting... waiting for network"}"#;
    assert!(
        matches!(parse_cli_line(line), QueryEvent::StreamError(m) if m == "Reconnecting... waiting for network")
    );
}

#[test]
fn parse_cli_line_should_emit_usage_when_turn_completes() {
    let line = r#"{"type":"turn.completed","usage":{"input_tokens":10,"cached_input_tokens":4,"output_tokens":3,"reasoning_output_tokens":1}}"#;

    let event = parse_cli_line(line);

    assert!(
        matches!(event, QueryEvent::Usage(usage) if usage.input_tokens == 10 && usage.cached_input_tokens == 4 && usage.output_tokens == 3 && usage.reasoning_output_tokens == 1)
    );
}
