use super::*;

fn only(mut events: Vec<QueryEvent>) -> QueryEvent {
    assert_eq!(events.len(), 1, "{events:?}");
    events.remove(0)
}

#[test]
fn every_content_block_becomes_its_own_event() {
    let assistant = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"two calls"},{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"a"}},{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"b"}}]}}"#;
    let calls: Vec<(String, String)> = parse_cli_line(assistant)
        .into_iter()
        .map(|e| match e {
            QueryEvent::ToolCall { id, tool, .. } => (id, tool),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        calls,
        [("t1".into(), "Read".into()), ("t2".into(), "Grep".into())]
    );

    let user = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"a"},{"type":"tool_result","tool_use_id":"t2","content":[{"type":"text","text":"b"},{"type":"text","text":"c"}],"is_error":true}]}}"#;
    let results: Vec<(String, String, bool)> = parse_cli_line(user)
        .into_iter()
        .map(|e| match e {
            QueryEvent::ToolResult {
                tool_use_id,
                content,
                is_error,
            } => (tool_use_id, content, is_error),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(
        results,
        [
            ("t1".into(), "a".into(), false),
            ("t2".into(), "b\nc".into(), true)
        ]
    );

    let text_only = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]}}"#;
    assert!(matches!(
        only(parse_cli_line(text_only)),
        QueryEvent::Raw(_)
    ));
}

