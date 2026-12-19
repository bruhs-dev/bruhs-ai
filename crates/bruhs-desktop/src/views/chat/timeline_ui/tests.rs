use super::{
    changed_files, tool_label, tool_state, transcript_fixture_messages, work_summary,
    working_label, DesktopToolCall, ToolKind, ToolState,
};
use gpui::{div, prelude::*, Context, Render, TestAppContext, Window};
use serde_json::json;

#[gpui::test]
fn motion_preference_replaces_live_animation_without_losing_label(cx: &mut TestAppContext) {
    struct Status;
    impl Render for Status {
        fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
            div().child(super::shimmer_text(
                "status",
                "Thinking — 準備中".into(),
                cx,
            ))
        }
    }
    let (_, visual) = cx.add_window_view(|_, _| Status);
    visual.run_until_parked();
    assert!(visual.debug_bounds("live-status-static").is_some());
    assert!(visual.debug_bounds("live-status-animated").is_none());
    let static_bounds = visual.debug_bounds("live-status-static").unwrap();

    visual.update(|_, cx| crate::motion::set_reduced_motion(false, cx));
    visual.run_until_parked();
    assert!(visual.debug_bounds("live-status-static").is_none());
    assert_eq!(
        visual.debug_bounds("live-status-animated"),
        Some(static_bounds)
    );

    visual.update(|_, cx| crate::motion::set_reduced_motion(true, cx));
    visual.run_until_parked();
    assert!(visual.debug_bounds("live-status-animated").is_none());
    assert_eq!(
        visual.debug_bounds("live-status-static"),
        Some(static_bounds)
    );
}

fn call(tool: &str, input: serde_json::Value, output: Option<&str>) -> DesktopToolCall {
    DesktopToolCall {
        text_offset: None,
        id: "c".into(),
        tool: tool.into(),
        input,
        output: output.map(Into::into),
        is_error: false,
    }
}

#[test]
fn labels_use_tense_and_relative_paths() {
    let c = call("Read", json!({"file_path":"/repo/src/main.rs"}), None);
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
    );
    assert_eq!(tool_label(&b, ToolState::Done, None), "Ran cargo");
    let g = call("Grep", json!({"pattern":"TODO"}), Some(""));
    assert_eq!(tool_label(&g, ToolState::Done, None), "Searched TODO");
    let m = call("mcp__linear__create_issue", json!({}), Some(""));
    assert_eq!(
        tool_label(&m, ToolState::Done, None),
        "Used create_issue (linear)"
    );
}

#[test]
fn tool_state_reflects_output_and_streaming() {
    let done = call("Read", json!({}), Some("x"));
    assert_eq!(tool_state(&done, true), ToolState::Done);
    let pending = call("Read", json!({}), None);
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
    assert_eq!(work_summary(&[]), "");
}

#[test]
fn fixture_changed_files_match_the_web_card() {
    let root = "/repo";
    let messages = transcript_fixture_messages(root);
    let files = changed_files(&messages[1].tool_calls, Some(root));
    let summary: Vec<(String, bool, usize, usize)> = files
        .iter()
        .map(|f| (f.path.clone(), f.added, f.additions, f.deletions))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("bruhs-cli/src/tasks.rs".to_string(), false, 5, 1),
            ("bruhs-cli/src/json.rs".to_string(), true, 7, 0),
        ]
    );
    // The live turn's Edit has no output yet, so it is not counted.
    assert!(changed_files(&messages[5].tool_calls, Some(root)).is_empty());
}

#[test]
fn working_and_path_helpers_match_web() {
    assert_eq!(working_label(12_400.0), "Working for 12s");
    assert_eq!(working_label(90_000.0), "Working for 1m 30s");
}
