use super::{diff_totals, turn_files_from_messages, DiffPanelView, DiffScope, Message};
use crate::views::chat::{DesktopToolCall, TurnState};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, Event, FileStore, Turn},
    panel::{Backend, Page, Read, Snapshot},
};
use gpui::AppContext as _;
use peel::{Control, Input, Session};
use serde_json::json;
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

fn patch() -> String {
    format!("diff --git a/src/code.rs b/src/code.rs\n--- a/src/code.rs\n+++ b/src/code.rs\n@@ -18 +27,2 @@\n-old\n+new\n+{}THE_LINE_END 🍊 code CODE\n@@ -80 +90 @@\n-a\n+b\n", "long_value ".repeat(80))
}

fn change_counts<M: peel::App>(ui: &Session<M>) -> String {
    let added = ui.node("panel-note").expect("change counts").control.name();
    match ui.node("panel-note-removed") {
        Some(removed) => format!("{added} {}", removed.control.name()),
        None => added.to_string(),
    }
}

struct Fixture(Option<std::sync::mpsc::Sender<(String, Option<u32>)>>);
impl Backend for Fixture {
    fn read(&self, _: &str, request: Read) -> Result<Page, String> {
        assert!(
            self.0.is_some(),
            "recorded changes cannot read a file or Git"
        );
        assert!(matches!(request, Read::Diff { .. }));
        Ok(Page::Diff {
            body: patch(),
            files: 1,
            truncated: false,
        })
    }
    fn editors(&self) -> Vec<&'static bruhs_models::logic::editor::EditorDefinition> {
        vec![bruhs_models::logic::editor::editor_by_id("zed").expect("fixture editor")]
    }
    fn open_editor(
        &self,
        _: &str,
        path: &str,
        line: Option<u32>,
        id: &str,
    ) -> Result<&'static str, String> {
        assert_eq!(id, "zed");
        self.0
            .as_ref()
            .expect("expected launch")
            .send((path.into(), line))
            .expect("test receiver");
        Ok("Zed")
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

struct Reply<I>(I);
impl<I: Iterator<Item = Event>> Turn for Reply<I> {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        Poll::Ready(self.0.next().expect("fixture event"))
    }
}

