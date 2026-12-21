use super::*;
use crate::companion::pages::{Connection, Drafts};
use bruhs_models::{mobile::MobileDevice, Uuid};
use std::sync::Arc;

fn phone(write: bool, draft: &str) -> Session<Inbox> {
    Session::new(inbox(write, draft), 390., 844.)
}

fn inbox(write: bool, draft: &str) -> Inbox {
    let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[
            {"index":5,"reference":"a","role":"user","at_ms":1,"text":"🍊","full_bytes":4,"byte_offset":0,"streaming":false},
            {"index":6,"reference":"b","role":"assistant","at_ms":1,"text":"**Hi**\n\n日本語","full_bytes":17,"byte_offset":0,"streaming":false}
        ],
        "model":"","queued_prompts":0,"laptop_action_required":false
    })).unwrap();
    let mut second = page.thread.clone();
    second.id = "other".into();
    second.title = "Review the navigation changes".into();
    let mut inbox = Inbox::new(vec![page.thread.clone(), second], Default::default()).unwrap();
    inbox.pages.connection = Some(Connection {
        host: "Test".into(),
        terminal: None,
        device: MobileDevice {
            id: Uuid::from_u128(9),
            name: "Test".into(),
            scopes: std::iter::once(MobileScope::Read)
                .chain(write.then_some(MobileScope::Prompt))
                .collect(),
            revoked: false,
            expires_at_ms: i64::MAX,
            last_seen_ms: None,
        },
        answer_files: None,
        device_inputs: None,
        open_web: None,
        read: Arc::new(|_| panic!("message actions are local")),
        model: None,
        save_model: None,
        save_pin: None,
        appearance: None,
        save_appearance: None,
        saved: None,
        submit: None,
        drafts: Some(Drafts {
            values: [("test".to_owned(), draft.to_owned())].into(),
            save: Arc::new(|id, _| {
                assert_eq!(id, "test");
                Ok(())
            }),
        }),
    });
    inbox.opened = Some(0);
    inbox.history = Some(History::Ready(Box::new(Transcript::new(
        Arc::new(page),
        inbox.mode,
        true,
        inbox.can_quote(),
    ))));
    inbox
}

fn target(ui: &Session<Inbox>, label: &str) -> Option<u64> {
    let Control::Document { actions, .. } = &ui.node("history")?.control else {
        return None;
    };
    actions
        .iter()
        .find(|a| a.name.starts_with(label))
        .map(TextAction::id)
}

fn press(ui: &mut Session<Inbox>, label: &str) {
    let id = target(ui, label).unwrap();
    assert!(ui.input("history", Input::Open(id)));
}

#[test]
fn phone_tablet_restores_drafts_and_resets_actions_on_switch() {
    let mut ui = phone(true, "");
    ui.resize(834., 1210.);
    let Some(History::Ready(transcript)) = &ui.model().history else {
        panic!("loaded thread");
    };
    let page = transcript.source().clone();
    let mut other = page.clone();
    other.thread = ui.model().threads[1].clone();
    other.messages.clear();
    assert!(ui.input("message", Input::Edit("local draft 🍊".into())));
    press(&mut ui, "You,");
    assert!(target(&ui, "Quote message").is_some());
    assert!(ui.input("thread-sidebar", Input::Open(1)));
    assert!(ui.node("message").is_none());
    ui.dispatch(Action::Read(1, None, Some(Arc::new(other))));
    assert_eq!(ui.take_focus(), Some("back"));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        panic!("other composer");
    };
    assert!(value.is_empty());
    assert!(ui.input("thread-sidebar", Input::Open(0)));
    ui.dispatch(Action::Read(0, None, Some(Arc::new(page))));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        panic!("original composer");
    };
    assert_eq!(value, "local draft 🍊");
    assert!(target(&ui, "Quote message").is_none());
}

#[test]
fn phone_composer_uses_the_loaded_model_and_names_provider_defaults() {
    let mut inbox = inbox(true, "");
    inbox.pages.connection.as_mut().unwrap().submit = Some(Arc::new(|_| panic!("display only")));
    let Some(History::Ready(transcript)) = &inbox.history else {
        panic!("loaded thread");
    };
    let mut page = transcript.source().clone();
    let mut ui = Session::new(inbox, 834., 1210.);
    for (catalog, loaded, label) in [
        ("cursor/default", "cursor/default", "Cursor"),
        ("cursor/default", "gpt-5.4", "GPT-5.4"),
        ("gpt-5.4", "", "Bruhs"),
    ] {
        page.thread.model = catalog.into();
        page.model = loaded.into();
        ui.dispatch(Action::Read(0, None, Some(Arc::new(page.clone()))));
        assert_eq!(
            ui.node("thread-model").unwrap().control.name(),
            format!("Thread model, {label}")
        );
    }
}

#[test]
fn phone_empty_thread_respects_prompt_access_and_shows_the_provider() {
    for (write, expected) in [
        (true, bruhs_ui::tokens::CHAT_HERO_GENERAL),
        (false, "No messages yet"),
    ] {
        let mut ui = phone(write, "");
        let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
            "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
            "messages":[],"model":"cursor/default","queued_prompts":0,"laptop_action_required":false
        }))
        .unwrap();
        ui.dispatch(Action::Read(0, None, Some(Arc::new(page))));
        assert_eq!(ui.node("empty-title").unwrap().control.name(), expected);
        assert_eq!(ui.node("empty-model").unwrap().control.name(), "Cursor");
        assert!(ui.node("history").is_none());
        assert_eq!(ui.node("message").is_some(), write);
    }
}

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
fn message_actions_full_message_has_its_own_line_below_the_menu() {
    let page: MobileThreadSnapshot = serde_json::from_value(serde_json::json!({
        "thread":{"id":"test","title":"Test","project":"local","state":"idle","updated_at_ms":1},
        "messages":[{"index":5,"reference":"a","role":"user","at_ms":1,"text":"🍊",
            "full_bytes":8,"byte_offset":4,"streaming":false}],
        "model":"","queued_prompts":0,"laptop_action_required":false
    }))
    .unwrap();
    let transcript = Transcript::new(Arc::new(page), ThemeMode::Light, true, true);
    let targets = &transcript.menu.targets;
    let menu = targets.iter().find(|t| t.name.ends_with("ago")).unwrap();
    let full = targets.iter().find(|t| t.name == "Full message 6").unwrap();
    assert!(full.utf16.start > menu.utf16.end);
    assert_eq!(transcript.snapshot().utf16_len(), full.utf16.end);
    assert!(transcript.full_links().is_none());
}

