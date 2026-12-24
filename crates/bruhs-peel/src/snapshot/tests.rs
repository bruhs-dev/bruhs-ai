use super::{toggle_row, *};
use peel::{Control, Input, Session};
use serde_json::json;

fn transcript(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, reveals, .. } = &ui.node("reply").expect("visible reply").control
    else {
        panic!("expected transcript")
    };
    super::prose(text, reveals)
}

fn fold_open(ui: &Session<Sidebar>) -> Option<bool> {
    let Control::Document { text, .. } = &ui.node("reply").expect("visible reply").control else {
        panic!("expected transcript")
    };
    text.runs()
        .iter()
        .find_map(|run| match run.paragraph?.decoration? {
            TextDecoration::Disclosure { open, .. } => Some(open),
            _ => None,
        })
}

#[test]
fn sidebar_loads_the_desktop_compatibility_fixture_and_restores_message_states() {
    let bytes =
        include_bytes!("../../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");
    let now = EpochMs::new(1_757_000_001_600).unwrap();
    let model = decode(bytes, now).unwrap();
    assert_eq!(model.current, "thread-a");
    assert_eq!(model.groups.pinned, ["thread-a"]);
    assert_eq!(model.groups.settled, ["thread-b"]);
    assert!(model.threads.values().all(|t| t.reply.text.get().is_none()));
    let mut ui = Session::new(model, 1280., 800.);
    let original = transcript(&ui);
    assert_eq!(
        original,
        "hello\n\nWorked for 1.5s\nHi! Running a command.\n\npartial\nStopped\nProvider error"
    );
    assert_eq!(fold_open(&ui), Some(false));
    assert!(toggle_activity(&mut ui));
    assert_eq!(fold_open(&ui), Some(true));
    let expanded = transcript(&ui);
    assert!(
        expanded.contains(
            "Thought process\nThink first.\nRan ls\n$ ls\n\nCargo.toml\nHi! Running a command."
        ),
        "{expanded}"
    );
    assert!(
        expanded.starts_with("hello\n\nWorked for 1.5s\nThought process"),
        "{expanded}"
    );
    assert!(toggle_activity(&mut ui));
    assert_eq!(transcript(&ui), original);
    assert!(ui.model().threads["thread-b"].reply.text.get().is_none());
    assert!(ui.input("filter", Input::Edit("bruhs-ai".into())));
    assert_eq!(ui.model().order(), ["thread-b"]);
    assert!(ui.input("threads", Input::Open(1)));
    assert!(ui.node("reply").is_none());
    assert!(ui.input("filter", Input::Cancel));
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(transcript(&ui), original);
}

#[test]
fn sidebar_snapshot_uses_project_preferences_and_keeps_new_draft_ids_distinct() {
    let model = decode(
        &serde_json::to_vec(&json!({
            "project_defaults": {"/a": {"idle_settle_days": 0}},
            "threads": [
                {"id":"local-2", "title":"One", "project_name":"A", "project_path":"/a",
                 "updated_at_ms":"now", "messages":[
                     {"role":"user","content":"**literal**"},
                     {"role":"assistant","content":"**café 👩🏽‍💻**"},
                     {"role":"tool","content":"output"}
                 ]},
                {"id":"other", "title":"Two", "project_name":"B", "messages":[]}
            ]
        }))
        .unwrap(),
        EpochMs::new(172_800_000).unwrap(),
    )
    .unwrap();
    assert_eq!(model.order(), ["local-2"]);
    let mut ui = Session::new(model, 1024., 640.);
    assert_eq!(transcript(&ui), "**literal**\n\ncafé 👩🏽‍💻\n\noutput");
    assert!(ui.input("new", Input::Activate));
    assert_eq!(ui.model().current, "local-2");
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(ui.input("command-query", Input::Activate));
    assert_ne!(ui.model().current, "local-2");
    assert_eq!(ui.model().threads["local-2"].title, "One");
}

#[test]
fn panel_turn_diff_zen_hides_successful_edits_even_with_review_available() {
    let bytes = serde_json::to_vec(&json!({
        "tool_visibility":"zen",
        "threads":[{"id":"a","title":"One","project_name":"Project","project_path":"/root",
            "messages":[
                {"role":"user","content":"Fix"},
                {"role":"assistant","content":"Done","tool_calls":[
                    {"tool":"Edit","id":"ok","input":{"file_path":"/root/hidden","old_string":"before","new_string":"after"},"output":"ok"}
                ]}
            ]}]
    })).unwrap();
    let mut model = decode(&bytes, EpochMs::now()).unwrap();
    model.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
    assert_eq!(model.threads["a"].reply.changes().len(), 1);
    let ui = Session::new(model, 1024., 650.);
    assert_eq!(transcript(&ui), "Fix\n\nDone");
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    assert!(actions
        .iter()
        .all(|a| matches!(a.action, crate::Action::Meta(_))));
    assert!(ui.node("changed-files").is_none());
}

