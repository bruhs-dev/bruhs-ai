use super::*;
use bruhs_models::api::UsageInfo;

mod context;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod export;
mod fork;

fn window() -> (Session<Sidebar>, Log) {
    let (model, log) = test_model(None);
    (Session::new(model, 1280., 740.), log)
}

fn deliver(ui: &mut Session<impl App>, log: &Log, turn: usize, event: Event) {
    log.borrow()[turn].borrow_mut().send(event);
    ui.poll_local(|| {});
}

fn usage(input: u64, output: u64, context: Option<u64>) -> UsageInfo {
    UsageInfo {
        input_tokens: input,
        output_tokens: output,
        context_tokens: context,
        ..Default::default()
    }
}

fn finish(ui: &mut Session<impl App>, log: &Log, turn: usize, answer: &str, used: UsageInfo) {
    deliver(ui, log, turn, Event::Text(answer.into()));
    deliver(
        ui,
        log,
        turn,
        Event::Result {
            answer: answer.into(),
            duration_ms: 42_000,
            usage: Some(used),
        },
    );
    deliver(ui, log, turn, Event::Done);
}

fn document(
    ui: &Session<Sidebar>,
) -> (TextSnapshot, Vec<(String, Action)>, Vec<peel::HoverReveal>) {
    let Control::Document {
        text,
        actions,
        reveals,
        ..
    } = &ui.node("reply").unwrap().control
    else {
        panic!("transcript")
    };
    let names = actions
        .iter()
        .map(|a| (a.name.clone(), a.action.clone()))
        .collect();
    (text.clone(), names, reveals.to_vec())
}

fn utf16(text: &str, needle: &str) -> usize {
    let at = text.find(needle).expect(needle);
    text[..at].encode_utf16().count()
}

fn open(ui: &mut Session<Sidebar>, name: &str) -> bool {
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        return false;
    };
    let Some(id) = actions
        .iter()
        .find(|a| a.name == name)
        .map(peel::TextAction::id)
    else {
        return false;
    };
    ui.input("reply", Input::Open(id))
}

#[test]
fn a_settled_reply_ends_with_gpui_meta_hidden_until_its_turn_is_hovered() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, 0, Event::Text("Partial".into()));
    let (live, _, reveals) = document(&ui);
    assert!(!live.text().contains("Cite in composer"));
    assert!(reveals.is_empty());
    finish(&mut ui, &log, 0, " answer", usage(1_234, 56_000, None));
    let (done, _, _) = document(&ui);
    assert_eq!(done.appended_since(&live), Some(live.text().len()));
    let (text, actions, reveals) = document(&ui);
    let text = text.text();
    let text = text.as_str();
    let meta = text.lines().last().expect("meta line");
    assert!(
        meta.starts_with("Cite in composer  Copy  Export  Fork  codex/test 42s 1.2k in, 56k out "),
        "{meta:?}"
    );
    let names: Vec<_> = actions.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Cite in composer",
            "Copy response",
            "Export reply",
            "Fork from this response"
        ]
    );
    let end = text.encode_utf16().count();
    assert_eq!(
        reveals,
        [peel::HoverReveal {
            hover: utf16(text, "Partial answer")..end,
            shown: utf16(text, "Cite in composer")..end,
        }]
    );
}

#[test]
fn a_select_all_copy_of_the_transcript_leaves_every_meta_row_out() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "First answer", usage(1, 2, None));
    send(&mut ui, "Next question");
    finish(&mut ui, &log, 1, "Second answer", usage(1, 2, None));
    let (text, _, reveals) = document(&ui);
    assert_eq!(reveals.len(), 2);
    let all = text.text();
    let copied = peel::copied_without_reveals(&all, 0..text.utf16_len(), &reveals)
        .expect("the selection holds meta rows");
    for word in ["Question", "First answer", "Next question", "Second answer"] {
        assert!(copied.contains(word), "{copied:?}");
    }
    for word in ["Cite in composer", "Copy", "Fork", "codex/test"] {
        assert!(!copied.contains(word), "{copied:?}");
    }
    assert!(copied.contains("First answer\n"), "{copied:?}");
    let answer = utf16(&all, "First answer");
    let words = answer..answer + "First answer".len();
    assert_eq!(peel::copied_without_reveals(&all, words, &reveals), None);
}