#[test]
fn message_actions_quote_source_after_emoji_preserve_draft_and_never_send() {
    let mut ui = phone(true, "Draft");
    let Control::Document { actions, text, .. } = &ui.node("history").unwrap().control else {
        panic!()
    };
    let body = actions
        .iter()
        .find(|a| a.name.starts_with("Bruhs,"))
        .unwrap();
    let units: Vec<_> = text.text().encode_utf16().collect();
    assert_eq!(
        String::from_utf16(&units[body.utf16.clone()]).unwrap(),
        "Hi\n日本語"
    );
    press(&mut ui, "Bruhs,");
    let old = target(&ui, "Quote message").unwrap();
    press(&mut ui, "Quote message");
    assert_eq!(ui.take_focus(), Some("message"));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Draft\n\n> **Hi**\n> \n> 日本語\n\n");
    assert!(!ui.input("history", Input::Open(old)));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn message_actions_read_access_only_allows_copy_and_supersedes_feedback() {
    let mut ui = phone(false, "");
    press(&mut ui, "You,");
    assert!(target(&ui, "Quote message").is_none());
    press(&mut ui, "Copy message");
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(target(&ui, "Copied").is_some());
    press(&mut ui, "Bruhs,");
    press(&mut ui, "Copy message");
    assert!(!ui.complete(old));
    let current = ui.take_requests().pop().unwrap();
    assert_eq!(current.delay(), Some(Duration::from_millis(1500)));
    assert!(ui.complete(current.run().unwrap()));
    assert!(target(&ui, "Copied").is_none());
    assert!(ui.node("message").is_none());
}

#[test]
fn message_actions_reject_oversized_quote_without_mutating_the_draft() {
    let draft = "a".repeat(RESPONSE_BYTES - 10);
    assert_eq!(quoted(&draft, "🍊").unwrap().len(), RESPONSE_BYTES);
    assert!(quoted(&draft, "🍊!").is_none());
    let mut ui = phone(true, &draft);
    press(&mut ui, "Bruhs,");
    press(&mut ui, "Quote message");
    assert!(ui
        .node("draft-mode")
        .unwrap()
        .control
        .name()
        .contains("32 KiB"));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        panic!()
    };
    assert_eq!(*value, draft);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn terminal_requires_permission_and_stops_when_closed() {
    use crate::companion::pages::terminal::Feed;
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        task::Poll,
    };
    struct Example(Arc<AtomicBool>, bool);
    impl Drop for Example {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    impl Feed for Example {
        fn poll_frame(
            &mut self,
            _: &mut std::task::Context<'_>,
        ) -> Poll<Result<Option<String>, crate::companion::paired::Failure>> {
            if self.1 {
                return Poll::Pending;
            }
            self.1 = true;
            Poll::Ready(Ok(Some("synthetic terminal".into())))
        }
    }
    for exit in ["denied", "back", "background", "pair", "disconnect"] {
        let allowed = exit != "denied";
        let stopped = Arc::new(AtomicBool::new(false));
        let done = stopped.clone();
        let mut model = inbox(false, "");
        let connection = model.pages.connection.as_mut().unwrap();
        connection.device.scopes.insert(MobileScope::TerminalInput);
        if allowed {
            connection.device.scopes.insert(MobileScope::Terminal);
        }
        connection.terminal = Some(Arc::new(move || Box::new(Example(done.clone(), false))));
        let paired = crate::companion::paired::Paired::with_test_inbox(model);
        let mut ui = Session::new(paired, 390., 844.);
        assert_eq!(ui.node("view-terminal").is_some(), allowed);
        if !allowed {
            continue;
        }
        assert!(ui.input("view-terminal", Input::Activate));
        ui.poll_local(|| {});
        assert!(
            matches!(&ui.node("terminal-screen").unwrap().control,Control::Document{text,..} if text.text()=="synthetic terminal")
        );
        assert!(ui.node("terminal-input").is_none() && ui.node("send").is_none());
        assert!(!stopped.load(Ordering::SeqCst));
        match exit {
            "background" => ui.set_active(false),
            "pair" => assert!(ui.open_url("bruhs://pair?url=review")),
            "disconnect" => ui.dispatch(Action::Connection(
                crate::companion::paired::Event::Disconnect,
            )),
            _ => assert!(ui.input("terminal-back", Input::Activate)),
        }
        assert!(
            stopped.load(Ordering::SeqCst),
            "terminal still subscribed after {exit}"
        );
        assert!(ui.node("terminal-screen").is_none());
        if exit == "back" {
            assert!(ui.node("history").is_some());
        }
    }
}

#[test]
fn terminal_stale_screens_disappear_on_disconnect_and_revocation() {
    use crate::companion::{pages::terminal::Feed, paired::Failure};
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        task::Poll,
    };
    struct Synthetic(usize, bool);
    impl Feed for Synthetic {
        fn poll_frame(
            &mut self,
            _: &mut std::task::Context<'_>,
        ) -> Poll<Result<Option<String>, Failure>> {
            if self.1 {
                return Poll::Ready(Err(if self.0 == 0 {
                    Failure::Unavailable
                } else {
                    Failure::Access
                }));
            }
            self.1 = true;
            Poll::Ready(Ok(Some("temporary".into())))
        }
    }
    let mut model = inbox(true, "preserve draft");
    let c = model.pages.connection.as_mut().unwrap();
    c.device.scopes.insert(MobileScope::Terminal);
    c.saved = Some(crate::companion::prompts::Saved::new(
        vec![],
        Arc::new(|_, _| Ok(())),
    ));
    let watches = AtomicUsize::new(0);
    c.terminal = Some(Arc::new(move || {
        Box::new(Synthetic(watches.fetch_add(1, Ordering::SeqCst), false))
    }));
    let mut ui = Session::new(model, 390., 844.);
    assert!(ui.input("thread-options", Input::Activate));
    assert!(ui.input("view-terminal", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("terminal-screen").is_some());
    ui.poll_local(|| {});
    assert!(ui.node("terminal-screen").is_none());
    assert!(ui.input("terminal-retry", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("terminal-screen").is_some());
    ui.poll_local(|| {});
    assert!(ui.node("terminal-screen").is_none());
    assert!(ui.node("terminal-retry").is_none());
    assert!(
        matches!(&ui.node("message").unwrap().control,Control::Editor{value,..} if value == "preserve draft")
    );
}

#[path = "message_tests/terminal.rs"]
mod terminal;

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
fn phone_earlier_messages_uses_the_bruhs_outline_in_both_themes() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut model = inbox(false, "");
        model.mode = mode;
        let Some(History::Ready(page)) = &mut model.history else {
            panic!("thread")
        };
        Arc::make_mut(&mut page.page).next_before = Some(1);
        let ui = Session::new(model, 390., 844.);
        let node = ui.node("earlier").expect("earlier messages");
        let Control::Button { style, .. } = &node.control else {
            panic!("button")
        };
        let theme = appearance::theme_for(mode);
        let expected = appearance::outline(&theme, theme.window);
        let actual = style
            .as_ref()
            .expect("earlier messages fell back to a stock button");
        assert!(actual.text == expected.text);
        assert_eq!(actual.border, expected.border);
        assert_eq!(actual.radius, expected.radius);
        assert!(node.bounds.height >= 44.);
    }
}

