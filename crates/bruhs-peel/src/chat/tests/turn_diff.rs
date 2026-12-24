use super::*;
use crate::panel::tests::TestPanel;
use serde_json::json;
use std::sync::Arc;

#[cfg(target_os = "macos")]
mod card;

fn window() -> (Session<Sidebar>, Log) {
    let (mut app, log) = test_model(None);
    app.panel.service = Some(Arc::new(TestPanel));
    app.projects[0].path = "/repo".into();
    app.threads
        .get_mut(&app.current)
        .unwrap()
        .reply
        .set_project_path(Some("/repo".into()));
    (Session::new(app, 1280., 740.), log)
}

fn edit(id: &str, path: &str, old: &str, new: &str) -> Event {
    Event::Tool(ToolCall {
        id: id.into(),
        tool: "Edit".into(),
        input: json!({"file_path":path,"old_string":old,"new_string":new}),
        text_offset: None,
        output: None,
        is_error: false,
    })
}

fn output(id: &str, error: bool) -> Event {
    Event::Output {
        id: id.into(),
        text: "fixture output".into(),
        error,
    }
}

fn deliver(ui: &mut Session<Sidebar>, log: &Log, events: impl IntoIterator<Item = Event>) {
    for event in events {
        log.borrow().last().unwrap().borrow_mut().send(event);
        ui.poll_local(|| {});
    }
}

fn patch(ui: &mut Session<Sidebar>) -> String {
    let mut jobs = crate::chat::work(ui);
    let job = jobs.pop().expect("one turn read");
    assert!(jobs.is_empty());
    assert!(ui.complete(job.run().unwrap()));
    let Control::Document { text, .. } = &ui.node("panel-content").expect("turn diff").control
    else {
        panic!()
    };
    text.text()
}

#[test]
fn panel_turn_diff_find_cycles_folded_files_without_marking_them() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/orange.rs", "old", "🍊 ORANGE orange"),
            output("a", false),
            edit("b", "tests/demo.rs", "orange", "new"),
            output("b", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let original = patch(&mut ui);
    let find = peel::Shortcut::character('f', false, false);
    assert!(ui.shortcut(find, Some("draft")), "missing Find in thread");
    assert_eq!(ui.take_focus(), Some("thread-find"));
    assert!(ui.input("thread-find", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("panel-fold", Input::Activate));
    assert!(!content(&ui).contains("ORANGE"));
    assert!(
        ui.shortcut(find, Some("panel-review")),
        "missing Find in diff"
    );
    assert_eq!(ui.take_focus(), Some("panel-find"));
    assert!(ui.input("panel-find", Input::Edit("orange".into())));
    let count = |ui: &Session<Sidebar>| {
        ui.node("panel-find-count")
            .unwrap()
            .control
            .name()
            .to_string()
    };
    assert_eq!(count(&ui), "1 of 4");
    assert!(content(&ui).contains("🍊 ORANGE orange"));
    assert!(!content(&ui).contains("-orange"));
    assert!(ui.input("panel-find", Input::Extend));
    assert_eq!(count(&ui), "4 of 4");
    assert_eq!(content(&ui), original);
    assert!(ui.input("panel-find", Input::Activate));
    assert_eq!(count(&ui), "1 of 4");
    assert!(ui.input("panel-find-next", Input::Activate));
    assert_eq!(count(&ui), "2 of 4");
    assert!(ui.input("panel-find-prev", Input::Activate));
    assert_eq!(count(&ui), "1 of 4");
    for width in [1280., 390., 1280.] {
        ui.resize(width, 740.);
        assert!(ui.input("panel-docs", Input::Activate));
        assert_eq!(count(&ui), "No matches");
        assert!(ui.node("panel-content").is_none());
        assert!(
            ui.node("panel-find").unwrap().bounds.y > ui.node("panel-docs").unwrap().bounds.y,
            "search jumped above filters"
        );
        assert!(ui.input("panel-tests", Input::Activate));
        assert_eq!(count(&ui), "1 of 1");
    }
    assert!(ui.input("panel-find", Input::Edit("edit 1".into())));
    assert_eq!(count(&ui), "No matches");
    assert!(ui.input("panel-find", Input::Cancel));
    assert!(ui.node("panel-find").is_none());
    assert_eq!(ui.take_focus(), Some("panel-review"));
    assert!(ui.shortcut(find, Some("panel-content")));
    assert_eq!(count(&ui), "No matches");
    assert!(ui.input("panel-find", Input::Edit("orange".into())));
    assert_eq!(count(&ui), "1 of 1");
    assert!(ui.input("panel-content", Input::Cancel), "Escape in patch");
    assert!(ui.node("panel-find").is_none());
    assert_eq!(ui.take_focus(), Some("panel-content"));
    assert!(ui.input("panel-all", Input::Activate));
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "0 of 2 viewed"
    );
    assert_eq!(content(&ui), original);
    assert!(crate::chat::work(&mut ui).is_empty());
}

#[test]
fn panel_turn_diff_find_again_keeps_the_current_match() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/lib.rs", "old", "orange orange orange"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let _ = patch(&mut ui);
    let find = peel::Shortcut::character('f', false, false);
    assert!(ui.shortcut(find, Some("panel-review")));
    assert!(ui.input("panel-find", Input::Edit("orange".into())));
    assert!(ui.input("panel-find-next", Input::Activate));
    let count = |ui: &Session<Sidebar>| {
        ui.node("panel-find-count")
            .unwrap()
            .control
            .name()
            .to_string()
    };
    assert_eq!(count(&ui), "2 of 3");
    assert!(ui.shortcut(find, Some("panel-find")));
    assert_eq!(ui.take_focus(), Some("panel-find"));
    assert_eq!(count(&ui), "2 of 3", "Find lost its place");
}