#[test]
fn the_meta_row_takes_its_height_from_the_gap_before_the_next_prompt() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "First answer", usage(1, 2, None));
    send(&mut ui, "Next question");
    let text = reply(&ui);
    let meta = text
        .runs()
        .into_iter()
        .find(|run| text.text()[run.bytes.clone()].contains("Copy"))
        .and_then(|run| run.paragraph)
        .expect("meta paragraph");
    let height = if cfg!(target_os = "macos") { 26 } else { 24 };
    assert_eq!((meta.line_height, meta.before), (height, 8));
    let at = text.text().find("Next question").unwrap();
    let gap = text
        .runs()
        .into_iter()
        .rev()
        .find(|run| run.bytes.end <= at && text.text()[run.bytes.clone()] == *"\n")
        .and_then(|run| run.paragraph)
        .expect("gap paragraph");
    assert_eq!(gap.line_height + meta.line_height + meta.before, 60);
}

#[test]
fn failed_replies_end_with_their_error_and_no_meta_row() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, 0, Event::Failed("Provider error".into()));
    let (text, actions, reveals) = document(&ui);
    assert!(!text.text().contains("Copy"));
    assert!(actions.iter().all(|(name, _)| name != "Copy response"));
    assert!(reveals.is_empty());
}

#[test]
fn copy_writes_the_reply_and_shows_copied_until_the_timer() {
    let (mut ui, log) = window();
    let clipboard = Rc::new(RefCell::new(Vec::new()));
    let sink = clipboard.clone();
    ui.set_clipboard_writer(move |value| {
        sink.borrow_mut().push(value.to_owned());
        true
    });
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "**Exact** answer", usage(1, 2, None));
    ui.take_requests();
    assert!(open(&mut ui, "Copy response"));
    assert_eq!(*clipboard.borrow(), ["**Exact** answer"]);
    assert!(reply(&ui).text().contains("Cite in composer  Copied  "));
    let delays: Vec<_> = ui
        .take_requests()
        .into_iter()
        .filter_map(|r| r.delay())
        .collect();
    assert!(
        delays.contains(&std::time::Duration::from_millis(1_500)),
        "{delays:?}"
    );
    let Some((_, Action::Meta(copied))) = document(&ui)
        .1
        .into_iter()
        .find(|(name, _)| name == "Copied")
    else {
        panic!("copied action");
    };
    let crate::snapshot::MetaEvent::Copy(index) = copied else {
        panic!("copy event");
    };
    let key = ui.model().threads[&ui.model().current].key;
    ui.dispatch(Action::Meta(crate::snapshot::MetaEvent::Copied(key, index)));
    assert!(reply(&ui).text().contains("Cite in composer  Copy  "));
}

#[test]
fn cite_adds_the_reply_as_a_citation_chip_and_focuses_the_draft() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Quoted answer", usage(1, 2, None));
    assert!(ui.input("draft", Input::Edit("See ".into())));
    ui.take_focus();
    assert!(open(&mut ui, "Cite in composer"));
    let thread = &ui.model().threads[&ui.model().current];
    assert_eq!(thread.draft, "See “Quoted answer” ");
    assert!(matches!(
        &thread.chips[..],
        [bruhs_models::logic::context_chip::ContextChip {
            kind: bruhs_models::logic::context_chip::ChipKind::Citation { quote, message_id, .. },
            ..
        }] if quote == "Quoted answer" && message_id == "1"
    ));
    let caret = "See “Quoted answer” ".len();
    assert_eq!(ui.take_editor_focus(), Some(("draft", Some(caret))));
}