#[test]
fn phone_history_does_not_repeat_the_earlier_messages_action_in_the_reply() {
    let model = inbox(false, "");
    let Some(History::Ready(page)) = &model.history else {
        panic!("thread")
    };
    let mut data = page.page.as_ref().clone();
    data.next_before = Some(1);
    let history = Transcript::new(Arc::new(data), ThemeMode::Dark, true, false);
    assert_eq!(history.cursor(), Some(1));
    assert!(
        history.snapshot().text().starts_with("🍊"),
        "pagination notice leaked into the transcript"
    );
}

#[test]
fn phone_read_only_footer_opens_grants_and_returns_to_the_same_thread() {
    for (width, height) in [(320., 480.), (390., 844.), (834., 1210.)] {
        let mut ui = Session::new(inbox(false, ""), width, height);
        let footer = ui
            .node("reply-access")
            .expect("missing read-only connection details");
        assert!(footer.bounds.height >= 44.);
        assert!(footer.bounds.y + footer.bounds.height <= height);
        assert_eq!(
            footer.control.accessibility_label(),
            Some("Read only. View connection details")
        );
        assert!(ui.node("message").is_none());
        let original = target(&ui, "You,").unwrap();
        assert!(ui.input("reply-access", Input::Activate));
        assert_eq!(
            ui.node("read").unwrap().control.name(),
            "Read threads, allowed"
        );
        assert_eq!(
            ui.node("prompt").unwrap().control.name(),
            "Send prompts, not allowed"
        );
        assert!(ui.node("history").is_none());
        assert!(ui.input("back", Input::Activate));
        assert_eq!(target(&ui, "You,"), Some(original));
        assert!(ui.node("reply-access").is_some());
        assert!(ui.take_requests().is_empty());
        assert!(Session::new(inbox(true, ""), width, height)
            .node("reply-access")
            .is_none());
    }
}

#[test]
fn phone_tablet_projectless_thread_has_a_visible_name_and_an_inset_mark() {
    struct Cell(Rows, Theme);
    impl App for Cell {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, self.1).expect("custom thread cell")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let mut inbox = inbox(false, "");
        inbox.threads[0].project.clear();
        inbox.threads[0].branch = "main".into();
        inbox.threads[0].model = "claude-sonnet-4-6".into();
        let ui = Session::new(inbox, 834., 1210.);
        let Control::List { rows, .. } = &ui.node("thread-sidebar").unwrap().control else {
            panic!("sidebar");
        };
        let theme = appearance::theme_for(mode);
        let row = Session::new(
            Cell(rows.clone(), theme),
            220.,
            f64::from(rows.cell_height_at(0).unwrap()),
        );
        assert_eq!(
            row.node("project").unwrap().control.name(),
            "Without project",
            "projectless chat lost its visible project label"
        );
        let mark = row.node("mark").unwrap().bounds;
        assert_eq!((mark.width, mark.height), (16., 16.));
        let badge = row
            .backgrounds()
            .iter()
            .find(|b| b.bounds.width == 32. && b.bounds.height == 32.)
            .expect("chat badge");
        assert_eq!((mark.x - badge.bounds.x, mark.y - badge.bounds.y), (8., 8.));
        assert_eq!(badge.radius, 8);
        assert!(badge.color == theme.surface);
        let spoken = rows.items()[0].display_text(", ");
        assert!(
            spoken.contains("Without project")
                && spoken.contains("main")
                && spoken.contains("Idle")
        );
    }
}

