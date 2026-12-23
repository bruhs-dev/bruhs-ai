use super::*;

#[test]
fn phone_list_markers_use_their_visible_width_and_keep_copyable_spaces() {
    let source = "- café 🍊\n\n9. **first**\n10. second";
    let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[{"index":0,"reference":"list","role":"assistant","at_ms":1,
            "text":source,"full_bytes":source.len(),"byte_offset":0,"streaming":false}],
        "model":"","queued_prompts":0,"laptop_action_required":false
    }))
    .unwrap();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let transcript = Transcript::new(Arc::new(page.clone()), mode, true, true);
        let snapshot = transcript.snapshot();
        let text = snapshot.text();
        assert!(text.starts_with("• café 🍊\n9. first\n10. second"));
        let runs = snapshot.runs();
        for (label, indent, before) in [("•", 18, 0), ("9.", 28, 12), ("10.", 38, 4)] {
            let run = runs
                .iter()
                .find(|r| &text[r.bytes.clone()] == label)
                .unwrap();
            let p = run.paragraph.unwrap();
            assert_eq!(p.first_line_inset, Some(0));
            assert_eq!(p.inset, indent, "{label} continuation");
            assert_eq!(p.before, before);
            assert_eq!(
                run.style.foreground,
                Some(peel::Rgb::from_hex(
                    appearance::prose_for(mode).palette.text[3]
                ))
            );
        }
    }
}

#[test]
fn phone_reply_snippet_preserves_the_language_body_and_token_colors() {
    let source =
        "🍊\n\n```rs example\nlet item = 42;\n\tprintln!(\"🍊\");\n\n```\n\n~~~unknown\nplain\n~~~";
    let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[{"index":0,"reference":"code","role":"assistant","at_ms":1,
            "text":source,"full_bytes":source.len(),"byte_offset":0,"streaming":false}],
        "model":"","queued_prompts":0,"laptop_action_required":false
    }))
    .unwrap();
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let transcript = Transcript::new(Arc::new(page.clone()), mode, true, true);
        let snapshot = transcript.snapshot();
        let text = snapshot.text();
        let units: Vec<_> = text.encode_utf16().collect();
        let mut blocks = Vec::new();
        snapshot.visit_snippets(0..units.len(), |_, s| {
            blocks.push((s.label, String::from_utf16(&units[s.utf16]).unwrap()));
        });
        assert_eq!(blocks.len(), 2, "phone reply lost its code blocks");
        assert_eq!(
            blocks[0],
            ("Rust", "let item = 42;\n\tprintln!(\"🍊\");\n".into())
        );
        assert_eq!(blocks[1], ("Code", "plain".into()));
        let color = |needle: &str| {
            let at = text.find(needle).unwrap();
            snapshot
                .runs()
                .iter()
                .find(|r| r.bytes.contains(&at))
                .unwrap()
                .style
                .foreground
        };
        assert_ne!(color("let"), color("item"));
        assert_ne!(color("42"), color("item"));
        assert!(!text.contains("Copy"));
    }

    let mut page = page;
    page.messages[0].full_bytes += 1;
    let short = Transcript::new(Arc::new(page.clone()), ThemeMode::Dark, true, true);
    let snapshot = short.snapshot();
    let start = snapshot
        .text()
        .split("let item")
        .next()
        .unwrap()
        .encode_utf16()
        .count();
    assert!(snapshot.snippet_at(start).unwrap().partial);
    page.messages[0].byte_offset = 1;
    let tail = Transcript::new(Arc::new(page), ThemeMode::Dark, true, true);
    assert!(!tail.snapshot().has_snippets());
}