#[test]
fn panel_turn_diff_find_keeps_the_keyboard_review_target() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "first.rs", "a", "one"),
            output("a", false),
            edit("b", "second.rs", "b", "two"),
            output("b", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let _ = patch(&mut ui);
    let first = review_id(&ui, "first.rs");
    let second = review_id(&ui, "second.rs");
    assert!(ui.input("panel-review", Input::ExtendOpen(first)));
    assert!(ui.input("panel-review", Input::Select(second)));
    for query in ["first.rs", "one"] {
        assert!(ui.shortcut(
            peel::Shortcut::character('f', false, false),
            Some("panel-review")
        ));
        assert!(ui.input("panel-find", Input::Edit(query.into())));
        if query == "first.rs" {
            assert_eq!(ui.node("panel-review").unwrap().selected, Some(first));
        }
        assert!(ui.input("panel-find", Input::Cancel));
        assert_eq!(ui.take_focus(), Some("panel-review"));
        assert_eq!(
            ui.node("panel-review").unwrap().selected,
            Some(second),
            "Find changed the keyboard target"
        );
    }
    assert!(ui.input("panel-review", Input::Extend));
    assert!(!content(&ui).contains("+two"));
    assert!(content(&ui).contains("+one"));
}

#[test]
fn panel_turn_diff_wrap_does_not_rebuild_the_patch() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    let long = format!("{} THE_LINE_END 🍊", "long_value ".repeat(80));
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/lib.rs", "old", &long),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let body = patch(&mut ui);
    assert!(body.contains(&long));
    let snapshot = |ui: &Session<Sidebar>| {
        let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
            panic!()
        };
        text.clone()
    };
    let original = snapshot(&ui);
    let unwrapped = |ui: &Session<Sidebar>| {
        let Control::Document {
            style: Some(style), ..
        } = &ui.node("panel-content").unwrap().control
        else {
            panic!()
        };
        style.horizontal_scroll
    };
    assert!(!unwrapped(&ui));
    for (index, width) in [1280., 767., 390., 1280.].into_iter().enumerate() {
        ui.resize(width, 680.);
        assert!(
            ui.input("panel-wrap", Input::Activate),
            "missing line-wrap toggle"
        );
        assert!(
            crate::chat::work(&mut ui).is_empty(),
            "wrap should not load another patch"
        );
        assert_eq!(unwrapped(&ui), index % 2 == 0);
        let text = snapshot(&ui);
        assert!(text.same_document(&original));
        assert_eq!(text.appended_since(&original), Some(body.len()));
        assert_eq!(text.text(), body);
        assert_eq!(ui.node("panel-review").unwrap().selected, None);
    }
}

#[test]
fn panel_turn_diff_open_in_editor_preserves_review() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/lib.rs", "old", "new"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let body = patch(&mut ui);
    let files = ui.node("panel-review").unwrap().bounds;
    let open = ui.node("panel-open-editor").unwrap().bounds;
    let center = open.y + open.height / 2.;
    assert!(
        ui.backgrounds().iter().any(|bg| {
            bg.color == crate::appearance::theme().surface
                && bg.bounds.contains(files.x, center)
                && bg.bounds.contains(open.x + open.width - 1., center)
        }),
        "Open and the filename should share a continuous header"
    );
    assert!(
        ui.input("panel-open-editor", Input::Activate),
        "missing Open in editor"
    );
    let job = crate::chat::work(&mut ui).pop().expect("editor discovery");
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(
        ui.node("panel-editor-status").unwrap().control.name(),
        "No supported editors found"
    );
    assert_eq!(content(&ui), body);
    assert_eq!(ui.node("panel-review").unwrap().selected, None);
}

#[test]
fn panel_turn_diff_file_header_folds_without_marking_viewed() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/lib.rs", "before", "after"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let body = patch(&mut ui);
    let id = review_id(&ui, "src/lib.rs");
    assert!(ui.input("panel-review", Input::Open(id)));
    assert!(content(&ui).is_empty());
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "0 of 1 viewed",
        "clicking a file header must not mark it reviewed"
    );
    assert!(ui.input("panel-review", Input::Activate));
    assert_eq!(content(&ui), body);
    assert!(ui.input("panel-review", Input::Check(id, true)));
    assert_eq!(review_row(&ui).checked, Some(true));
    assert!(content(&ui).is_empty());
    assert!(
        !ui.input("panel-review", Input::Check(id, true)),
        "duplicate check"
    );
    assert!(ui.input("panel-review", Input::Open(id)));
    assert_eq!(review_row(&ui).checked, Some(true));
    assert_eq!(content(&ui), body);
    assert!(ui.input("panel-review", Input::ToggleCheck));
    assert_eq!(review_row(&ui).checked, Some(false));
    assert_eq!(content(&ui), body);
    assert!(crate::chat::work(&mut ui).is_empty());
}

#[test]
fn panel_turn_diff_single_header_and_keyboard_review() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/lib.rs", "old", "new"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let body = patch(&mut ui);
    assert_eq!(
        ui.node("panel-review").unwrap().selected,
        None,
        "no file chosen yet"
    );
    assert!(!body.contains("src/lib.rs"), "duplicate file header");
    assert_eq!(body, "@@ edit 1 @@\n-old\n+new\n");
    let id = review_id(&ui, "src/lib.rs");
    assert!(ui.input("panel-review", Input::Activate));
    assert_eq!(ui.node("panel-review").unwrap().selected, Some(id));
    assert!(content(&ui).is_empty());
    assert!(ui.input("panel-review", Input::Extend));
    assert_eq!(content(&ui), body);
}