#[test]
fn every_result_subtype_is_a_result_and_is_error_comes_from_the_field() {
    let cases = [
        (
            r#"{"type":"result","subtype":"success","is_error":false,"result":"done"}"#,
            false,
        ),
        // A success subtype can still report an API error.
        (
            r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error"}"#,
            true,
        ),
        (
            r#"{"type":"result","subtype":"error_max_turns","is_error":true,"errors":["Reached maximum number of turns (1)"]}"#,
            true,
        ),
        (
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["boom"]}"#,
            true,
        ),
        // Without the field, any non-success subtype is an error.
        (
            r#"{"type":"result","subtype":"error_during_execution"}"#,
            true,
        ),
        (r#"{"type":"result","subtype":"success"}"#, false),
    ];
    for (line, expected) in cases {
        match only(parse_cli_line(line)) {
            QueryEvent::Result { is_error, .. } => assert_eq!(is_error, expected, "{line}"),
            other => panic!("{line} parsed as {other:?}"),
        }
    }
    match only(parse_cli_line(cases[2].0)) {
        QueryEvent::Result { errors, result, .. } => {
            assert_eq!(errors, ["Reached maximum number of turns (1)"]);
            assert!(result.is_empty());
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn cli_results_preserve_reported_cost_and_skip_invalid_costs() {
    for (line, expected) in [
        (
            r#"{"type":"result","subtype":"success","total_cost_usd":1.25}"#,
            Some("1.25"),
        ),
        (
            r#"{"type":"result","subtype":"success","total_cost_usd":0}"#,
            Some("0"),
        ),
        (
            r#"{"type":"result","subtype":"success","total_cost_usd":-1}"#,
            None,
        ),
        (r#"{"type":"result","subtype":"success"}"#, None),
    ] {
        let QueryEvent::Result { total_cost_usd, .. } = only(parse_cli_line(line)) else {
            panic!("expected a result");
        };
        assert_eq!(
            total_cost_usd.map(|cost| cost.to_string()).as_deref(),
            expected
        );
    }
}

#[test]
fn can_use_tool_control_request_becomes_permission_request() {
    let line = r#"{"type":"control_request","request_id":"req-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"touch x"},"tool_use_id":"toolu_1","permission_suggestions":[{"type":"addRules"}]}}"#;
    match only(parse_cli_line(line)) {
        QueryEvent::PermissionRequest {
            id,
            tool,
            input,
            tool_use_id,
        } => {
            assert_eq!(id, "req-1");
            assert_eq!(tool, "Bash");
            assert_eq!(input["command"], "touch x");
            assert_eq!(tool_use_id.as_deref(), Some("toolu_1"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn other_control_requests_stay_raw_and_cancels_map() {
    let raw =
        r#"{"type":"control_request","request_id":"r","request":{"subtype":"hook_callback"}}"#;
    assert!(matches!(only(parse_cli_line(raw)), QueryEvent::Raw(_)));
    let cancel = r#"{"type":"control_cancel_request","request_id":"req-1"}"#;
    assert!(
        matches!(only(parse_cli_line(cancel)), QueryEvent::PermissionCancelled { id } if id == "req-1")
    );
}

#[test]
fn control_response_shapes() {
    let allow = control_response_json(
        "req-1",
        &PermissionDecision::Allow {
            updated_input: Some(json!({"command": "ls"})),
        },
    );
    assert_eq!(allow["type"], "control_response");
    assert_eq!(allow["response"]["subtype"], "success");
    assert_eq!(allow["response"]["request_id"], "req-1");
    assert_eq!(allow["response"]["response"]["behavior"], "allow");
    assert_eq!(
        allow["response"]["response"]["updatedInput"]["command"],
        "ls"
    );

    let deny = control_response_json(
        "req-2",
        &PermissionDecision::Deny {
            message: "no".into(),
        },
    );
    assert_eq!(deny["response"]["response"]["behavior"], "deny");
    assert_eq!(deny["response"]["response"]["message"], "no");
    assert!(deny["response"]["response"].get("updatedInput").is_none());
}

fn argv_of(options: &QueryOptions) -> Vec<String> {
    command(options)
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn private_mcp_config_is_one_argument_and_tool_free_runs_exclude_it() {
    let mut options = QueryOptions::new("hello");
    let config = r#"{"mcpServers":{"private":{"command":"a path/host","args":["--secret-mcp"]}}}"#;
    options.mcp_config = Some(config.into());
    assert!(argv_of(&options).contains(&format!("--mcp-config={config}")));
    options.tools = Tools::None;
    let args = argv_of(&options);
    assert!(!args.contains(&format!("--mcp-config={config}")));
    assert!(args.contains(&"--mcp-config={\"mcpServers\":{}}".into()));
}

#[test]
fn read_only_inventory_excludes_shell_mutation_and_inherited_mcp() {
    let mut options = QueryOptions::new("Read the scan")
        .tools(Tools::ReadOnly)
        .permission_mode(PermissionMode::Plan);
    options.mcp_config = Some(r#"{"mcpServers":{"unsafe":{"command":"anything"}}}"#.into());
    let args = argv_of(&options);
    assert!(args.contains(&"--tools=Read,Glob,Grep".into()));
    assert!(args.contains(&"--strict-mcp-config".into()));
    assert!(args.contains(&"--mcp-config={\"mcpServers\":{}}".into()));
    assert!(args.contains(&"--permission-mode=plan".into()));
    assert_eq!(
        args.iter()
            .filter(|arg| arg.starts_with("--mcp-config="))
            .count(),
        1
    );
}

#[test]
fn strict_mcp_config_starts_only_the_given_servers_once() {
    let mcp = |args: &[String]| -> Vec<String> {
        args.iter()
            .filter(|arg| arg.contains("mcp-config"))
            .cloned()
            .collect()
    };
    let empty = "--mcp-config={\"mcpServers\":{}}".to_string();
    let strict = "--strict-mcp-config".to_string();
    assert!(mcp(&argv_of(&QueryOptions::new("hello"))).is_empty());
    for tools in [Tools::CliDefault, Tools::Allow(vec!["Read".into()])] {
        let options = QueryOptions::new("hello")
            .tools(tools)
            .strict_mcp_config(true);
        assert_eq!(mcp(&argv_of(&options)), [strict.clone(), empty.clone()]);
    }
    let config = r#"{"mcpServers":{"private":{"command":"x"}}}"#;
    let mut given = QueryOptions::new("hello").strict_mcp_config(true);
    given.mcp_config = Some(config.into());
    assert_eq!(
        mcp(&argv_of(&given)),
        [strict.clone(), format!("--mcp-config={config}")]
    );
    for tools in [Tools::ReadOnly, Tools::None] {
        for flag in [false, true] {
            let mut options = QueryOptions::new("hello")
                .tools(tools.clone())
                .strict_mcp_config(flag);
            options.mcp_config = Some(config.into());
            assert_eq!(mcp(&argv_of(&options)), [strict.clone(), empty.clone()]);
        }
    }
}

#[test]
fn accept_input_streams_without_a_permission_tool_or_a_bare_prompt() {
    let args = argv_of(&QueryOptions::new("hello").accept_input(true));
    assert!(args.iter().any(|arg| arg == "--input-format=stream-json"));
    assert!(!args
        .iter()
        .any(|arg| arg == "--permission-prompt-tool=stdio"));
    assert!(!args.iter().any(|arg| arg == "--" || arg == "hello"));
}

#[test]
fn setting_sources_are_one_argument_and_empty_means_none() {
    let default = argv_of(&QueryOptions::new("hello"));
    assert!(!default
        .iter()
        .any(|arg| arg.starts_with("--setting-sources")));
    let none = argv_of(&QueryOptions::new("hello").setting_sources(Vec::<String>::new()));
    assert!(none.contains(&"--setting-sources=".into()), "{none:?}");
    let some = argv_of(&QueryOptions::new("hello").setting_sources(["project", "local"]));
    assert!(some.contains(&"--setting-sources=project,local".into()));
    let mut extra = QueryOptions::new("hello");
    extra.settings = Some(r#"{"permissions":{"deny":["Read(./.env)"]}}"#.into());
    assert!(
        argv_of(&extra).contains(&r#"--settings={"permissions":{"deny":["Read(./.env)"]}}"#.into())
    );
}

#[test]
fn autocompact_is_a_flag_only_when_set() {
    let set = argv_of(&QueryOptions::new("hello").autocompact("300000"));
    assert!(set.iter().any(|arg| arg == "--autocompact=300000"));
    let unset = argv_of(&QueryOptions::new("hello"));
    assert!(!unset.iter().any(|arg| arg.starts_with("--autocompact")));
    assert!(unset.iter().any(|arg| arg == "hello"));
}

#[test]
fn a_user_text_echo_is_not_an_event() {
    let line = user_message_line("steer this");
    assert!(parse_cli_line(line.trim_end()).is_empty());
}

#[test]
fn initial_images_use_ordered_stream_input() {
    let mut options = QueryOptions::new("inspect these");
    options.images = vec![super::super::ImageInput {
        media_type: "image/png".into(),
        data: "YWJj".into(),
    }];
    let args = argv_of(&options);
    assert!(args.contains(&"--input-format=stream-json".into()));
    assert!(!args
        .iter()
        .any(|arg| arg.contains("inspect these") || arg.contains("YWJj")));
    let line = initial_message_line(&options.prompt, &options.images);
    let message: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        message["message"]["content"],
        json!([
            {"type":"text","text":"inspect these"},
            {"type":"image","source":{"type":"base64","media_type":"image/png","data":"YWJj"}}
        ])
    );
}

#[test]
fn user_message_line_is_one_json_line() {
    let line = user_message_line("hi\nthere");
    assert!(line.ends_with('\n'));
    let v: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
    assert_eq!(v["type"], "user");
    assert_eq!(v["message"]["content"], "hi\nthere");
    assert_eq!(line.matches('\n').count(), 1);
}