#[test]
fn phone_transcript_notices_are_distinct_from_the_selectable_reply_source() {
    let model = inbox(true, "");
    let Some(History::Ready(page)) = model.history else {
        panic!("loaded thread")
    };
    let mut page = page.source().clone();
    let raw = "See [details](https://example.org)";
    let warning = "Build stopped. Check the project on your computer.";
    page.messages[0].role = "assistant".into();
    page.messages[0].text = raw.into();
    page.messages[0].full_bytes = raw.len();
    page.messages[1].text = warning.into();
    page.messages[1].full_bytes = warning.len();
    page.messages[1].notice = Some(warning.into());
    let mut empty = page.messages[1].clone();
    empty.index += 1;
    empty.reference = "missing".into();
    empty.text.clear();
    empty.full_bytes = 0;
    empty.notice = None;
    page.messages.push(empty);
    let page = Arc::new(page);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        let transcript = Transcript::new(page.clone(), mode, true, true);
        let snapshot = transcript.snapshot();
        let text = snapshot.text();
        assert!(text.starts_with(raw));
        for notice in [
            warning,
            "No reply received. Check the agent on your computer.",
        ] {
            assert_eq!(text.matches(notice).count(), 1);
            let at = text.find(notice).unwrap();
            let run = snapshot
                .runs()
                .into_iter()
                .find(|run| run.bytes.contains(&at))
                .unwrap();
            let paragraph = run.paragraph.expect("reply warning lost its layout");
            assert_eq!(paragraph.inset, 25);
            assert_eq!(paragraph.line_height, 21);
            assert_eq!(run.style.size, 14);
            assert_eq!(
                run.style.foreground,
                Some(peel::Rgb::from_hex(
                    appearance::prose_for(mode).palette.text[2]
                ))
            );
        }
        assert_eq!(
            transcript
                .menu
                .targets
                .iter()
                .filter(|t| t.name.ends_with("Message actions"))
                .count(),
            1
        );
        let desktop = Transcript::new(page.clone(), mode, false, true).snapshot();
        assert!(desktop.text().contains(warning));
    }
}

#[test]
fn failed_pin_is_announced_without_changing_the_saved_thread() {
    use crate::companion::paired::Failure;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut model = inbox(true, "keep this draft");
    model.read_only = true;
    let attempts = AtomicUsize::new(0);
    model.pages.connection.as_mut().unwrap().save_pin = Some(Arc::new(move |id, value| {
        assert_eq!(id, "test");
        let attempt = attempts.fetch_add(1, Ordering::Relaxed);
        assert_eq!(value, attempt < 2);
        match attempt {
            0 => Err(Failure::Storage),
            1 => Ok(()),
            2 => Err(Failure::Storage),
            _ => panic!("unexpected save attempt"),
        }
    }));
    let mut ui = Session::new(model, 390., 844.);
    for (failed, pinned) in [(true, false), (false, true), (true, true)] {
        assert!(ui.input("pin", Input::Activate));
        assert_eq!(ui.model().pins().contains("test"), pinned);
        assert_eq!(ui.node("pin-error").is_some(), failed);
        let announcements = ui.take_announcements();
        if failed {
            assert_eq!(
                announcements,
                ["Couldn’t update the pin."],
                "failed pin change was silent"
            );
        } else {
            assert!(announcements.is_empty());
        }
    }
    ui.dispatch(Action::Back);
    assert!(ui.node("pin-error").is_none());
}