#[test]
fn panel_turn_diff_follows_successful_changes_only_and_retains_a_pinned_turn() {
    let (mut ui, log) = window();
    send(&mut ui, "Repair café 🍊\nsecond line");
    deliver(
        &mut ui,
        &log,
        [
            edit("failed", "/repo/secret", "oops", "bad"),
            output("failed", true),
            edit("first", "/repo/src/parser.rs", "wrong", "fixed"),
        ],
    );
    assert!(file_action(&ui, "Open diff").is_none());
    deliver(&mut ui, &log, [output("first", false)]);
    assert!(
        open_latest(&mut ui),
        "successful edit must open its own diff"
    );
    assert_eq!(
        ui.node("panel-scope").unwrap().control.name(),
        "Turn: Repair café 🍊"
    );
    let first = patch(&mut ui);
    assert!(
        &*review_row(&ui).label == "src/parser.rs"
            && first.contains("-wrong\n+fixed")
            && !first.contains("/repo")
            && !first.contains("secret"),
        "{first}"
    );
    deliver(&mut ui, &log, [Event::Text("done".into()), Event::Done]);
    assert!(
        crate::chat::work(&mut ui).is_empty(),
        "text and finish must leave the patch alone"
    );
    send(&mut ui, "Next change");
    deliver(
        &mut ui,
        &log,
        [
            edit("second", "/repo/main.rs", "before", "after"),
            output("second", false),
            Event::Done,
        ],
    );
    assert!(crate::chat::work(&mut ui).is_empty(), "keep pinned scope");
    assert!(ui.input("panel-scope", Input::Activate));
    let Control::List { rows, .. } = &ui.node("panel-scopes").unwrap().control else {
        panic!()
    };
    let items = rows.items();
    assert_eq!(
        items.iter().map(|i| i.label.as_ref()).collect::<Vec<_>>(),
        ["Uncommitted", "Turn: Repair café 🍊", "Turn: Next change"]
    );
    let next = items[2].id;
    assert!(ui.input("panel-scopes", Input::Open(next)));
    let second = patch(&mut ui);
    assert!(
        &*review_row(&ui).label == "main.rs"
            && !second.contains("parser.rs")
            && second.contains("-before\n+after")
    );
}

#[test]
fn panel_turn_diff_refreshes_the_visible_turn_without_reloading_on_tokens_or_other_tools() {
    let (mut ui, log) = window();
    send(&mut ui, "Whitespace");
    deliver(
        &mut ui,
        &log,
        [edit("a", "src/a.rs", "same", " same "), output("a", false)],
    );
    assert!(ui.shortcut(peel::Shortcut::character('d', false, false), Some("draft")));
    let stale = crate::chat::work(&mut ui).pop().unwrap().run().unwrap();
    deliver(
        &mut ui,
        &log,
        [
            edit("b", "src/b.rs", "one\n  old", "one\n  new"),
            output("b", false),
        ],
    );
    assert!(!ui.complete(stale));
    let both = patch(&mut ui);
    assert!(both.contains("src/a.rs") && both.contains("src/b.rs"));
    assert!(ui.input("panel-whitespace", Input::Activate));
    let filtered = patch(&mut ui);
    assert!(!filtered.contains("src/a.rs") && filtered.contains("-  old\n+  new"));
    let mut read = edit("c", "src/b.rs", "a", "b");
    if let Event::Tool(t) = &mut read {
        t.tool = "Read".into();
    }
    deliver(
        &mut ui,
        &log,
        [
            Event::Text("more".into()),
            read,
            output("c", false),
            Event::Done,
        ],
    );
    assert!(crate::chat::work(&mut ui).is_empty());
    send(&mut ui, "Only whitespace");
    deliver(
        &mut ui,
        &log,
        [edit("d", "x", "a", " a"), output("d", false)],
    );
    assert_eq!(
        ui.node("panel-scope").unwrap().control.name(),
        "Turn: Only whitespace"
    );
    let job = crate::chat::work(&mut ui).pop().unwrap().run().unwrap();
    assert!(ui.complete(job));
    assert!(ui.node("panel-content").is_none());
    assert_eq!(
        ui.node("panel-note").unwrap().control.name(),
        "No file changes in this turn"
    );
    assert!(ui.input("panel-whitespace", Input::Activate));
    assert!(patch(&mut ui).contains("-a\n+ a"));
}

#[test]
fn panel_turn_diff_never_leaks_into_another_conversation_in_the_same_project() {
    let (mut ui, log) = window();
    send(&mut ui, "First");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "file.rs", "x", "private"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let stale = crate::chat::work(&mut ui).pop().unwrap().run().unwrap();
    assert!(ui.input("new", Input::Activate));
    assert!(!ui.complete(stale));
    assert_eq!(
        ui.node("panel-scope").unwrap().control.name(),
        "Uncommitted"
    );
    assert!(ui.node("panel-content").is_none() && file_action(&ui, "Open diff").is_none());
    let _ = crate::chat::work(&mut ui);
    send(&mut ui, "Second");
    deliver(
        &mut ui,
        &log,
        [edit("b", "other.rs", "y", "other"), output("b", false)],
    );
    assert!(!patch(&mut ui).contains("private"));
    assert!(ui.input("panel-scope", Input::Activate));
    let Control::List { rows, .. } = &ui.node("panel-scopes").unwrap().control else {
        panic!()
    };
    let stale_id = rows.items()[1].id;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("panel-scope"));
    assert!(ui.input("panel-scope", Input::Activate));
    assert!(!ui.input("panel-scopes", Input::Open(stale_id)));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("threads", Input::Open(0)));
    assert!(patch(&mut ui).contains("private"));
    deliver(
        &mut ui,
        &log,
        [
            edit("c", "hidden.rs", "", "new"),
            output("c", false),
            Event::Done,
        ],
    );
    assert!(crate::chat::work(&mut ui).is_empty());
}