#[test]
fn phone_project_groups_show_the_branch_and_keep_drafts_private() {
    struct Row(Rows, usize);
    impl App for Row {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0
                .cell(self.1, appearance::theme())
                .expect("project group row")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut model = inbox(true, "unpublished note");
    model.threads[0].branch = "fix/first".into();
    model.threads[1].branch = "feature/second".into();
    model.opened = None;
    model.filter = bruhs_models::logic::mobile_directory::Filter::Projects;
    model.refresh();
    let rows = model.results.clone();
    let cell = |i| {
        Session::new(
            Row(rows.clone(), i),
            340.,
            f64::from(rows.cell_height_at(i).unwrap()),
        )
    };
    let second = cell(rows.position(1).unwrap());
    assert_eq!(
        second.node("project").unwrap().control.name(),
        "feature/second",
        "grouped rows must display their branch"
    );
    assert!(second.node("mark").is_none());
    let first = cell(rows.position(0).unwrap());
    assert_eq!(
        first.node("project").unwrap().control.name(),
        "Draft: unpublished note"
    );
    let spoken = rows.items()[rows.position(0).unwrap()].display_text(", ");
    assert!(spoken.contains("draft") && !spoken.contains("unpublished note"));
    let group = cell(0);
    assert_eq!(group.node("group").unwrap().control.name(), "local");
    assert_eq!(group.node("count").unwrap().control.name(), "2");
    assert!(group.node("arrow").is_some());
    model.query = "Test".into();
    model.refresh();
    assert!(Session::new(Row(model.results.clone(), 0), 340., 44.)
        .node("arrow")
        .is_none());
}

#[test]
fn phone_streaming_status_stays_out_of_selected_text() {
    let mut model = inbox(false, "");
    let Some(History::Ready(page)) = &mut model.history else {
        panic!("loaded thread");
    };
    for text in ["", "First token", "First token 🍊"] {
        let mut next = page.source().clone();
        let reply = next.messages.last_mut().unwrap();
        reply.streaming = true;
        reply.text = text.into();
        reply.full_bytes = text.len();
        page.update(Arc::new(next));
        let snapshot = page.snapshot();
        if text.is_empty() {
            assert!(snapshot.text().contains("Streaming"));
        } else {
            assert!(
                !snapshot.text().contains("Streaming\n"),
                "streaming status leaked into selectable reply text"
            );
            assert!(snapshot.text().ends_with(text));
        }
    }
    let ui = Session::new(model, 390., 844.);
    assert!(target(&ui, "Bruhs, streaming, First token 🍊").is_some());
}

#[test]
fn phone_tablet_status_fits_the_tracked_face() {
    struct Cell(Rows);
    impl App for Cell {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0
                .cell(0, appearance::theme_for(ThemeMode::Dark))
                .expect("chat row")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    use bruhs_models::mobile::MobileThreadState;
    for state in [
        MobileThreadState::Running,
        MobileThreadState::NeedsApproval,
        MobileThreadState::Idle,
    ] {
        let mut inbox = inbox(false, "");
        inbox.threads[0].state = state;
        inbox.threads[0].model = "claude-sonnet-4-6".into();
        let ui = Session::new(inbox, 834., 1210.);
        let Control::List { rows, .. } = &ui.node("thread-sidebar").unwrap().control else {
            panic!("sidebar");
        };
        let row = Session::new(Cell(rows.clone()), 220., 73.);
        let status = row.node("state").expect("status");
        let Control::Label {
            text,
            style: Some(style),
            ..
        } = &status.control
        else {
            panic!("styled status");
        };
        let required = f64::from(appearance::small_action_width(text, style.text.size));
        assert!(
            status.bounds.width >= required,
            "tablet sidebar truncates its status: {text:?}"
        );
        assert!(status.bounds.x + status.bounds.width <= 220.);
    }
}

#[test]
fn phone_untimed_reply_leaves_only_a_message_gap_until_its_menu_opens() {
    for at in [None, Some(0), Some(1)] {
        let mut model = inbox(true, "");
        let Some(History::Ready(page)) = &mut model.history else {
            panic!("loaded thread");
        };
        let mut data = page.source().clone();
        let reply = data.messages.last_mut().unwrap();
        reply.at_ms = at;
        reply.text = "```rs\nfn run() {}\n```".into();
        reply.full_bytes = reply.text.len();
        page.update(Arc::new(data));
        let line = page
            .menu
            .anchors
            .last()
            .unwrap()
            .meta
            .as_ref()
            .unwrap()
            .clone();
        let original = page.snapshot();
        let layout = original
            .runs()
            .iter()
            .find(|r| r.utf16 == line)
            .unwrap()
            .paragraph
            .unwrap();
        let gap = layout.before + layout.line_height + layout.after - 12;
        if at == Some(1) {
            assert!(gap >= 44);
        } else {
            assert_eq!(gap, 16, "empty message action row takes a full tap target");
        }
        let mut ui = Session::new(model, 390., 844.);
        press(&mut ui, "Bruhs,");
        let Control::Document { text, actions, .. } = &ui.node("history").unwrap().control else {
            panic!("history");
        };
        assert_eq!(text.appended_since(&original), Some(original.byte_len()));
        for title in ["Copy message", "Quote message"] {
            let action = actions.iter().find(|a| a.name == title).unwrap();
            assert_eq!(action.utf16, line);
            assert_eq!(action.button.as_ref().unwrap().width, Some(44));
        }
        press(&mut ui, "Bruhs,");
        assert!(target(&ui, "Copy message").is_none());
    }
}

#[test]
fn phone_transcript_status_tracks_snapshot_without_changing_copied_messages() {
    use bruhs_models::mobile::MobileThreadState;

    let mut ui = phone(true, "draft");
    let Some(History::Ready(page)) = &ui.model().history else {
        panic!("loaded thread");
    };
    let mut next = page.source().clone();
    let original = page.snapshot();
    press(&mut ui, "Bruhs,");
    next.thread.state = MobileThreadState::Running;
    next.queued_prompts = 2;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    let Control::Document {
        text,
        reveals,
        actions,
        ..
    } = &ui.node("history").unwrap().control
    else {
        panic!("history");
    };
    assert!(
        text.text().contains("Working…"),
        "missing Working… indicator"
    );
    assert!(text.text().ends_with("Working…\nQueued on computer (2)"));
    assert!(text.same_document(&original));
    assert_eq!(
        copied_without_reveals(&text.text(), 0..text.utf16_len(), reveals),
        Some(original.text())
    );
    assert!(actions
        .iter()
        .all(|action| action.utf16.end <= original.utf16_len()));
    assert!(target(&ui, "Quote message").is_some());
    assert!(ui.node("outbox").is_none());

    next.thread.state = MobileThreadState::Idle;
    next.queued_prompts = 1;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("history");
    };
    assert!(!text.text().contains("Working…"));
    assert!(text.text().ends_with("Queued on computer (1)"));
    next.queued_prompts = 0;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("history");
    };
    assert_eq!(text.appended_since(&original), Some(original.byte_len()));
    assert_eq!(text.text(), original.text());
    assert!(target(&ui, "Quote message").is_some());
}