#[test]
fn offline_read_only_history_requires_a_current_grant() {
    use crate::companion::paired::Paired;
    for case in ["expired", "revoked", "missing"] {
        let mut model = inbox(false, "");
        model.read_only = true;
        let device = &mut model.pages.connection.as_mut().unwrap().device;
        match case {
            "expired" => device.expires_at_ms = 0,
            "revoked" => device.revoked = true,
            _ => device.scopes.clear(),
        }
        let mut ui = Session::new(Paired::with_test_inbox(model), 390., 844.);
        ui.dispatch(Action::Read(0, None, None));
        assert!(ui.node("history").is_none(), "{case}");
        assert!(ui.node("error").is_some(), "{case}");
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_header_reports_read_only_outages_and_restores_the_project_after_refresh() {
    use crate::companion::outbox::{Outbox, State};
    struct Header(Inbox);
    impl App for Header {
        type Action = Action;
        fn view(&self) -> View<Action> {
            column(self.0.phone_header(
                &self.0.threads[0],
                Rect {
                    width: 390.,
                    height: 844.,
                    ..Default::default()
                },
            ))
        }
        fn update(&mut self, event: Action, cx: &mut Context<Action>) {
            self.0.update(event, cx);
        }
    }
    let mut model = inbox(false, "");
    model.read_only = true;
    model
        .pages
        .connection
        .as_mut()
        .unwrap()
        .device
        .scopes
        .insert(MobileScope::Diff);
    let Some(History::Ready(page)) = &model.history else {
        unreachable!()
    };
    let page = Arc::new(page.source().clone());
    let mut ui = Session::new(Header(model), 390., 844.);
    assert_eq!(ui.node("status").unwrap().control.name(), "local");
    assert!(ui.node("view-diff").is_some());
    ui.dispatch(Action::Read(0, None, None));
    assert_eq!(
        ui.node("status").unwrap().control.name(),
        "Offline",
        "the read-only thread header still shows the project while offline"
    );
    assert!(ui.node("view-diff").is_none());
    assert!(ui.node("refresh").is_some());
    ui.dispatch(Action::Read(0, None, Some(page)));
    assert_eq!(ui.node("status").unwrap().control.name(), "local");
    assert!(ui.node("view-diff").is_some());

    let mut unpaired = inbox(true, "Keep this draft");
    unpaired.pages.connection = None;
    let mut queue = Outbox::new(
        Arc::new(|_| Ok(State::default())),
        Arc::new(|| panic!("no queued work")),
        Arc::new(|_, _| panic!("no delivery")),
    )
    .unwrap();
    queue.set_offline(true);
    unpaired.outbox = Some(queue);
    let ui = Session::new(Header(unpaired), 390., 844.);
    assert_eq!(ui.node("status").unwrap().control.name(), "Offline");
}

#[test]
fn phone_reservation_error_wraps_before_the_back_button() {
    use crate::companion::{creation::Event, pages::Tab, paired::Failure};
    let mut model = inbox(true, "");
    model.opened = None;
    model.history = None;
    model.opening = Some(Default::default());
    model.pages.tab = Tab::Create;
    let connection = model.pages.connection.as_mut().unwrap();
    connection.device.scopes.insert(MobileScope::LinkedDrafts);
    connection.submit = Some(Arc::new(|_| panic!("unexpected reservation")));
    let mut ui = Session::with_scroll_areas(model, 320., 520.);
    ui.dispatch(Action::Creation(Event::Reserved(Err(Failure::Unavailable))));
    let error = ui.node("progress").expect("reservation feedback");
    assert!(error.control.name().contains("uncertain"));
    assert!(
        matches!(&error.control, Control::Label { style:Some(style), .. } if style.wrap_label)
            && error.bounds.height >= 38.,
        "reservation feedback is restricted to one line"
    );
    let back = ui.node("close-progress").expect("return to the draft");
    assert!(back.bounds.y >= error.bounds.y + error.bounds.height);
    assert!(back.bounds.height >= 44.);
    assert!(ui.input("close-progress", Input::Activate));
    assert!(ui.node("progress").is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_project_picker_selects_only_the_current_filter() {
    for (width, height) in [(390., 844.), (834., 1210.)] {
        let mut model = inbox(false, "");
        model.opened = None;
        model.threads[1].project = "other".into();
        let mut ui = Session::new(model, width, height);
        let active = |ui: &Session<Inbox>| {
            let Control::List { active, .. } = &ui.node("project-list").unwrap().control else {
                panic!("project choices");
            };
            *active
        };
        let selected = |ui: &Session<Inbox>| ui.node("project-list").unwrap().selected;
        assert!(ui.input("filter", Input::Activate));
        assert_eq!(active(&ui), None);
        assert_eq!(
            selected(&ui),
            None,
            "all projects incorrectly preselected a named project"
        );
        assert!(ui.input("project-list", Input::Open(1)));
        assert_eq!(ui.model().project.as_deref(), Some("other"));
        assert_eq!(ui.model().results.items().len(), 1);
        assert!(ui.input("filter", Input::Activate));
        assert_eq!(active(&ui), Some(1));
        assert_eq!(selected(&ui), Some(1));
        assert!(ui.input("project-list", Input::Up));
        assert_eq!(selected(&ui), Some(0));
        assert_eq!(active(&ui), Some(1));
        assert!(ui.input("filter", Input::Activate));
        assert!(ui.node("project-list").is_none());
        assert_eq!(ui.model().project.as_deref(), Some("other"));
        assert!(ui.input("filter", Input::Activate));
        assert_eq!(selected(&ui), Some(1));
        assert!(ui.input("all", Input::Activate));
        assert_eq!(ui.model().project, None);
        assert_eq!(ui.model().results.items().len(), 2);
        assert!(ui.input("filter", Input::Activate));
        assert_eq!(active(&ui), None);
        assert_eq!(selected(&ui), None);
    }
}

#[test]
fn phone_read_only_details_suspend_only_the_foreground_transcript() {
    use crate::companion::paired::{Event, Paired};
    let model = Paired::with_test_inbox(inbox(false, ""));
    let mut ui = Session::with_scroll_areas(model, 390., 844.);
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("missing history");
    };
    let history = text.clone();
    assert!(ui.model().suspended_document().is_none());
    assert!(ui.input("reply-access", Input::Activate));
    assert!(ui.node("history").is_none());
    let id = ui
        .model()
        .suspended_document()
        .expect("read-only details discarded the open transcript");
    assert!(peel::TextBuffer::for_document(&id)
        .snapshot()
        .same_document(&history));
    assert!(ui.input("back", Input::Activate));
    assert!(ui.model().suspended_document().is_none());
    assert!(ui.input("reply-access", Input::Activate));
    ui.set_active(false);
    assert!(ui.model().suspended_document().is_none());
    ui.set_active(true);
    assert!(ui.model().suspended_document().is_some());
    ui.dispatch(Action::Connection(Event::Disconnect));
    assert!(ui.model().suspended_document().is_none());
    for expired in [false, true] {
        let mut model = inbox(false, "");
        let device = &mut model.pages.connection.as_mut().unwrap().device;
        device.revoked = !expired;
        if expired {
            device.expires_at_ms = 0;
        }
        let mut ui = Session::new(Paired::with_test_inbox(model), 390., 844.);
        assert!(ui.input("reply-access", Input::Activate));
        assert!(ui.model().suspended_document().is_none());
    }
}

#[test]
fn streaming_appends_keep_earlier_actions_and_retire_changed_recipients() {
    let mut ui = phone(true, "Draft");
    let mut next = streaming_reply(&mut ui);
    let original = target(&ui, "You,").unwrap();
    let mut tail = target(&ui, "Bruhs, streaming,").unwrap();
    for (reference, more) in [("b", " 京都"), ("revised", " 🍊")] {
        let reply = &mut next.messages[1];
        reply.reference = reference.into();
        reply.text.push_str(more);
        reply.full_bytes = reply.text.len();
        ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
        assert_eq!(
            target(&ui, "You,"),
            Some(original),
            "append replaced an unchanged earlier action"
        );
        assert!(!ui.input("history", Input::Open(tail)));
        tail = target(&ui, "Bruhs, streaming,").unwrap();
    }
    assert!(ui.input("history", Input::Open(original)));
    let quote = target(&ui, "Quote message").unwrap();
    next.messages[1].text.push('!');
    next.messages[1].full_bytes += 1;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    assert_eq!(target(&ui, "Quote message"), Some(quote));
    next.messages[0].reference = "other".into();
    next.messages[1].text.push('?');
    next.messages[1].full_bytes += 1;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
    assert!(!ui.input("history", Input::Open(quote)));
    assert_eq!(target(&ui, "Quote message"), None);
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        panic!("composer");
    };
    assert_eq!(value, "Draft");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn completing_a_stream_keeps_prior_controls_but_refreshes_old_timestamps() {
    let mut ui = phone(false, "");
    let mut page = streaming_reply(&mut ui);
    let mut transcript = Transcript::new(Arc::new(page.clone()), ThemeMode::Light, true, false);
    let previous = transcript.menu.targets.clone();
    let prefix = previous[0].id();
    let stamp = previous[1].id();
    assert!(previous[1].name.ends_with(" ago"));
    let mut outdated = Transcript::new(Arc::new(page.clone()), ThemeMode::Light, true, false);
    let old_stamp = Rc::make_mut(&mut outdated.menu.targets).get_mut(1).unwrap();
    old_stamp.name = "Now".into();
    let expired = old_stamp.id();
    let reply = &mut page.messages[1];
    reply.streaming = false;
    reply.text.push_str("\n```");
    reply.full_bytes = reply.text.len();
    let next = Arc::new(page);
    transcript.update(next.clone());
    outdated.update(next);
    let after = &transcript.menu.targets;
    assert_eq!(
        after[0].id(),
        prefix,
        "completion replaced an earlier control"
    );
    assert_eq!(after[1].id(), stamp);
    assert_ne!(after[2].id(), previous[2].id());
    assert!(!after[2].name.contains("streaming"));
    assert_ne!(outdated.menu.targets[1].id(), expired);
    assert_eq!(outdated.menu.targets[1].name, previous[1].name);
}