#[test]
fn panel_turn_diff_retry_drops_the_failed_reply_before_reusing_its_index() {
    let (mut ui, log) = window();
    send(&mut ui, "Try");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "file.rs", "x", "old"),
            output("a", false),
            Event::Failed("failed".into()),
        ],
    );
    assert!(open_latest(&mut ui));
    assert!(patch(&mut ui).contains("+old"));
    assert!(ui.input("retry", Input::Activate));
    assert!(file_action(&ui, "Open diff").is_none() && ui.node("panel-content").is_none());
    assert_eq!(
        ui.node("panel-scope").unwrap().control.name(),
        "Uncommitted"
    );
    let _ = crate::chat::work(&mut ui);
    deliver(
        &mut ui,
        &log,
        [
            edit("b", "file.rs", "x", "new"),
            output("b", false),
            Event::Done,
        ],
    );
    assert!(patch(&mut ui).contains("+new"));
}

fn content(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
        panic!()
    };
    text.text()
}

fn review_row(ui: &Session<Sidebar>) -> &peel::Item {
    let Control::List { rows, .. } = &ui.node("panel-review").expect("review controls").control
    else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    &rows.items()[0]
}

fn review_id(ui: &Session<Sidebar>, path: &str) -> u64 {
    let Control::List { rows, .. } = &ui.node("panel-review").expect("review controls").control
    else {
        panic!()
    };
    rows.items()
        .iter()
        .find(|row| &*row.label == path)
        .unwrap()
        .id
}

#[test]
fn panel_turn_diff_review_limits_folds_and_marks_to_filtered_paths() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/a.rs", "a", "code"),
            output("a", false),
            edit("b", "tests/check.rs", "b", "test"),
            output("b", false),
            edit("c", "README.md", "c", "docs"),
            output("c", false),
            edit("d", "Cargo.lock", "d", "generated"),
            output("d", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let original = patch(&mut ui);
    for width in [768., 767., 1280.] {
        ui.resize(width, 560.);
        for key in [
            "panel-all",
            "panel-code",
            "panel-tests",
            "panel-docs",
            "panel-viewed",
            "panel-fold",
            "panel-review",
            "panel-open-editor",
            "panel-content",
        ] {
            let b = ui.node(key).unwrap().bounds;
            assert!(
                b.width >= 24.
                    && b.height >= 20.
                    && b.x + b.width <= width
                    && b.y + b.height <= 560.,
                "{width} {key} {b:?}"
            );
        }
    }
    assert!(ui.input("panel-code", Input::Activate));
    assert!(content(&ui).contains("+code") && !content(&ui).contains("README"));
    assert!(ui.input("panel-fold", Input::Activate));
    assert!(!content(&ui).contains("+code"));
    assert!(ui.input("panel-tests", Input::Activate));
    assert!(content(&ui).contains("+test") && !content(&ui).contains("src/a"));
    let test = review_id(&ui, "tests/check.rs");
    assert!(ui.input("panel-review", Input::Check(test, true)));
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "1 of 1 viewed"
    );
    assert!(!content(&ui).contains("+test"));
    assert!(ui.input("panel-docs", Input::Activate));
    assert!(content(&ui).contains("+docs") && !content(&ui).contains("generated"));
    assert!(!ui.input("panel-review", Input::Open(test)));
    assert!(ui.input("panel-all", Input::Activate));
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "1 of 4 viewed"
    );
    let body = content(&ui);
    assert!(
        body.contains("+docs")
            && body.contains("+generated")
            && !body.contains("+code")
            && !body.contains("+test"),
        "{body}"
    );
    assert!(ui.input("panel-review", Input::ContextMenu(test, "unview")));
    let code = review_id(&ui, "src/a.rs");
    assert!(ui.input("panel-review", Input::ExtendOpen(code)));
    assert_eq!(content(&ui), original);
    assert!(
        crate::chat::work(&mut ui).is_empty(),
        "local review should not re-read"
    );
}

#[test]
fn panel_turn_diff_review_rejects_old_rows_and_remembers_full_scope() {
    let (mut ui, log) = window();
    let prefix = "A prompt with identical initial text";
    send(&mut ui, &format!("{prefix} one"));
    deliver(
        &mut ui,
        &log,
        [edit("a", "a.rs", "a", "A"), output("a", false)],
    );
    assert!(open_latest(&mut ui));
    patch(&mut ui);
    let old = review_id(&ui, "a.rs");
    assert!(ui.input("panel-review", Input::ContextMenu(old, "open-editor")));
    let discovery = ui
        .take_requests()
        .pop()
        .expect("editor discovery")
        .run()
        .unwrap();
    assert!(ui.input("panel-review", Input::Check(old, true)));
    deliver(
        &mut ui,
        &log,
        [edit("b", "a.rs", "A", "B"), output("b", false), Event::Done],
    );
    patch(&mut ui);
    assert!(
        !ui.complete(discovery),
        "discovery belongs to the old patch"
    );
    assert!(!ui.input("panel-review", Input::ContextMenu(old, "open-editor")));
    assert!(ui.node("panel-editor-status").is_none());
    assert!(ui.node("panel-editor-choices").is_none());
    assert!(!ui.input("panel-review", Input::Open(old)));
    assert!(!ui.input("panel-review", Input::Check(old, true)));
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "0 of 1 viewed"
    );
    assert!(review_row(&ui).primary_text().contains("Changed"));
    assert!(ui.input("panel-docs", Input::Activate));
    assert!(ui.node("panel-content").is_none());
    assert_eq!(
        ui.node("panel-note").unwrap().control.name(),
        "No doc changes."
    );
    assert!(ui.input("panel-all", Input::Activate));
    send(&mut ui, &format!("{prefix} two"));
    deliver(
        &mut ui,
        &log,
        [edit("c", "a.rs", "a", "A"), output("c", false), Event::Done],
    );
    assert!(open_latest(&mut ui));
    patch(&mut ui);
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "0 of 1 viewed"
    );
    assert!(!content(&ui).contains("Changed"));
}