#[test]
fn phone_transcript_status_hides_stale_work_and_keeps_the_computer_queue_separate() {
    use crate::companion::outbox::{Outbox, State};
    use bruhs_models::mobile::{MobileQueuedPrompt, MobileThreadState};

    for local in [false, true] {
        let mut model = inbox(local, "");
        if local {
            model.outbox = Some(
                Outbox::new(
                    Arc::new(|_| {
                        Ok(State {
                            items: vec![MobileQueuedPrompt {
                                id: Uuid::from_u128(1),
                                thread_id: "test".into(),
                                text: "Local reply".into(),
                                issue: None,
                            }],
                            pending: None,
                        })
                    }),
                    Arc::new(|| panic!("unexpected probe")),
                    Arc::new(|_, _| panic!("unexpected delivery")),
                )
                .unwrap(),
            );
        }
        let Some(History::Ready(page)) = &model.history else {
            panic!("loaded thread");
        };
        let mut next = page.source().clone();
        next.thread.state = MobileThreadState::Running;
        next.queued_prompts = 3;
        let mut ui = Session::new(model, 390., 844.);
        ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
        let history = |ui: &Session<Inbox>| {
            let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
                panic!("history");
            };
            text.text()
        };
        assert!(history(&ui).contains("Working…"));
        ui.dispatch(Action::Read(0, None, None));
        assert!(!history(&ui).contains("Working…"));
        assert!(history(&ui).ends_with("Queued on computer (3)"));
        if local {
            assert_eq!(
                ui.node("outbox").unwrap().control.name(),
                "Outbox (1), Queued"
            );
        }
        next.queued_prompts = 0;
        ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
        assert!(history(&ui).ends_with("Working…"));
        assert!(!history(&ui).contains("Queued on computer"));
        assert_eq!(ui.node("outbox").is_some(), local);
    }
}

#[test]
fn phone_transcript_status_shows_the_computer_queue_below_an_empty_thread() {
    let mut ui = phone(false, "");
    let Some(History::Ready(page)) = &ui.model().history else {
        panic!("loaded thread");
    };
    let mut next = page.source().clone();
    next.messages.clear();
    next.queued_prompts = 1;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
    let title = ui.node("empty-title").unwrap();
    let queue = ui.node("computer-queue").unwrap();
    assert_eq!(queue.control.name(), "Queued on computer (1)");
    assert!(queue.bounds.y >= title.bounds.y + title.bounds.height);
    assert!(ui.node("thread-working").is_none());
}

#[test]
fn phone_transcript_status_keeps_the_selection_and_stream_after_pagination() {
    use bruhs_models::mobile::MobileThreadState;

    let mut ui = phone(false, "");
    let Some(History::Ready(page)) = &ui.model().history else {
        panic!("loaded thread");
    };
    let mut next = page.source().clone();
    next.thread.state = MobileThreadState::Running;
    next.next_before = Some(5);
    next.messages[1].streaming = true;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    assert!(ui.take_requests().iter().any(|r| r.key() == Some("follow")));
    let mut older = next.clone();
    older.next_before = None;
    older.messages.truncate(1);
    older.messages[0].index = 4;
    older.messages[0].reference = "older".into();
    older.queued_prompts = 9;
    ui.dispatch(Action::Read(0, Some(5), Some(Arc::new(older))));
    let history = |ui: &Session<Inbox>| {
        let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
            panic!("history");
        };
        text.clone()
    };
    let full = history(&ui);
    assert!(full.starts_at_top());
    assert!(full.text().ends_with("Working…"));
    assert!(!full.text().contains("Queued on computer"));
    ui.resize(834., 1210.);
    assert_eq!(history(&ui).appended_since(&full), Some(full.byte_len()));
    next.queued_prompts = 4;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    let changed = history(&ui);
    assert!(!changed.starts_at_top());
    assert_eq!(changed.remap_utf16(&full, 0..2), Some(0..2));
    let reply = &mut next.messages[1];
    reply.text.push_str(" continued");
    reply.full_bytes = reply.text.len();
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
    let latest = history(&ui);
    assert!(latest.text().contains("日本語 continued"));
    assert!(latest.text().ends_with("Working…\nQueued on computer (4)"));
    assert_eq!(latest.remap_utf16(&changed, 0..2), Some(0..2));
    assert!(target(&ui, "Bruhs, streaming, **Hi**\n\n日本語 continued").is_some());
}

#[test]
fn apple_diff_totals_follow_the_visible_page_and_exclude_file_headers() {
    use crate::companion::pages::{Data, Request};
    use bruhs_models::mobile::MobileTextPage;
    let mut model = inbox(true, "keep draft");
    let host = model.pages.connection.as_mut().unwrap();
    host.device.scopes.insert(MobileScope::Diff);
    host.read = Arc::new(|request| {
        let Request::Text {
            source: TextSource::Diff,
            offset,
            ..
        } = request
        else {
            panic!("unexpected request");
        };
        let first = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1,2 @@\n-old\n+🍊\n+two\n";
        Ok(Data::Text(MobileTextPage {
            revision: "rev".into(),
            text: if offset == 0 { first } else { "-three\n" }.into(),
            offset,
            next_offset: (offset == 0).then_some(first.len()),
            source_truncated: false,
        }))
    });
    let mut ui = Session::new(model, 390., 844.);
    for (button, expected) in [
        ("view-diff", "On this page  +2  −1"),
        ("next", "On this page  +0  −1"),
        ("previous", "On this page  +2  −1"),
    ] {
        assert!(ui.input(button, Input::Activate));
        let work = ui
            .take_requests()
            .into_iter()
            .find(|job| job.delay().is_none())
            .unwrap();
        assert!(ui.complete(work.run().unwrap()));
        let totals = &ui.node("diff-totals").expect("missing page totals").control;
        assert_eq!(totals.name(), expected);
        let Control::Document { text, .. } = &ui.node("diff").unwrap().control else {
            panic!()
        };
        assert!(!text.text().contains("On this page"));
    }
    assert!(ui.input("back", Input::Activate));
    assert!(ui.node("diff-totals").is_none());
}