#[test]
fn sidebar_zen_preserves_only_the_final_answer_and_failed_tools() {
    let bytes = serde_json::to_vec(&json!({
        "tool_visibility":"zen",
        "threads":[{"id":"a","title":"One","project_name":"Project","project_path":"/root",
            "messages":[
                {"role":"user","content":"Inspect", "files":[{"name":"notes.md","path":"/ignored/private"}]},
                {"role":"assistant","content":"前**Answer**","thinking":"hidden",
                 "tool_calls":[
                     {"tool":"Bash","id":"ok","input":{"command":"hidden"},"output":"hidden","text_offset":0},
                     {"tool":"Read","id":"fail","input":{"file_path":"/root/a"},"output":"denied","is_error":true,"text_offset":3}
                 ]},
                {"role":"assistant","content":"Agent error: unavailable","error":"unavailable"}
            ]}]
    })).unwrap();
    let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1024., 650.);
    assert_eq!(
        transcript(&ui),
        "Inspect\nnotes.md\n\nRead a (failed)\nAnswer\n\nunavailable"
    );
    assert!(toggle_activity(&mut ui));
    assert_eq!(
        transcript(&ui),
        "Inspect\nnotes.md\n\nRead a (failed)\n/root/a\n\ndenied\nAnswer\n\nunavailable"
    );
}

#[test]
fn sidebar_activity_keeps_omitted_outputs_interrupted_and_isolated_per_thread() {
    let message = json!({"role":"assistant","content":"","tool_calls":[
        {"tool":"Bash","id":"one","input":{"command":"echo hello"}}
    ]});
    let bytes = serde_json::to_vec(&json!({"threads":[
        {"id":"a","title":"One","project_name":"","messages":[message]},
        {"id":"b","title":"Two","project_name":"","messages":[message]}
    ]}))
    .unwrap();
    let mut ui = Session::new(
        decode(&bytes, EpochMs::new(0).unwrap()).unwrap(),
        1024.,
        650.,
    );
    let collapsed = "Ran echo (interrupted)";
    assert_eq!(transcript(&ui), collapsed);
    assert!(toggle_activity(&mut ui));
    assert!(transcript(&ui).ends_with("$ echo hello"));
    assert!(ui.input("threads", Input::Open(1)));
    assert_eq!(transcript(&ui), collapsed);
    assert!(ui.input("threads", Input::Open(0)));
    assert!(transcript(&ui).ends_with("$ echo hello"));
}

#[test]
fn sidebar_snapshot_fails_cleanly_on_ambiguous_or_damaged_input() {
    let row = json!({"id":"a","title":"One","project_name":"","messages":[]});
    for bytes in [
        vec![0xff],
        b"{}".to_vec(),
        b"{\"threads\":[]}".to_vec(),
        serde_json::to_vec(&json!({"threads":[row,row]})).unwrap(),
    ] {
        assert!(
            matches!(decode(&bytes, EpochMs::now()), Err(e) if e.kind() == ErrorKind::InvalidData)
        );
    }
}

