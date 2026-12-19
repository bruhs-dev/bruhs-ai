use super::*;
use serde_json::json;

struct Call {
    tool: &'static str,
    input: Value,
    output: Option<&'static str>,
    is_error: bool,
}

impl ToolCallView for Call {
    fn tool_name(&self) -> &str {
        self.tool
    }
    fn input(&self) -> &Value {
        &self.input
    }
    fn has_output(&self) -> bool {
        self.output.is_some()
    }
    fn is_error(&self) -> bool {
        self.is_error
    }
}

fn call(tool: &'static str, input: Value, output: Option<&'static str>, is_error: bool) -> Call {
    Call {
        tool,
        input,
        output,
        is_error,
    }
}

#[test]
fn labels_use_tense_and_relative_paths() {
    let c = call(
        "Read",
        json!({"file_path":"/repo/src/main.rs"}),
        None,
        false,
    );
    assert_eq!(
        tool_label(&c, ToolState::Running, Some("/repo")),
        "Reading src/main.rs"
    );
    assert_eq!(
        tool_label(&c, ToolState::Done, Some("/repo")),
        "Read src/main.rs"
    );
    assert_eq!(
        tool_label(&c, ToolState::Done, Some("/other")),
        "Read /repo/src/main.rs"
    );
    let b = call(
        "Bash",
        json!({"command":"/bin/zsh -lc 'cargo test --all'"}),
        Some(""),
        false,
    );
    assert_eq!(tool_label(&b, ToolState::Done, None), "Ran cargo");
    let g = call("Grep", json!({"pattern":"TODO"}), Some(""), false);
    assert_eq!(tool_label(&g, ToolState::Done, None), "Searched TODO");
    let w = call(
        "WebFetch",
        json!({"url":"https://docs.rs/leptos/latest"}),
        None,
        false,
    );
    assert_eq!(tool_label(&w, ToolState::Running, None), "Fetching docs.rs");
    let m = call("mcp__linear__create_issue", json!({}), Some(""), false);
    assert_eq!(
        tool_label(&m, ToolState::Done, None),
        "Used create_issue (linear)"
    );
    let e = call("Bash", json!({"command":""}), Some(""), false);
    assert_eq!(tool_label(&e, ToolState::Done, None), "Ran a command");
}

#[test]
fn other_tools_have_their_own_phrases() {
    let label = |tool, input| tool_label(&call(tool, input, None, false), ToolState::Done, None);
    assert_eq!(
        label("Task", json!({"description":"triage"})),
        "Ran agent: triage"
    );
    assert_eq!(label("Agent", json!({})), "Delegated to an agent");
    assert_eq!(label("TodoWrite", json!({})), "Updated todos");
    assert_eq!(label("AskUserQuestion", json!({})), "Asked a question");
    assert_eq!(label("Skill", json!({"skill":"pdf"})), "Loaded skill pdf");
    assert_eq!(
        label("WebSearch", json!({"query":"leptos"})),
        "Searched the web for leptos"
    );
    assert_eq!(label("WebSearch", json!({})), "Searched the web");
    assert_eq!(label("mcp__bruhs", json!({})), "Used bruhs");
    assert_eq!(label("Frobnicate", json!({})), "Used Frobnicate");
    assert_eq!(
        label("NotebookEdit", json!({"notebook_path":"/n.ipynb"})),
        "Edited /n.ipynb"
    );
    assert_eq!(label("Read", json!({})), "Read");
    assert_eq!(
        label("invoke_subagent", json!({"Role": "Codebase Researcher"})),
        "Started subagent: Codebase Researcher"
    );
    assert_eq!(
        label("swarm", json!({"action": "add", "name": "builder"})),
        "Added swarm worker builder"
    );
    assert_eq!(
        label("swarm", json!({"action": "status"})),
        "Checked swarm status"
    );
    assert_eq!(
        label("swarm", json!({"action": "kill", "name": "builder"})),
        "Stopped swarm worker builder"
    );
    assert_eq!(
        label("run_workflow", json!({"Description": "Audit crates"})),
        "Ran workflow: Audit crates"
    );
}

#[test]
fn bash_program_strips_wrappers() {
    assert_eq!(bash_program("cd /x && FOO=1 npm test"), "npm");
    assert_eq!(bash_program("git status"), "git");
    assert_eq!(bash_program("sh -c \"ls -la\""), "ls");
    assert_eq!(bash_program("/bin/zsh -lc pwd"), "pwd");
    assert_eq!(bash_program("sudo /usr/bin/apt install x"), "apt");
    assert_eq!(bash_program("cd /x"), "cd");
    assert_eq!(bash_program("  bash -c 'make'"), "make");
    assert_eq!(bash_program(""), "");
}

#[test]
fn unwrap_shell_leaves_non_wrappers_alone() {
    assert_eq!(unwrap_shell("sh -c 'ls'"), "ls");
    assert_eq!(unwrap_shell("python -c 'x'"), "python -c 'x'");
    assert_eq!(unwrap_shell("bash --login"), "bash --login");
    assert_eq!(unwrap_shell("ls"), "ls");
}

#[test]
fn tool_state_reflects_output_and_streaming() {
    let done = call("Read", json!({}), Some("x"), false);
    assert_eq!(tool_state(&done, true), ToolState::Done);
    let err = call("Read", json!({}), Some("x"), true);
    assert_eq!(tool_state(&err, false), ToolState::Error);
    let pending = call("Read", json!({}), None, false);
    assert_eq!(tool_state(&pending, true), ToolState::Running);
    assert_eq!(tool_state(&pending, false), ToolState::Interrupted);
}

#[test]
fn work_summary_counts_by_verb() {
    let kinds = [
        ToolKind::Read,
        ToolKind::Read,
        ToolKind::Edit,
        ToolKind::Bash,
    ];
    assert_eq!(
        work_summary(&kinds),
        "Read 2 files, edited 1 file and ran 1 command"
    );
    assert_eq!(work_summary(&kinds[..1]), "Read 1 file");
    assert_eq!(
        work_summary(&[ToolKind::Write, ToolKind::Edit, ToolKind::Web]),
        "Edited 2 files and searched 1 time"
    );
    assert_eq!(
        work_summary(&[ToolKind::Other, ToolKind::Other]),
        "Used 2 tools"
    );
    assert_eq!(work_summary(&[]), "");
}

#[test]
fn relative_path_handles_root_edge_cases() {
    assert_eq!(relative_path("/r/a.rs", Some("/r/")), "a.rs");
    assert_eq!(relative_path("/r", Some("/r")), ".");
    assert_eq!(relative_path("/rx/a.rs", Some("/r")), "/rx/a.rs");
    assert_eq!(relative_path("a.rs", None), "a.rs");
    assert_eq!(relative_path("/a.rs", Some("/")), "/a.rs");
}