#[test]
fn phone_project_disclosures_toggle_once_and_search_opens_a_thread() {
    for (width, height) in [(390., 844.), (834., 1210.)] {
        let mut model = inbox(false, "");
        model.opened = None;
        let mut ui = Session::new(model, width, height);
        assert!(ui.input("filter", Input::Activate));
        assert!(ui.input("projects", Input::Activate));
        let rows = &ui.model().results;
        let group = rows.items()[0].id;
        assert_eq!(rows.items()[0].label.as_ref(), "local, 2 threads");
        assert_eq!(
            rows.disclosure_at(0),
            Some(true),
            "project heading must expose its expanded state"
        );
        assert!(ui.input("results", Input::Open(group)));
        let rows = &ui.model().results;
        assert_eq!(rows.disclosure_at(0), Some(false));
        assert_eq!(rows.items().len(), 1);
        assert!(ui.model().opened().is_none());
        assert!(ui.input("results", Input::Select(group)));
        assert!(ui.input("results", Input::ToggleCheck));
        assert_eq!(ui.model().results.disclosure_at(0), Some(true));
        assert_eq!(ui.node("results").unwrap().selected, Some(group));
        assert!(ui.input("results", Input::Activate));
        assert_eq!(ui.model().results.disclosure_at(0), Some(false));
        assert_eq!(
            ui.take_announcements(),
            ["local, Collapsed", "local, Expanded", "local, Collapsed"]
        );
        assert!(ui.input("search-inbox", Input::Activate));
        assert!(ui.input("search", Input::Edit("local".into())));
        let rows = &ui.model().results;
        assert_eq!(rows.disclosure_at(0), None);
        assert_eq!(rows.items().len(), 3);
        let first = rows.items()[1].id;
        let second = rows.items()[2].id;
        assert_eq!(ui.node("results").unwrap().selected, Some(first));
        assert!(!ui.input("results", Input::Open(group)));
        assert!(ui.take_announcements().is_empty());
        assert!(ui.input("search", Input::Up));
        assert_eq!(ui.node("results").unwrap().selected, Some(first));
        assert!(ui.input("search", Input::Down));
        assert_eq!(ui.node("results").unwrap().selected, Some(second));
        assert!(ui.input("search", Input::Activate));
        assert_eq!(ui.model().opened, Some(second));
        assert!(ui.input("back", Input::Activate));
        assert!(ui.input("search", Input::Cancel));
        assert_eq!(ui.model().results.disclosure_at(0), Some(false));
    }
}

#[test]
fn phone_project_search_navigates_from_the_first_thread_with_an_empty_query() {
    let mut model = inbox(false, "");
    model.threads[1].project = "other".into();
    model.opened = None;
    let mut ui = Session::new(model, 834., 1210.);
    assert!(ui.input("filter", Input::Activate));
    assert!(ui.input("projects", Input::Activate));
    assert!(ui.input("search-inbox", Input::Activate));
    let selected = |ui: &Session<Inbox>| ui.node("results").unwrap().selected;
    assert_eq!(
        selected(&ui),
        Some(0),
        "project search must start on a thread"
    );
    assert!(ui.input("search", Input::Down));
    assert_eq!(selected(&ui), Some(1));
    assert!(ui.input("search", Input::Up));
    assert_eq!(selected(&ui), Some(0));
    assert!(ui.input("search", Input::Activate));
    assert_eq!(ui.model().opened, Some(0));
    assert!(ui.take_announcements().is_empty());
    assert!(ui.input("back", Input::Activate));
    assert!(ui.input("search", Input::Cancel));
    assert!(ui.node("search").is_none());
    assert_eq!(ui.model().results.disclosure_at(0), Some(true));
}

#[path = "message_tests/live.rs"]
mod live;