#[test]
fn sidebar_activity_rows_open_one_at_a_time_like_gpui() {
    let bytes = serde_json::to_vec(
        &json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"Check"},
            {"role":"assistant","content":"Checked","thinking":"Think first.","tool_calls":[
                {"tool":"Bash","id":"ls","input":{"command":"ls"},"output":"Cargo.toml"}
            ]},
            {"role":"user","content":"More"},
            {"role":"assistant","content":"Done","tool_calls":[
                {"tool":"Bash","id":"a","input":{"command":"pwd"},"output":"/"},
                {"tool":"Read","id":"b","input":{"file_path":"/a"}}
            ]}
        ]}]}),
    )
    .unwrap();
    let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1024., 650.);
    let settled = transcript(&ui);
    assert!(settled.starts_with("Check\n\nWorked\nChecked"), "{settled}");
    assert!(!settled.contains("Thought process"), "{settled}");
    assert!(
        settled.contains("Ran 1 command and read 1 file"),
        "{settled}"
    );
    assert!(!settled.contains("Ran pwd"), "{settled}");
    assert!(toggle_row(&mut ui, RowKey::Fold(1)));
    let open = transcript(&ui);
    assert!(open.contains("Thought process\nRan ls\nChecked"), "{open}");
    assert!(toggle_row(&mut ui, RowKey::Thinking(1)));
    assert!(transcript(&ui).contains("Thought process\nThink first.\nRan ls\nChecked"));
    assert!(toggle_row(&mut ui, RowKey::Tool(1, 0)));
    assert!(transcript(&ui).contains("Ran ls\n$ ls\n\nCargo.toml\nChecked"));
    assert!(toggle_row(&mut ui, RowKey::Work(3)));
    let group = transcript(&ui);
    assert!(
        group.contains("Ran pwd\nRead /a (interrupted)\nDone"),
        "{group}"
    );
    assert!(
        !toggle_row(&mut ui, RowKey::Tool(3, 1)),
        "a read without output has no body"
    );
    assert!(toggle_row(&mut ui, RowKey::Fold(1)));
    let closed = transcript(&ui);
    assert!(!closed.contains("Think first."), "{closed}");
    assert!(closed.contains("Ran pwd"), "{closed}");
}

#[test]
fn opening_one_row_after_expand_activity_keeps_the_others_open() {
    let bytes = serde_json::to_vec(
        &json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"Check"},
            {"role":"assistant","content":"Checked","thinking":"Think first.","tool_calls":[
                {"tool":"Bash","id":"ls","input":{"command":"ls"},"output":"Cargo.toml"}
            ]},
            {"role":"user","content":"More"},
            {"role":"assistant","content":"Done","tool_calls":[
                {"tool":"Bash","id":"a","input":{"command":"pwd"},"output":"/"},
                {"tool":"Read","id":"b","input":{"file_path":"/a"}}
            ]}
        ]}]}),
    )
    .unwrap();
    let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1024., 650.);
    assert!(toggle_activity(&mut ui));
    let all = transcript(&ui);
    assert!(all.contains("Think first."), "{all}");
    assert!(all.contains("$ ls"), "{all}");
    assert!(all.contains("Ran pwd"), "{all}");
    assert!(toggle_row(&mut ui, RowKey::Tool(1, 0)));
    let one = transcript(&ui);
    assert!(!one.contains("$ ls"), "{one}");
    assert!(one.contains("Think first."), "{one}");
    assert!(one.contains("Ran pwd"), "{one}");
    assert!(toggle_activity(&mut ui));
    assert!(!transcript(&ui).contains("Think first."));
    assert!(toggle_activity(&mut ui));
    assert!(
        transcript(&ui).contains("$ ls"),
        "Expand activity opens every row again"
    );
}

#[test]
fn zen_waits_for_completion_and_displays_only_text_after_the_last_tool() {
    use crate::chat::Event;
    let mut history = History {
        visibility: Visibility::Zen,
        ..Default::default()
    };
    history.begin("Prompt".into(), Vec::new());
    history.apply(Event::Text("Progress 🍊".into()));
    assert!(
        !history.snapshot(None).text().contains("Progress"),
        "Zen leaked unfinished text"
    );
    history.apply(Event::Tool(
        serde_json::from_value(json!({"tool":"Bash","id":"a","input":{"command":"ls"}})).unwrap(),
    ));
    history.apply(Event::Text("Final answer".into()));
    assert!(!history.snapshot(None).text().contains("Final answer"));
    history.finish(false, None);
    let done = history.snapshot(None).text();
    assert!(
        done.contains("Final answer") && !done.contains("Progress"),
        "{done}"
    );
}

#[test]
fn reply_snippet_keeps_each_fenced_body_during_streaming_and_completion() {
    use crate::chat::Event;
    let mut history = History::default();
    history.begin("🪴 `inline`".into(), Vec::new());
    let bodies = |snapshot: &peel::TextSnapshot| {
        let units: Vec<_> = snapshot.text().encode_utf16().collect();
        let mut found = Vec::new();
        snapshot.visit_snippets(0..snapshot.utf16_len(), |_, item| {
            found.push((item.label, String::from_utf16(&units[item.utf16]).unwrap()));
        });
        found
    };
    history.apply(Event::Text("🍊\n\n````rs\nlet x = ".into()));
    let partial = history.snapshot(None).clone();
    assert_eq!(bodies(&partial), [("Rust", "let x = ".into())]);
    let first = "let x = \"🍊\";\n\t// ```\n";
    history.apply(Event::Text("\"🍊\";\n\t// ```\n\n````\n\nThen".into()));
    assert_eq!(bodies(history.snapshot(None)), [("Rust", first.into())]);
    history.apply(Event::Text("\n\n~~~unknown\nprint(1)\n~~~\n\nTail".into()));
    let both = [("Rust", first.into()), ("Code", "print(1)".into())];
    assert_eq!(bodies(history.snapshot(None)), both);
    history.apply(Event::Text(" end".into()));
    history.finish(false, None);
    let finished = history.snapshot(None);
    assert_eq!(bodies(finished), both);
    assert_eq!(bodies(&partial), [("Rust", "let x = ".into())]);
    assert!(!finished.text().contains("Copy Rust"));
}