fn open_latest(ui: &mut Session<Sidebar>) -> bool {
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let id = actions
        .iter()
        .rev()
        .find(|a| a.name == "Open diff")
        .map(|a| a.id());
    id.is_some_and(|id| ui.input("reply", Input::Open(id)))
}

#[test]
fn panel_turn_diff_keeps_selected_code_when_edit_finishes_and_adds_a_card() {
    let (mut ui, log) = window();
    send(&mut ui, "First 🍊");
    deliver(
        &mut ui,
        &log,
        [
            Event::Text("Before 🍊\n\n```rust\nlet keep = 42;\n```\n\nTail".into()),
            edit("a", "src/🍊.rs", "old", "new"),
        ],
    );
    let before = reply(&ui);
    let selected = |text: &TextSnapshot| {
        let s = text.text();
        let start = s[..s.find("keep = 42").unwrap()].encode_utf16().count();
        start..start + "keep = 42".len()
    };
    let mut range = selected(&before);
    let mut old = before;
    let mut previous_link = None;
    for event in [
        output("a", false),
        Event::Text(" continues".into()),
        Event::Done,
    ] {
        let finishing = matches!(event, Event::Done);
        deliver(&mut ui, &log, [event]);
        let next = reply(&ui);
        let expected = selected(&next);
        assert_eq!(
            next.remap_utf16(&old, range),
            Some(expected.clone()),
            "{} -> {}",
            old.text(),
            next.text()
        );
        let link = file_action(&ui, "Open diff for src/🍊.rs").expect("file link");
        if finishing {
            assert_eq!(next.appended_since(&old), None);
            let live = old.text();
            let done = next.text();
            assert!(live.find("Tail continues").unwrap() < live.find("Edited").unwrap());
            assert!(done.find("Edited").unwrap() < done.find("Before 🍊").unwrap());
            assert_eq!(
                Some(link),
                previous_link,
                "completion replaced the live diff link"
            );
        }
        previous_link = Some(link);
        range = expected;
        old = next;
    }
    assert!(old.text().contains("Tail continues"));
}

fn file_action(ui: &Session<Sidebar>, label: &str) -> Option<u64> {
    let Control::Document { actions, text, .. } = &ui.node("reply")?.control else {
        panic!()
    };
    let action = actions.iter().find(|a| a.name == label)?;
    let units: Vec<_> = text.text().encode_utf16().collect();
    let anchor = String::from_utf16(&units[action.utf16.clone()]).unwrap();
    assert!(
        anchor.contains(label.strip_prefix("Open diff for ").unwrap_or(label))
            && !anchor.contains('\n'),
        "{anchor:?}"
    );
    Some(action.id())
}

#[test]
fn panel_turn_diff_inline_cards_follow_their_own_reply() {
    let (mut ui, log) = window();
    send(&mut ui, "First 🍊");
    deliver(
        &mut ui,
        &log,
        [
            Event::Text("Body 🍊".into()),
            edit("x", "src/skip.rs", "x", "y"),
            output("x", true),
        ],
    );
    assert!(file_action(&ui, "Open diff").is_none());
    for i in 0..4 {
        let id = format!("w{i}");
        deliver(
            &mut ui,
            &log,
            [
                edit(&id, &format!("/repo/src/file-{i}.rs"), "old", "new"),
                output(&id, false),
            ],
        );
    }
    let stale = file_action(&ui, "Show 2 more").expect("expand this reply");
    deliver(
        &mut ui,
        &log,
        [Event::Text(" with code".into()), Event::Done],
    );
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let body = text.text();
    assert!(body.contains("Body 🍊 with code"));
    assert!(body.contains("4 changed files") && body.contains("+4") && body.contains("−4"));
    assert!(body.find("Body 🍊").unwrap() < body.find("4 changed files").unwrap());
    assert!(file_action(&ui, "Open diff for src/skip.rs").is_none());
    assert!(file_action(&ui, "Open diff for src/file-1.rs").is_some());
    assert!(file_action(&ui, "Open diff for src/file-2.rs").is_none());
    let more = file_action(&ui, "Show 2 more").unwrap();
    assert!(ui.input("reply", Input::Open(more)));
    assert!(file_action(&ui, "Open diff for src/file-3.rs").is_some());
    assert!(!ui.input("reply", Input::Open(stale)));
    send(&mut ui, "Second");
    deliver(
        &mut ui,
        &log,
        [
            edit("next", "next.rs", "before", "after"),
            output("next", false),
            Event::Done,
        ],
    );
    let older =
        file_action(&ui, "Open diff for src/file-3.rs").expect("explicit expansion survives");
    assert!(file_action(&ui, "Open diff for next.rs").is_some());
    assert!(ui.input("reply", Input::Open(older)));
    assert_eq!(
        ui.node("panel-scope").unwrap().control.name(),
        "Turn: First 🍊"
    );
    let first = patch(&mut ui);
    assert!(first.contains("file-3.rs") && !first.contains("next.rs"));
    let less = file_action(&ui, "Show fewer files").unwrap();
    assert!(ui.input("reply", Input::Open(less)));
    assert!(file_action(&ui, "Open diff for src/file-2.rs").is_none());
    let toggle = file_action(&ui, "4 changed files").unwrap();
    assert!(ui.input("reply", Input::Open(toggle)));
    assert!(file_action(&ui, "Open diff for src/file-0.rs").is_none());
    assert!(file_action(&ui, "Show 2 more").is_none());
    assert!(crate::chat::work(&mut ui).is_empty());
    let next = file_action(&ui, "Open diff for next.rs").unwrap();
    assert!(ui.input("reply", Input::Open(next)));
    let body = patch(&mut ui);
    assert!(body.contains("+after") && !body.contains("file-3.rs"));
    assert!(ui.input("new", Input::Activate));
    assert!(!ui.input("reply", Input::Open(next)));
}