#[test]
fn failed_draft_stays_blocked_when_returning_to_its_thread() {
    use crate::companion::paired::Failure;
    let mut model = inbox(true, "");
    let connection = model.pages.connection.as_mut().unwrap();
    connection.submit = Some(Arc::new(|_| panic!("local edits only")));
    connection.drafts.as_mut().unwrap().save = Arc::new(|thread, text| {
        if thread == "test" && text == "Unsaved café" {
            Err(Failure::Storage)
        } else {
            Ok(())
        }
    });
    let Some(History::Ready(transcript)) = &model.history else {
        panic!("loaded thread")
    };
    let first = transcript.source().clone();
    let mut second = first.clone();
    second.thread = model.threads[1].clone();
    let mut ui = Session::new(model, 834., 1210.);
    assert!(ui.input("message", Input::Edit("Unsaved café".into())));
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("thread-sidebar", Input::Open(1)));
    ui.dispatch(Action::Read(1, None, Some(Arc::new(second))));
    assert!(ui.input("message", Input::Edit("Other message".into())));
    assert!(ui.node("draft-mode").is_none());
    assert!(ui.input("thread-sidebar", Input::Open(0)));
    ui.dispatch(Action::Read(0, None, Some(Arc::new(first))));
    assert!(
        matches!(&ui.node("message").unwrap().control, Control::Editor{value,..} if value=="Unsaved café")
    );
    assert!(
        ui.node("draft-mode").is_some(),
        "switching threads forgot the failed draft save"
    );
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("message", Input::Edit("Saved".into())));
    assert!(ui.node("draft-mode").is_none());
    assert!(ui.node("send").unwrap().control.is_enabled());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn draft_access_loss_closes_the_paired_session() {
    use crate::companion::paired::{Failure, Paired};
    let mut model = inbox(true, "Keep");
    model
        .pages
        .connection
        .as_mut()
        .unwrap()
        .drafts
        .as_mut()
        .unwrap()
        .save = Arc::new(|_, _| Err(Failure::Access));
    let mut ui = Session::new(Paired::with_test_inbox(model), 390., 844.);
    assert!(ui.input("message", Input::Edit("Another line".into())));
    assert!(
        ui.node("error").is_some(),
        "lost draft access left the thread visible"
    );
    assert!(ui.node("history").is_none());
    assert!(ui.node("message").is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn accepted_prompt_keeps_the_draft_if_clearing_storage_fails() {
    use crate::companion::{commands::Outcome, paired::Failure};
    let mut model = inbox(true, "Ready");
    let connection = model.pages.connection.as_mut().unwrap();
    connection.submit = Some(Arc::new(|_| Ok(Outcome::Accepted)));
    connection.drafts.as_mut().unwrap().save = Arc::new(|_, value| {
        assert!(value.is_empty());
        Err(Failure::Storage)
    });
    let mut ui = Session::new(model, 390., 844.);
    assert!(ui.input("send", Input::Activate));
    let receipt = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(receipt));
    assert!(
        matches!(&ui.node("message").unwrap().control,Control::Editor{value,..} if value=="Ready"),
        "failed storage clear erased the local draft"
    );
    assert!(ui.node("draft-mode").is_some());
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_history_prepend_keeps_selection_on_the_original_repeated_message() {
    for phone in [true, false] {
        let mut model = inbox(false, "");
        let Some(History::Ready(current)) = model.history.take() else {
            panic!("loaded transcript")
        };
        let mut recent = current.source().clone();
        recent.next_before = Some(5);
        let mut earlier = recent.clone();
        earlier.next_before = None;
        for message in &mut earlier.messages {
            message.index -= 2;
            message.reference.push_str("-earlier");
        }
        let mut history = Transcript::new(Arc::new(recent), model.mode, phone, false);
        let before = history.snapshot();
        assert!(history.prepend(Arc::new(earlier)));
        let after = history.snapshot();
        assert!(after.starts_at_top());
        if phone {
            let shifted = after.utf16_len() - before.utf16_len();
            assert_eq!(
                after.remap_utf16(&before, 0..2),
                Some(shifted..shifted + 2),
                "pagination lost the selected reply"
            );
        } else {
            assert!(!after.same_document(&before));
        }
    }
}

#[test]
fn phone_default_model_button_fits_its_mark_and_label() {
    struct Composer(Inbox);
    impl App for Composer {
        type Action = Action;
        fn view(&self) -> View<Action> {
            self.0.phone_composer(
                &self.0.threads[0],
                "",
                true,
                Rect {
                    width: 402.,
                    height: 844.,
                    ..Default::default()
                },
            )
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }
    let ui = Session::new(Composer(inbox(true, "")), 402., 844.);
    let model = ui.node("thread-model").expect("model picker");
    assert_eq!(model.control.name(), "Bruhs");
    let Control::Button {
        style: Some(style), ..
    } = &model.control
    else {
        panic!("styled model button")
    };
    assert_eq!(
        style.accessibility_label.as_deref(),
        Some("Thread model, Bruhs")
    );
    assert!(style.image.is_some() && !style.icon_only);
    let minimum = 34. + f64::from(appearance::small_action_width(" Bruhs", style.text.size));
    assert!(
        model.bounds.width >= minimum,
        "fallback provider mark clipped the model name"
    );
    assert!(model.bounds.x + model.bounds.width <= ui.node("thread-options").unwrap().bounds.x);
}

fn streaming_reply(ui: &mut Session<Inbox>) -> MobileThreadSnapshot {
    let Some(History::Ready(page)) = &ui.model().history else {
        panic!("loaded thread")
    };
    let mut next = page.source().clone();
    let reply = &mut next.messages[1];
    reply.streaming = true;
    reply.text = "Route\n\n```rust\nlet city = \"京都\";".into();
    reply.full_bytes = reply.text.len();
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    press(ui, "Bruhs, streaming,");
    assert!(ui.node("copy-message").is_some());
    next
}

#[test]
fn streaming_actions_follow_an_appended_reply_across_reference_changes() {
    let mut ui = phone(true, "");
    let mut next = streaming_reply(&mut ui);
    let Some(History::Ready(page)) = &ui.model().history else {
        panic!("loaded thread")
    };
    let old = page.snapshot();
    let Control::Button { action, .. } = &ui.node("quote-message").unwrap().control else {
        panic!("quote")
    };
    let stale = action.clone();
    let reply = &mut next.messages[1];
    reply.reference = "second".into();
    reply.text.push_str("\n```");
    reply.full_bytes = reply.text.len();
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next.clone()))));
    assert!(
        ui.node("copy-message").is_some(),
        "streaming update dismissed the message actions"
    );
    let Some(History::Ready(page)) = &ui.model().history else {
        panic!("loaded thread")
    };
    assert_eq!(page.snapshot().appended_since(&old), Some(old.byte_len()));
    ui.dispatch(stale);
    assert!(ui.node("quote-message").is_some());
    assert!(ui.input("quote-message", Input::Activate));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        panic!("composer")
    };
    assert_eq!(
        value,
        "> Route\n> \n> ```rust\n> let city = \"京都\";\n> ```\n\n"
    );
    press(&mut ui, "Bruhs, streaming,");
    let reply = &mut next.messages[1];
    reply.reference = "final".into();
    reply.streaming = false;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
    assert!(ui.node("copy-message").is_none());
    assert!(target(&ui, "Quote message").is_some());
}

#[test]
fn streaming_copy_feedback_does_not_claim_a_completed_reply() {
    let mut ui = phone(false, "");
    let mut next = streaming_reply(&mut ui);
    assert!(ui.input("copy-message", Input::Activate));
    let reply = &mut next.messages[1];
    reply.text.push_str("\n```");
    reply.full_bytes = reply.text.len();
    reply.streaming = false;
    ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
    assert!(
        target(&ui, "Copied").is_none(),
        "completed reply claimed an earlier partial copy"
    );
}

#[test]
fn streaming_actions_never_follow_replaced_messages() {
    for change in 0..5 {
        let mut ui = phone(true, "");
        let mut next = streaming_reply(&mut ui);
        let reply = &mut next.messages[1];
        reply.text.push_str(" more");
        reply.full_bytes = reply.text.len();
        reply.reference = "next".into();
        match change {
            0 => reply.text.replace_range(..5, "Guide"),
            1 => reply.at_ms = Some(2),
            2 => reply.byte_offset = 1,
            3 => reply.index += 1,
            _ => next.messages[0].reference = "replacement".into(),
        }
        ui.dispatch(Action::Read(0, None, Some(Arc::new(next))));
        assert!(ui.node("copy-message").is_none());
    }
}