#[test]
fn reply_snippet_distinguishes_a_partial_copy_from_the_same_finished_code() {
    use crate::chat::Event;
    let mut history = History::default();
    history.begin("Examples".into(), Vec::new());
    let blocks = |snapshot: &peel::TextSnapshot| {
        let mut items = Vec::new();
        snapshot.visit_snippets(0..snapshot.utf16_len(), |_, item| items.push(item));
        items
    };
    history.apply(Event::Text(
        "```rs\nlet x = 1;\n```\n\n~~~~js\nconst fruit = '🍊';".into(),
    ));
    let partial = history.snapshot(None).clone();
    let before = blocks(&partial);
    assert_eq!(before.len(), 2);
    history.apply(Event::Text("\n~~~~".into()));
    let closed = history.snapshot(None).clone();
    let after = blocks(&closed);
    assert_eq!(partial.text(), closed.text());
    assert_eq!(before[1].utf16, after[1].utf16);
    assert!(before[0] == after[0]);
    assert!(
        before[1] != after[1],
        "a closing fence did not update the partial copy action"
    );
    history.apply(Event::Text("\n\nMore text".into()));
    assert!(blocks(history.snapshot(None)) == after);
    history.finish(false, None);
    assert!(blocks(history.snapshot(None)) == after);
    assert!(blocks(&partial) == before);
}

#[cfg(target_os = "macos")]
#[test]
fn completed_turn_separates_thinking_work_and_answer_without_extra_copy_text() {
    let bytes = serde_json::to_vec(
        &json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"Check"},
            {"role":"assistant","content":"Checked","thinking":"Think first.","tool_calls":[
                {"tool":"Bash","id":"ls","input":{"command":"ls"},"output":"Cargo.toml"},
                {"tool":"Read","id":"file","input":{"file_path":"/a"},"output":"OK"}
            ]}
        ]}]}),
    )
    .unwrap();
    let ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 680., 720.);
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!("expected transcript")
    };
    let value = text.text();
    let summary = value
        .lines()
        .skip_while(|line| *line != "Thought process")
        .nth(1)
        .expect("work summary");
    assert!(
        summary.contains("1 file") && summary.contains("1 command"),
        "{value}"
    );
    assert!(
        value.contains(&format!("Thought process\n{summary}\nChecked")),
        "{value}"
    );
    let layout = |label: &str| {
        let offset = value.find(label).unwrap();
        text.runs()
            .iter()
            .find(|r| r.bytes.contains(&offset))
            .and_then(|r| r.paragraph)
            .expect("row layout")
    };
    let thinking = layout("Thought process");
    let work = layout(summary);
    assert!(
        thinking.line_height + thinking.after + work.before >= 32,
        "Activity headings run together"
    );
    assert!(work.after >= 8, "The answer touches the work disclosure");
}

#[cfg(target_os = "macos")]
#[test]
fn reply_footer_text_is_centered_beside_its_icons() {
    let bytes = serde_json::to_vec(&json!({"threads":[
    {"id":"one","title":"Footer","project_name":"","messages":[
        {"role":"user","content":"Check it"},
        {"role":"assistant","content":"Checked","completed_at_ms":1_757_000_002_000_i64}
    ]}]}))
    .unwrap();
    let model = decode(&bytes, EpochMs::now()).unwrap();
    let ui = Session::new(model, 900., 720.);
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!("reply")
    };
    let at = text.text().find("Cite in composer").expect("footer");
    let row = text
        .runs()
        .iter()
        .find(|run| run.bytes.contains(&at))
        .and_then(|run| run.paragraph)
        .expect("footer layout");
    assert_eq!(row.line_halves, row.line_height * 2);
}