#[test]
fn panel_turn_diff_opens_substantial_changes_on_completion_without_stealing_focus() {
    let (mut ui, log) = window();
    send(&mut ui, "Fix the project");
    ui.take_focus();
    for file in ["a.rs", "b.rs", "c.rs"] {
        deliver(
            &mut ui,
            &log,
            [edit(file, file, "before", "after"), output(file, false)],
        );
    }
    assert!(ui.node("panel-diff").is_none());
    deliver(&mut ui, &log, [Event::Done]);
    assert!(
        ui.node("panel-diff").is_some(),
        "three edited files did not open the completed turn diff"
    );
    assert!(ui.take_focus().is_none());
    let text = patch(&mut ui);
    assert!(text.contains("a.rs") && text.contains("c.rs"));
}

#[test]
fn panel_turn_diff_auto_open_counts_changed_lines_and_excludes_failures_and_old_turns() {
    for (count, failed, manual) in [
        (49, false, false),
        (50, false, false),
        (51, true, false),
        (51, false, true),
    ] {
        let (mut app, log) = test_model(None);
        app.panel.service = Some(Arc::new(TestPanel));
        app.projects[0].path = "/repo".into();
        app.threads
            .get_mut(&app.current)
            .unwrap()
            .reply
            .set_project_path(Some("/repo".into()));
        app.panel.manual_panels = manual;
        let mut ui = Session::new(app, 1280., 740.);
        send(&mut ui, "Generate");
        let end = if failed {
            Event::Failed("Stopped".into())
        } else {
            Event::Done
        };
        deliver(
            &mut ui,
            &log,
            [
                edit("id", "file.rs", "", &"new\n".repeat(count)),
                output("id", false),
                end,
            ],
        );
        assert_eq!(
            ui.node("panel-diff").is_some(),
            count >= 50 && !failed && !manual,
            "{count} lines, failed={failed}, manual={manual}"
        );
        if ui.node("panel-diff").is_some() {
            assert!(ui.input("panel-close", Input::Activate));
            send(&mut ui, "No edits");
            deliver(&mut ui, &log, [Event::Done]);
            assert!(ui.node("panel-diff").is_none());
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_inline_card_keeps_its_border_through_the_last_row() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    for id in ["one", "two", "three"] {
        let path = format!("/repo/src/{id}.rs");
        deliver(
            &mut ui,
            &log,
            [edit(id, &path, "old", "new"), output(id, false)],
        );
    }
    deliver(&mut ui, &log, [Event::Done]);
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!("missing transcript")
    };
    let line = |label| {
        let at = text.text().find(label).expect(label);
        let runs = text.runs();
        let run = runs.iter().find(|run| run.bytes.contains(&at)).unwrap();
        run.paragraph.expect(label)
    };
    let (first, last) = (line("3 changed files"), line("Show 1 more"));
    let bordered = matches!(
        first.decoration,
        Some(peel::TextDecoration::Background {
            border: Some(_),
            ..
        })
    );
    assert!(bordered, "changed files have no card");
    assert!(last.decoration == first.decoration && last.inset == first.inset);
    assert!(first.before > 0 && last.after > 0 && first.after == 0);
}

#[test]
fn panel_turn_diff_inline_totals_use_light_theme_ink() {
    let (mut app, log) = test_model(None);
    app.appearance = crate::appearance::Desktop::from_saved(&json!({"scheme":"light"}));
    app.panel.service = Some(Arc::new(TestPanel));
    let mut ui = Session::new(app, 1280., 740.);
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "src/lib.rs", "old", "new"),
            output("a", false),
            Event::Done,
        ],
    );
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let rows = if cfg!(target_os = "macos") {
        [("+1", 0x286924), ("−1", 0xa03138), ("M\t", 0x7f5707)]
    } else {
        [("+1", 0x245521), ("−1", 0x8f2930), ("  M  ", 0x7f5707)]
    };
    for (needle, color) in rows {
        let source = text.text();
        assert!(source.contains(needle), "{source}");
        for (start, _) in source.match_indices(needle) {
            let run = text
                .runs()
                .into_iter()
                .find(|r| r.bytes.contains(&start))
                .unwrap();
            assert_eq!(
                run.style.foreground,
                Some(peel::Rgb::from_hex(color)),
                "inline edit counts must follow the window theme"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_split_pairs_changed_lines_and_preserves_context_search() {
    let (mut app, log) = test_model(None);
    app.panel.service = Some(Arc::new(TestPanel));
    app.panel
        .apply_diff_preferences(Some(&json!({"split":true})));
    let mut ui = Session::new(app, 1280., 740.);
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit(
                "a",
                "demo.rs",
                "common\none\ntwo\nend",
                "common\nuno 🍊\nend",
            ),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    let body = patch(&mut ui);
    assert!(
        body.contains("-one\n+uno 🍊\n-two\n\n"),
        "saved split mode should pair edits and pad missing sides: {body:?}"
    );
    assert!(body.contains(" common\n common\n"));
    assert!(ui.shortcut(
        peel::Shortcut::character('f', false, false),
        Some("panel-review")
    ));
    assert!(ui.input("panel-find", Input::Edit("common".into())));
    assert_eq!(
        ui.node("panel-find-count").unwrap().control.name(),
        "1 of 1"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_compact_review_keeps_totals_and_actions_on_two_lines() {
    use peel::DividerEvent::{Move, Press, Release};
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "demo.rs", "old", "historical 🍊"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    assert!(patch(&mut ui).contains("historical 🍊"));
    for (from, to) in [(740, 920), (920, 850), (850, 785), (785, 784), (784, 640)] {
        for event in [Press(from), Move(to), Release] {
            ui.input("panel-resize", Input::Divider(event));
        }
        let left = ui.node("panel-resize").unwrap().bounds.x + 4.;
        assert_eq!(left, f64::from(to));
        for keys in [
            &[
                "panel-scope",
                "panel-note",
                "panel-note-removed",
                "panel-whitespace",
                "panel-wrap",
                "panel-refresh",
            ][..],
            &[
                "panel-all",
                "panel-code",
                "panel-tests",
                "panel-docs",
                "panel-viewed",
                "panel-fold",
            ],
        ] {
            let center = |key| {
                let b = ui
                    .node(key)
                    .unwrap_or_else(|| panic!("missing {key} at {to}"))
                    .bounds;
                b.y + b.height * 0.5
            };
            assert!(
                (center(keys[0]) - center(keys[keys.len() - 1])).abs() < 2.,
                "Compact diff toolbar wasted a row at {to}"
            );
            let mut edge = left;
            for key in keys {
                let b = ui
                    .node(key)
                    .unwrap_or_else(|| panic!("missing {key} at {to}"))
                    .bounds;
                assert!(
                    b.x >= edge && b.x + b.width <= 1280. && b.width >= 12.,
                    "{key} {b:?} at {to} after {edge}"
                );
                edge = b.x + b.width;
            }
        }
        assert_eq!(
            ui.node("panel-fold").unwrap().control.name(),
            "Collapse all"
        );
        assert!(ui.input("panel-fold", Input::Activate));
        assert_eq!(ui.node("panel-fold").unwrap().control.name(), "Expand all");
        assert!(ui.input("panel-fold", Input::Activate));
        assert!(content(&ui).contains("historical 🍊"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_narrow_review_uses_the_desktop_bar_positions() {
    use peel::DividerEvent::{Move, Press, Release};
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    let edits = [edit("a", "demo.rs", "old", "new"), output("a", false)];
    deliver(&mut ui, &log, edits.into_iter().chain([Event::Done]));
    assert!(open_latest(&mut ui));
    patch(&mut ui);
    for event in [Press(740), Move(920), Release] {
        ui.input("panel-resize", Input::Divider(event));
    }
    let at = |key| {
        let b = ui
            .node(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .bounds;
        (b.x - 920., b.x + b.width - 920.)
    };
    let starts = ["panel-all", "panel-code", "panel-tests", "panel-docs"].map(|key| at(key).0);
    for (start, desktop) in starts.into_iter().zip([13., 57.5, 109.5, 169.]) {
        assert!(
            (start - desktop).abs() <= 1.,
            "narrow filters at {starts:?}"
        );
    }
    assert!((at("panel-viewed").1 - 324.).abs() <= 1., "viewed count");
    assert_eq!(at("panel-scope"), (13., 140.), "scope button");
    assert_eq!(at("panel-wrap"), (284., 312.), "wrap button");
    assert_eq!(at("panel-refresh"), (320., 348.), "refresh button");
    assert_eq!(at("panel-diff"), (9., 74.), "tab without its close button");
    assert_eq!(at("panel-remove"), (74., 94.), "tab close button");
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_active_controls_tint_the_panel_surface() {
    for (scheme, tint) in [
        ("dark", peel::Rgb(69, 39, 17)),
        ("light", peel::Rgb(238, 215, 200)),
    ] {
        let (mut app, log) = test_model(None);
        app.appearance = crate::appearance::Desktop::from_saved(&json!({ "scheme": scheme }));
        app.panel.service = Some(Arc::new(TestPanel));
        app.projects[0].path = "/repo".into();
        app.threads
            .get_mut(&app.current)
            .unwrap()
            .reply
            .set_project_path(Some("/repo".into()));
        let mut ui = Session::new(app, 1280., 740.);
        send(&mut ui, "Review");
        let edits = [edit("a", "demo.rs", "old", "new"), output("a", false)];
        deliver(&mut ui, &log, edits.into_iter().chain([Event::Done]));
        assert!(open_latest(&mut ui));
        patch(&mut ui);
        for key in ["panel-all", "panel-wrap"] {
            let bounds = ui.node(key).unwrap().bounds;
            let fill = ui
                .backgrounds()
                .iter()
                .find(|fill| fill.bounds == bounds)
                .unwrap_or_else(|| panic!("no fill behind {key}"));
            assert_eq!(fill.color, tint, "{scheme} active fill of {key}");
        }
    }
}

#[test]
fn panel_turn_diff_keeps_the_viewed_mark_when_reopening_the_same_reply() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        [
            edit("a", "demo.rs", "old", "historical 🍊"),
            output("a", false),
            Event::Done,
        ],
    );
    assert!(open_latest(&mut ui));
    patch(&mut ui);
    let id = review_id(&ui, "demo.rs");
    assert!(ui.input("panel-review", Input::Check(id, true)));
    assert!(ui.input("panel-close", Input::Activate));
    assert!(ui.node("panel-review").is_none());
    assert!(open_latest(&mut ui));
    if ui.node("panel-content").is_none() {
        patch(&mut ui);
    }
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "1 of 1 viewed",
        "Reopening the same reply lost its viewed mark"
    );
    let updated = review_id(&ui, "demo.rs");
    assert!(ui.input("panel-review", Input::Check(updated, false)));
    assert_eq!(
        ui.node("panel-viewed").unwrap().control.name(),
        "0 of 1 viewed"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_card_rows_are_spaced_like_the_desktop_card() {
    let (mut ui, log) = window();
    send(&mut ui, "First");
    for i in 0..3 {
        let id = format!("w{i}");
        deliver(
            &mut ui,
            &log,
            [
                edit(&id, &format!("/repo/src/file-{i}.rs"), "old", "new"),
                output(&id, false),
            ],
        );
    }
    deliver(&mut ui, &log, [Event::Done]);
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let body = text.text();
    let rows: Vec<_> = ["3 changed files", "file-0.rs", "file-1.rs", "Show 1 more"]
        .iter()
        .map(|label| {
            let at = body.find(label).expect("card row");
            text.runs()
                .iter()
                .find(|run| run.bytes.contains(&at))
                .and_then(|run| run.paragraph)
                .expect("card layout")
        })
        .collect();
    let steps: Vec<_> = rows
        .windows(2)
        .map(|pair| {
            let halves = f64::from(pair[0].line_halves + pair[1].line_halves) / 4.;
            halves + f64::from(pair[0].after + pair[1].before)
        })
        .collect();
    assert_eq!(steps, [33.75, 29., 32.25]);
    let last = rows[3];
    let lines: f64 = rows.iter().map(|row| f64::from(row.line_halves) / 2.).sum();
    let gaps: f64 = rows[1..].iter().map(|row| f64::from(row.before)).sum();
    assert_eq!(
        lines + gaps,
        127.,
        "the card is not as tall as the desktop's"
    );
    assert_eq!(
        last.after, 16,
        "the reply's footer is too close to the card"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_card_columns_and_fold_state_match_the_desktop_card() {
    let (mut ui, log) = window();
    send(&mut ui, "First");
    for i in 0..3 {
        let id = format!("w{i}");
        let path = format!("/repo/src/file-{i}.rs");
        deliver(
            &mut ui,
            &log,
            [edit(&id, &path, "old", "new"), output(&id, false)],
        );
    }
    deliver(&mut ui, &log, [Event::Done]);
    let expanded = |ui: &Session<Sidebar>, name: &str| {
        let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        actions
            .iter()
            .find(|a| a.name == name)
            .expect("card action")
            .expanded
    };
    assert_eq!(
        expanded(&ui, "3 changed files"),
        Some(true),
        "an open card is announced as collapsed"
    );
    assert_eq!(expanded(&ui, "Show 1 more"), Some(false));
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let body = text.text();
    let run = |label: &str| {
        let at = body.find(label).expect("card row");
        text.runs()
            .into_iter()
            .find(|run| run.bytes.contains(&at))
            .expect("card text")
    };
    let row = |label| run(label).paragraph.expect("card layout");
    let (title, file, more) = (row("3 changed"), row("M\t"), row("Show 1 more"));
    for row in [title, file, more] {
        assert_eq!(row.inset - row.card_padding.expect("card").left, 0);
        assert_eq!(row.inset, 42, "a long path wraps under its mark");
    }
    assert_eq!(file.first_line_inset, Some(22));
    assert_eq!(more.first_line_inset, Some(22));
    assert_eq!(file.marker_gap, Some(13));
    let prose = crate::appearance::transcript().body.font;
    for label in ["M\t", "src/", "file-0.rs", "Show 1 more"] {
        assert!(
            run(label).style.font == prose,
            "{label} uses the title's face"
        );
    }
    let toggle = file_action(&ui, "3 changed files").unwrap();
    assert!(ui.input("reply", Input::Open(toggle)));
    assert_eq!(expanded(&ui, "3 changed files"), Some(false));
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_card_text_is_readable_in_every_theme() {
    let luminance = |peel::Rgb(r, g, b): peel::Rgb| {
        let [r, g, b] = [r, g, b].map(|v| {
            let v = f64::from(v) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    for scheme in ["dark", "light"] {
        for theme in ["bruhs", "grove", "ocean", "ember", "iris"] {
            let key = format!("{scheme}_theme");
            let (mut app, log) = test_model(None);
            app.appearance =
                crate::appearance::Desktop::from_saved(&json!({"scheme": scheme, key: theme}));
            app.panel.service = Some(Arc::new(TestPanel));
            let mut ui = Session::new(app, 1280., 740.);
            send(&mut ui, "Review");
            deliver(
                &mut ui,
                &log,
                [
                    edit("a", "src/lib.rs", "old", "new"),
                    output("a", false),
                    Event::Done,
                ],
            );
            let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
                panic!()
            };
            let from = text.text().find("1 changed file").expect("card");
            for run in text.runs().iter().filter(|run| run.bytes.start >= from) {
                let Some(peel::TextDecoration::Background { color, .. }) =
                    run.paragraph.and_then(|row| row.decoration)
                else {
                    continue;
                };
                let ink = luminance(run.style.foreground.expect("card ink"));
                let ground = luminance(color);
                let ratio = (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
                assert!(ratio >= 4.5, "{scheme} {theme} card text is {ratio:.2}:1");
            }
        }
    }
}