#[test]
fn apple_diff_copy_expires_and_keeps_the_raw_page() {
    use crate::companion::pages::Data;
    use bruhs_models::mobile::MobileTextPage;
    use std::cell::RefCell;
    const PATCH: &str = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1,2 @@\n-old\n+🍊\n+two\n";
    let mut model = inbox(false, "");
    let host = model.pages.connection.as_mut().unwrap();
    host.device.scopes.insert(MobileScope::Diff);
    host.read = Arc::new(|_| {
        Ok(Data::Text(MobileTextPage {
            revision: "sample".into(),
            text: PATCH.into(),
            offset: 0,
            next_offset: None,
            source_truncated: false,
        }))
    });
    let mut ui = Session::new(model, 390., 844.);
    assert!(ui.input("view-diff", Input::Activate));
    let load = ui.take_requests().pop().unwrap();
    assert!(ui.complete(load.run().unwrap()));
    let copied = Rc::new(RefCell::new(String::new()));
    let recorded = copied.clone();
    ui.set_clipboard_writer(move |value| {
        *recorded.borrow_mut() = value.to_string();
        true
    });
    let copy = || Action::Changes(Change::Copy);
    ui.dispatch(copy());
    assert_eq!(
        copied.borrow().as_str(),
        PATCH,
        "diff copy skipped the host clipboard"
    );
    let previous = ui
        .take_requests()
        .pop()
        .expect("copy feedback never expires");
    assert_eq!(previous.delay(), Some(Duration::from_millis(1500)));
    let previous = previous.run().unwrap();
    ui.dispatch(copy());
    assert!(!ui.complete(previous));
    let current = ui.take_requests().pop().unwrap();
    assert!(ui.complete(current.run().unwrap()));
    ui.set_clipboard_writer(|_| false);
    ui.dispatch(copy());
    assert!(ui.take_requests().is_empty());
    ui.dispatch(Action::Changes(Change::Close));
    ui.set_clipboard_writer(|_| panic!("closed diff cannot be copied"));
    ui.dispatch(copy());
}

#[test]
fn phone_review_questions_publish_selection_without_submitting_answers() {
    for multiple in [true, false] {
        let mut model = inbox(true, "");
        model.pages.connection.as_mut().unwrap().submit =
            Some(Arc::new(|_| panic!("unexpected submission")));
        let Some(History::Ready(page)) = &model.history else {
            unreachable!()
        };
        let mut snapshot = page.source().clone();
        let question = serde_json::json!({
            "request_id": "guide", "turn_generation": 4, "review_hash": "choices",
            "responding": false,
            "questions": [{
                "header": "Guide", "question": "Which stops?", "multiSelect": multiple,
                "options": [{"label": "Café"}, {"label": "Museum"}]
            }]
        });
        snapshot.question = Some(serde_json::from_value(question).unwrap());
        let mut ui = Session::with_scroll_areas(model, 390., 844.);
        ui.dispatch(Action::Read(0, None, Some(Arc::new(snapshot))));
        assert!(ui.input("option-0", Input::Activate));
        assert_eq!(
            ui.node("option-0").unwrap().control.toggled(),
            Some(true),
            "visible answer choice had no native selected state"
        );
        assert_eq!(ui.node("option-0").unwrap().control.is_checkbox(), multiple);
        assert!(ui.input("option-1", Input::Activate));
        assert_eq!(
            ui.node("option-0").unwrap().control.toggled(),
            Some(multiple)
        );
        assert_eq!(ui.node("option-1").unwrap().control.toggled(), Some(true));
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_review_question_preserves_context_while_the_keyboard_is_visible() {
    let mut model = inbox(true, "");
    model.pages.connection.as_mut().unwrap().submit =
        Some(Arc::new(|_| panic!("unexpected submission")));
    let Some(History::Ready(page)) = &model.history else {
        unreachable!()
    };
    let mut snapshot = page.source().clone();
    let question = serde_json::json!({
        "request_id": "guide", "turn_generation": 4, "review_hash": "choices",
        "responding": false,
        "questions": [{
            "header": "Guide", "question": "Which stops?", "multiSelect": true,
            "options": [{"label": "Café"}, {"label": "Museum"}, {"label": "Garden walk"}]
        }]
    });
    snapshot.question = Some(serde_json::from_value(question).unwrap());
    let mut ui = Session::with_scroll_areas(model, 390., 410.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(snapshot))));
    assert!(ui.input("answer", Input::Edit("Keep my answer".into())));
    for (width, height) in [(390., 410.), (844., 235.), (390., 844.)] {
        ui.resize(width, height);
        assert!(
            ui.node("history").unwrap().bounds.height >= 44.,
            "question form hid the conversation behind the keyboard"
        );
        for key in ["answer", "option-0", "submit-answers", "skip-question"] {
            assert!(
                ui.node(key).unwrap().bounds.height >= 44.,
                "collapsed {key}"
            );
        }
    }
}

#[test]
fn phone_review_permission_keeps_the_input_and_decisions_reachable_in_compact_windows() {
    let mut model = inbox(true, "");
    let conn = model.pages.connection.as_mut().unwrap();
    conn.submit = Some(Arc::new(|_| panic!("unexpected submission")));
    conn.device.scopes.insert(MobileScope::Approve);
    let Some(History::Ready(page)) = &model.history else {
        unreachable!()
    };
    let mut snapshot = page.source().clone();
    snapshot.permission = Some(bruhs_models::mobile::MobilePermission {
        request_id: "edit".into(),
        turn_generation: 4,
        review_hash: "guide".into(),
        tool: "Edit".into(),
        input: "guide.md".into(),
        can_allow: false,
    });
    let mut ui = Session::with_scroll_areas(model, 844., 235.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(snapshot))));
    assert!(
        ui.node("approval-review").unwrap().bounds.height >= 44.,
        "compact permission card hid the tool input"
    );
    assert!(
        ui.node("history").unwrap().bounds.height >= 44.,
        "compact permission card hid the conversation"
    );
    assert!(ui.node("deny").unwrap().bounds.height >= 44.);
    assert!(!ui.input("allow", Input::Activate));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn switching_threads_rejects_edits_before_the_next_editor_mounts() {
    let mut model = inbox(true, "pending");
    let conn = model.pages.connection.as_mut().unwrap();
    conn.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("late draft write"));
    let mut ui = Session::new(model, 834., 1210.);
    assert!(ui.input("thread-sidebar", Input::Open(1)));
    assert!(ui.node("message").is_none());
    ui.dispatch(Action::Draft("stale".into()));
}