#[gpui::test]
fn peel_matches_diff_panel_turn_scopes_and_line_counts(cx: &mut gpui::TestAppContext) {
    let root = bruhs_os::temp::tempdir().expect("temporary project");
    let root = root.path().canonicalize().expect("project root");
    let file = root.join("orange.rs");
    let call = |id: &str, tool: &str, input| DesktopToolCall {
        id: id.into(),
        tool: tool.into(),
        input,
        output: Some("ok".into()),
        text_offset: None,
        is_error: false,
    };
    let turns = [
        (
            "Make a 🍊\nwith tests",
            vec![
                call(
                    "1",
                    "Write",
                    json!({"file_path":file,"content":"one\ntwo\n"}),
                ),
                call(
                    "2",
                    "MultiEdit",
                    json!({"file_path":file,"edits":[{"old_string":"one","new_string":"ONE"},{"old_string":"two","new_string":"TWO"}]}),
                ),
            ],
        ),
        (
            "No file changes",
            vec![call("3", "Read", json!({"file_path":file}))],
        ),
        (
            "A long notebook prompt with an emoji 🍊",
            vec![
                call(
                    "4",
                    "NotebookEdit",
                    json!({"notebook_path":"demo.ipynb","new_source":"print(42)"}),
                ),
                call(
                    "5",
                    "Edit",
                    json!({"file_path":"README.md","old_string":"old","new_string":"new"}),
                ),
            ],
        ),
    ];
    let mut messages = Vec::new();
    for (prompt, calls) in &turns {
        messages.push(Message::user(*prompt));
        let mut reply = Message::assistant_streaming(0, None);
        reply.content = "done".into();
        reply.state = TurnState::Finished;
        reply.tool_calls = calls.clone();
        messages.push(reply);
    }
    let reference = turn_files_from_messages(&messages, root.to_str());
    let panel = cx.new(DiffPanelView::new);
    panel.update(cx, |p, cx| p.set_turns(reference, cx));
    let mut fixtures = turns.clone().into_iter();
    let client = desktop_with_files(
        None,
        Some(&root),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
            .with_panel(Fixture(None)),
        move |_| {
            let (_, calls) = fixtures.next().expect("next fixture");
            let events = calls
                .into_iter()
                .map(Event::Tool)
                .chain([Event::Text("done".into()), Event::Done]);
            Box::new(Reply(events))
        },
    )
    .expect("Peel window");
    let mut ui = Session::new(client, 1280., 740.);
    for (prompt, calls) in turns {
        assert!(ui.input("draft", Input::Edit(prompt.into())));
        assert!(ui.input("send", Input::Activate));
        for _ in 0..calls.len() + 2 {
            ui.poll_local(|| {});
        }
        assert_eq!(
            ui.node("send").expect("composer action").control.name(),
            "Send"
        );
    }
    assert!(ui.shortcut(peel::Shortcut::character('d', false, false), Some("draft")));
    for (idx, expected) in [(1, (2, 2, 1)), (0, (1, 4, 2))] {
        if idx == 0 {
            panel.update(cx, |p, cx| p.select_turn(idx, cx));
            assert!(ui.input("panel-scope", Input::Activate));
            let Control::List { rows, .. } =
                &ui.node("panel-scopes").expect("scope picker").control
            else {
                panic!()
            };
            assert_eq!(rows.items().len(), 3);
            let id = rows.items()[1].id;
            assert!(ui.input("panel-scopes", Input::Open(id)));
        }
        let result = ui
            .take_requests()
            .pop()
            .expect("scheduled diff")
            .run()
            .expect("diff result");
        assert!(ui.complete(result));
        panel.read_with(cx, |p, _| {
            assert_eq!(p.scope_for_test(), DiffScope::Turn(idx));
            let files = &p.visible_diff().files;
            let (add, remove) = diff_totals(files);
            assert_eq!((files.len(), add, remove), expected);
            assert_eq!(
                ui.node("panel-scope").expect("scope label").control.name(),
                p.turns[idx].label
            );
            let note = change_counts(&ui);
            assert!(note.ends_with(&format!("+{add} −{remove}")), "{note}");
            let Control::Document { text, .. } =
                &ui.node("panel-content").expect("turn document").control
            else {
                panic!()
            };
            let rendered = text.text();
            let Control::List { rows, .. } =
                &ui.node("panel-review").expect("file headers").control
            else {
                panic!()
            };
            assert_eq!(rows.items().len(), files.len());
            let numbers = text.line_numbers().expect("line numbers");
            let actual = numbers
                .lines
                .iter()
                .map(|line| line.columns)
                .filter(|pair| *pair != [None, None])
                .collect::<Vec<_>>();
            let expected = files
                .iter()
                .flat_map(|file| &file.hunks)
                .flat_map(|hunk| &hunk.lines)
                .map(|line| [line.old_no, line.new_no])
                .collect::<Vec<_>>();
            assert_eq!(actual, expected);
            for (file, header) in files.iter().zip(rows.items()) {
                assert_eq!(&*header.label, file.path);
                assert_eq!(rendered.contains(&file.path), files.len() > 1);
                for h in &file.hunks {
                    assert!(rendered.contains(&h.header));
                    for line in &h.lines {
                        assert!(rendered.contains(&line.text));
                    }
                }
            }
        });
        if idx == 1 {
            use bruhs_models::logic::review::{DiffReviewFilter as Filter, ViewedState};
            for (key, filter) in [
                ("panel-docs", Filter::Docs),
                ("panel-code", Filter::Code),
                ("panel-all", Filter::All),
            ] {
                assert!(ui.input(key, Input::Activate));
                panel.update(cx, |p, cx| {
                    p.set_review_filter(filter, cx);
                    let Control::List { rows, .. } =
                        &ui.node("panel-review").expect("diff review").control
                    else {
                        panic!()
                    };
                    let expected = p.review_rows();
                    assert_eq!(
                        rows.items().iter().map(|r| &*r.label).collect::<Vec<_>>(),
                        expected
                            .iter()
                            .map(|r| r.file.path.as_str())
                            .collect::<Vec<_>>()
                    );
                    if filter == Filter::Docs {
                        let row = &expected[0];
                        let (path, fingerprint) =
                            (row.file.path.clone(), row.summary.fingerprint.clone());
                        let id = rows.items()[0].id;
                        p.set_file_viewed(&path, &fingerprint, true, cx);
                        assert!(ui.input("panel-review", Input::Check(id, true)));
                    } else if filter == Filter::Code {
                        p.toggle_reviewed_fold(cx);
                        assert!(ui.input("panel-fold", Input::Activate));
                    }
                    let rows = p.review_rows();
                    let viewed = rows
                        .iter()
                        .filter(|r| r.mark == ViewedState::Viewed)
                        .count();
                    assert_eq!(
                        ui.node("panel-viewed").expect("diff viewed").control.name(),
                        format!("{viewed} of {} viewed", rows.len())
                    );
                    let Control::Document { text, .. } =
                        &ui.node("panel-content").expect("diff content").control
                    else {
                        panic!()
                    };
                    let Control::List { rows: headers, .. } =
                        &ui.node("panel-review").expect("collapsed headers").control
                    else {
                        panic!()
                    };
                    assert_eq!(headers.items().len(), rows.len());
                    assert_eq!(text.text().is_empty(), rows.len() == 1);
                    assert!(text.line_numbers().is_none());
                    for (row, header) in rows.iter().zip(headers.items()) {
                        assert!(p.is_collapsed(&row.file.path));
                        assert_eq!(&*header.label, row.file.path);
                        assert!(header.primary_text().contains('›'));
                        assert_eq!(
                            header.primary_text().contains('☑'),
                            row.mark == ViewedState::Viewed
                        );
                        assert_eq!(text.text().contains(&row.file.path), rows.len() > 1);
                    }
                    assert!(!text.text().contains("@@"));
                });
            }
            panel.update(cx, |p, cx| p.toggle_reviewed_fold(cx));
            assert!(ui.input("panel-fold", Input::Activate));
            assert!(ui.take_requests().is_empty());
        }
    }

    for idx in [1, 0] {
        let Control::Document { text, actions, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        let links: Vec<_> = actions.iter().filter(|a| a.name == "Open diff").collect();
        assert_eq!(links.len(), 2);
        let body = text.text();
        let (closed, open, gap) = if cfg!(target_os = "macos") {
            ("", "", " ")
        } else {
            ("›  ", "⌄  ", "  ")
        };
        assert!(body.contains(&format!("{closed}1 changed file{gap}+4 −2")));
        assert!(body.contains(&format!("{open}2 changed files{gap}+2 −1")));
        assert!(!actions.iter().any(|a| a.name == "Open diff for orange.rs"));
        let id = links[idx].id();
        assert!(ui.input("reply", Input::Open(id)));
        let result = ui
            .take_requests()
            .pop()
            .expect("inline diff")
            .run()
            .unwrap();
        assert!(ui.complete(result));
        panel.update(cx, |p, cx| p.select_turn(idx, cx));
        panel.read_with(cx, |p, _| {
            assert_eq!(
                ui.node("panel-scope").unwrap().control.name(),
                p.turns[idx].label
            );
            let (added, removed) = diff_totals(&p.visible_diff().files);
            assert!(change_counts(&ui).ends_with(&format!("+{added} −{removed}")));
        });
    }
}

#[gpui::test]
fn peel_matches_diff_panel_wrap_and_open_in_editor(cx: &mut gpui::TestAppContext) {
    use super::{DiffPanelEvent, LoadedDiff};
    use gpui::{px, size, Modifiers};
    let project = bruhs_os::temp::tempdir().expect("temporary project");
    let root = project.path().canonicalize().expect("canonical root");
    cx.update(|cx| {
        bruhs_ui::init(cx);
        crate::theme::apply_bruhs_theme(cx);
    });
    let (panel, cx) = cx.add_window_view(|_, cx| DiffPanelView::new(cx));
    cx.simulate_resize(size(px(640.), px(480.)));
    let (send, reference) = std::sync::mpsc::channel();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&panel, move |_, event: &DiffPanelEvent, _| {
            if let DiffPanelEvent::OpenInEditor { path, line } = event {
                send.send((path.clone(), *line)).expect("test receiver");
            }
        })
    });
    panel.update(cx, |panel, cx| {
        panel.project_path = Some(root.display().to_string());
        panel.working_tree = LoadedDiff::new(super::parse_unified(&patch()));
        cx.notify();
    });
    cx.run_until_parked();
    let selector = format!("desktop-diff-open-{}", super::element_key("src/code.rs"));
    let button = cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .expect("Open button");
    cx.simulate_click(button.center(), Modifiers::default());
    cx.run_until_parked();
    let event = reference.try_recv().expect("GPUI OpenInEditor");
    assert_eq!(event, ("src/code.rs".into(), Some(27)));

    let (send, actual) = std::sync::mpsc::channel();
    let client = desktop_with_files(
        None,
        Some(&root),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
            .with_panel(Fixture(Some(send))),
        |_| unreachable!(),
    )
    .expect("Peel window");
    let mut ui = Session::new(client, 1280., 740.);
    let complete = |ui: &mut Session<_>| {
        let mut pending = ui.take_requests();
        assert_eq!(pending.len(), 1);
        assert!(ui.complete(pending.pop().expect("job").run().expect("result")));
    };
    assert!(ui.shortcut(peel::Shortcut::character('d', false, false), Some("draft")));
    complete(&mut ui);
    let selector = format!("desktop-diff-gap-{}-1", super::element_key("src/code.rs"));
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
        .expect("GPUI skipped lines between hunks");
    let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
        panic!("Peel working tree")
    };
    assert!(text.text().starts_with("-old\n+new\n"));
    assert!(text.text().ends_with("\n61 unmodified lines\n-a\n+b\n"));
    let lines = &text.line_numbers().unwrap().lines;
    assert_eq!(lines[3].columns, [None, None]);
    assert_eq!(lines[4].columns, [Some(80), None]);
    assert_eq!(lines[5].columns, [None, Some(90)]);
    for (target, folded, viewed) in [
        ("file", true, false),
        ("file", false, false),
        ("viewed", true, true),
        ("file", false, true),
        ("viewed", false, false),
    ] {
        let selector = format!(
            "desktop-diff-{target}-{}",
            super::element_key("src/code.rs")
        );
        let bounds = cx
            .debug_bounds(Box::leak(selector.into_boxed_str()))
            .expect("file header target");
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
        let expected = panel.read_with(cx, |p, _| {
            (
                p.is_collapsed("src/code.rs"),
                p.review_rows()[0].mark == super::ViewedState::Viewed,
            )
        });
        assert_eq!(expected, (folded, viewed), "GPUI {target}");
        let Control::List { rows, .. } = &ui.node("panel-review").unwrap().control else {
            panic!()
        };
        let id = rows.items()[0].id;
        let input = if target == "viewed" {
            Input::Check(id, viewed)
        } else {
            Input::Open(id)
        };
        assert!(ui.input("panel-review", input));
        let Control::List { rows, .. } = &ui.node("panel-review").unwrap().control else {
            panic!()
        };
        let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
            panic!()
        };
        assert_eq!(
            (text.text().is_empty(), rows.items()[0].checked.unwrap()),
            expected,
            "Peel {target}"
        );
        assert!(ui.take_requests().is_empty());
        assert!(reference.try_recv().is_err());
    }
    for (index, expected) in [true, false, true].into_iter().enumerate() {
        if index != 0 {
            let toggle = cx
                .debug_bounds("desktop-diff-wrap")
                .expect("GPUI wrap button");
            cx.simulate_click(toggle.center(), Modifiers::default());
            cx.run_until_parked();
            assert!(ui.input("panel-wrap", Input::Activate));
        }
        let wrap = panel.read_with(cx, |panel, _| panel.wrap);
        assert_eq!(wrap, expected);
        let Control::Document {
            text,
            style: Some(style),
            ..
        } = &ui.node("panel-content").expect("patch").control
        else {
            panic!("missing diff")
        };
        assert_eq!(!style.horizontal_scroll, wrap);
        assert!(text.text().contains("THE_LINE_END 🍊"));
        assert!(ui.take_requests().is_empty());
    }
    panel.update_in(cx, |p, window, cx| p.panel_focus.focus(window, cx));
    cx.run_until_parked();
    cx.dispatch_action(super::FindInDiff);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert!(panel.update_in(cx, |p, window, _| p.find_focus.is_focused(window)));
    assert!(ui.shortcut(
        peel::Shortcut::character('f', false, false),
        Some("panel-content")
    ));
    assert_eq!(ui.take_focus(), Some("panel-find"));
    for (keys, input, expected) in [
        ("c o d e", Input::Edit("code".into()), None),
        ("enter", Input::Activate, Some("code")),
        ("enter", Input::Activate, Some("CODE")),
        ("enter", Input::Activate, None),
        ("shift-enter", Input::Extend, Some("CODE")),
    ] {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        assert!(ui.input("panel-find", input));
        let (index, hits) = panel.read_with(cx, |p, _| {
            (
                p.find_index,
                super::find_in_diff_files(&p.find_query, p.reviewed_files()),
            )
        });
        assert_eq!(hits.len(), 3);
        assert_eq!(
            ui.node("panel-find-count").expect("count").control.name(),
            format!("{} of {}", index + 1, hits.len())
        );
        let Control::Document {
            text,
            style: Some(style),
            ..
        } = &ui.node("panel-content").expect("patch").control
        else {
            panic!("diff document")
        };
        let selected = style.search_match.clone().map(|r| {
            text.text()
                .chars()
                .skip(r.start)
                .take(r.len())
                .collect::<String>()
        });
        assert_eq!(selected.as_deref(), expected);
        assert_eq!(hits[index].line, expected.map(|_| 2));
        assert!(ui.take_requests().is_empty());
    }
    let Control::List { rows, .. } = &ui.node("panel-review").unwrap().control else {
        panic!("review files")
    };
    let id = rows.items()[0].id;
    for command in ["raw", "source"] {
        assert!(ui.input("panel-review", Input::ContextMenu(id, command)));
        assert_eq!(
            ui.node("panel-find-count").unwrap().control.name(),
            "3 of 3"
        );
        let Control::Document {
            text,
            style: Some(style),
            ..
        } = &ui.node("panel-content").unwrap().control
        else {
            panic!("patch")
        };
        if command == "raw" {
            assert_eq!(text.text(), patch());
        } else {
            assert!(text.text().starts_with("-old\n+new\n"));
            assert!(text.text().ends_with("\n61 unmodified lines\n-a\n+b\n"));
        }
        let selected = style.search_match.clone().expect("selected hit");
        assert_eq!(
            text.text()
                .chars()
                .skip(selected.start)
                .take(selected.len())
                .collect::<String>(),
            "CODE"
        );
        assert!(ui.take_requests().is_empty());
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!panel.read_with(cx, |p, _| p.find_open));
    assert!(ui.input("panel-find", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("panel-content"));
    assert!(ui.node("panel-find").is_none());
    assert!(ui.input("panel-open-editor", Input::Activate));
    complete(&mut ui);
    assert!(actual.try_recv().is_err());
    assert!(ui.input("panel-editor-choices", Input::Activate));
    complete(&mut ui);
    assert_eq!(actual.try_recv().expect("Peel editor target"), event);
    assert!(actual.try_recv().is_err());
    assert_eq!(
        ui.node("panel-viewed").expect("count").control.name(),
        "0 of 1 viewed"
    );
}