#[test]
fn the_context_ring_reads_the_latest_reply_with_usage_and_keeps_its_window() {
    let (mut ui, log) = window();
    assert!(ui.node("context-ring").is_none());
    send(&mut ui, "Question");
    deliver(&mut ui, &log, 0, Event::Usage(usage(10, 1, Some(84_000))));
    assert_eq!(
        ui.node("context-ring")
            .and_then(|n| n.control.accessibility_label()),
        Some("Context window, 42%, 84k of 200k")
    );
    finish(&mut ui, &log, 0, "Answer", usage(500, 20, None));
    assert_eq!(
        ui.model().threads[&ui.model().current]
            .reply
            .latest_context_reading(),
        Some(bruhs_models::logic::context_meter::ContextReading {
            used: 84_000,
            window: 200_000
        })
    );
    send(&mut ui, "Again");
    assert_eq!(
        ui.node("context-ring")
            .and_then(|n| n.control.accessibility_label()),
        Some("Context window, 42%, 84k of 200k")
    );
    deliver(&mut ui, &log, 1, Event::Usage(usage(170_000, 1, None)));
    assert_eq!(
        ui.node("context-ring")
            .and_then(|n| n.control.accessibility_label()),
        Some("Context window, 85%, 170k of 200k")
    );
}

#[test]
fn copying_in_another_thread_clears_the_first_threads_copied_label() {
    let (mut ui, log) = window();
    ui.set_clipboard_writer(|_| true);
    send(&mut ui, "First question");
    finish(&mut ui, &log, 0, "First answer", usage(1, 2, None));
    let first = ui.model().threads[&ui.model().current].key;
    assert!(open(&mut ui, "Copy response"));
    assert!(reply(&ui).text().contains("Cite in composer  Copied  "));
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    send(&mut ui, "Second question");
    finish(&mut ui, &log, 1, "Second answer", usage(1, 2, None));
    assert!(open(&mut ui, "Copy response"));
    assert!(reply(&ui).text().contains("Cite in composer  Copied  "));
    assert!(ui.input("threads", Input::Open(first)));
    assert_eq!(ui.model().threads[&ui.model().current].key, first);
    let text = reply(&ui).text();
    assert!(text.contains("First answer"), "{text:?}");
    assert!(text.contains("Cite in composer  Copy  "), "{text:?}");
    assert!(!text.contains("Copied"), "{text:?}");
}

#[test]
fn thread_import_palette_cancels_without_changing_chat_or_saving() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let (mut app, log) = test_model(None);
    app.dock.library.source = Some(path.clone());
    app.dock.library.writable = true;
    let count = app.threads.len();
    let mut ui = Session::new(app, 1120., 750.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("keep this".into())));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Import thread".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "Import thread is missing from the command palette"
    );
    assert_eq!(ui.take_focus(), Some("thread-import-query"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads.len(), count);
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep this");
    assert!(!path.exists());
    assert!(log.borrow().is_empty());
}

#[test]
fn move_in_palette_preserves_the_current_draft_when_preview_is_canceled() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let (mut app, calls) = test_model(None);
    app.dock.library.source = Some(path.clone());
    app.dock.library.writable = true;
    let mut ui = Session::new(app, 1060., 750.);
    assert!(ui.input("draft", Input::Edit("Not yet".into())));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Move in".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "Move in is missing from the command palette"
    );
    assert_eq!(ui.take_focus(), Some("move-in-folder"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "Not yet");
    assert!(calls.borrow().is_empty());
    assert!(!path.exists());
}

#[cfg(target_os = "macos")]
#[test]
fn response_actions_show_named_mac_icons_with_text_fallback() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "An answer 🍊", usage(42, 4, None));
    let Control::Document {
        text,
        actions,
        reveals,
        ..
    } = &ui.node("reply").unwrap().control
    else {
        panic!()
    };
    let text = text.text();
    let units: Vec<u16> = text.encode_utf16().collect();
    for (name, fallback) in [
        ("Copy response", "Copy"),
        ("Export reply", "Export"),
        ("Fork from this response", "Fork"),
    ] {
        let a = actions
            .iter()
            .find(|a| a.name == name)
            .expect("accessible action");
        let Some(button) = &a.button else {
            panic!("Completed reply actions have no Mac icons")
        };
        assert!(
            button.style.icon_only
                && button.style.svg.is_some()
                && button.style.svg_size == Some(14)
        );
        assert_eq!(
            String::from_utf16(&units[a.utf16.clone()]).unwrap(),
            fallback
        );
        assert!(reveals[0].shown.contains(&a.utf16.start));
    }
    assert!(actions
        .iter()
        .find(|a| a.name == "Cite in composer")
        .unwrap()
        .button
        .is_none());
}
