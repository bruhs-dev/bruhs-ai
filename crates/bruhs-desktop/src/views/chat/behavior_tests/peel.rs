use super::{
    chat_window, send, start_turn, unbounded_channel, AgentUiEvent, Rc, RefCell, TestAppContext,
};
use bruhs_peel::chat::{desktop, Event, Turn};
use peel::{Control, Input, Session};
use std::task::{Context, Poll};

pub(super) struct Reply(pub(super) tokio::sync::mpsc::UnboundedReceiver<Event>);
impl Turn for Reply {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Event> {
        self.0.poll_recv(cx).map(|event| event.expect("test event"))
    }
}

#[gpui::test]
fn peel_matches_desktop_visible_turn_endings(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    let output = Rc::new(RefCell::new(None));
    let target = output.clone();
    let model = desktop("Fixture".into(), "codex/fixture".into(), move |_| {
        let (tx, rx) = unbounded_channel();
        target.replace(Some(tx));
        Box::new(Reply(rx))
    });
    let mut ui = Session::new(model, 1280., 740.);
    for (prompt, delta) in [
        ("Cancel", "Partial 🍊"),
        ("Fail", "Before failure"),
        ("Complete", "Successful answer"),
        ("Empty", ""),
    ] {
        let tx = start_turn(&chat, prompt, cx);
        assert!(ui.input("draft", Input::Edit(prompt.into())));
        assert!(ui.input("send", Input::Activate));
        let stream = output.take().unwrap();
        if !delta.is_empty() {
            send(&tx, AgentUiEvent::Text(delta.into()));
            assert!(stream.send(Event::Text(delta.into())).is_ok());
            ui.poll_local(|| {});
            cx.run_until_parked();
        }
        match prompt {
            "Cancel" => {
                chat.update(cx, |chat, cx| chat.stop_streaming(cx));
                assert!(ui.input("send", Input::Activate));
                send(&tx, AgentUiEvent::Text("late".into()));
                assert!(stream.send(Event::Text("late".into())).is_err());
            }
            "Fail" => {
                send(&tx, AgentUiEvent::Error("synthetic error".into()));
                assert!(stream.send(Event::Failed("synthetic error".into())).is_ok());
            }
            _ => {
                send(&tx, AgentUiEvent::Done);
                assert!(stream.send(Event::Done).is_ok());
            }
        }
        ui.poll_local(|| {});
        cx.run_until_parked();
        let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        let rendered = text.text();
        if prompt == "Fail" {
            assert!(cx.debug_bounds("desktop-turn-retry-3").is_some());
            assert_eq!(ui.node("retry").unwrap().control.name(), "Retry");
        }
        assert!(!rendered.contains("late"));
        assert_eq!(ui.node("send").unwrap().control.name(), "Send");
        chat.read_with(cx, |chat, _| {
            assert!(!chat.is_streaming);
            let message = chat.messages.last().unwrap();
            let mut ending = message.content.to_string();
            if message.state.is_stopped() {
                ending.push_str("\nStopped");
            } else if let Some(error) = message.state.error() {
                ending.push('\n');
                ending.push_str(error);
            }
            let shown = rendered
                .rsplit_once('\n')
                .filter(|(_, meta)| {
                    meta.starts_with("Cite in composer") || meta.starts_with("Copy")
                })
                .map_or(rendered.as_str(), |(body, _)| body);
            assert!(
                !ending.is_empty() && shown.ends_with(&ending),
                "{prompt} expected {ending:?}, got {rendered:?}"
            );
        });
    }
}

#[gpui::test]
fn peel_permission_matches_desktop_review_and_withdrawal(cx: &mut TestAppContext) {
    use super::super::{tool_output_ui::permission_input_markdown, DesktopPermissionRequest};
    use bruhs_peel::chat::Permission;
    use gpui::{px, size};

    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(640.), px(480.)));
    let tx = start_turn(&chat, "Review", cx);
    let (writer, rx) = unbounded_channel();
    let mut receiver = Some(rx);
    let model = desktop("Fixture".into(), "claude/fixture".into(), move |_| {
        Box::new(Reply(receiver.take().unwrap()))
    });
    let mut ui = Session::new(model, 640., 480.);
    assert!(ui.input("draft", Input::Edit("Review".into())));
    assert!(ui.input("send", Input::Activate));
    let input = serde_json::json!({
        "command": format!("{} FINAL_ARGUMENT", "argument 中文 ` ``` ".repeat(80)),
        "nested": {"target": "specific recipient", "mode": "write"},
    });
    send(
        &tx,
        AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
            ticket: None,
            id: "first".into(),
            tool: "Bash".into(),
            input: input.clone(),
            can_answer: false,
        }),
    );
    assert!(writer
        .send(Event::Permission(Permission::new(
            "first".into(),
            "Bash",
            &input,
            |_| async { panic!("withdrawal sent a decision") }
        )))
        .is_ok());
    ui.poll_local(|| {});
    cx.run_until_parked();

    for (name, selector) in [
        ("approve", "desktop-permission-approve"),
        ("deny", "desktop-permission-deny"),
    ] {
        let action = cx.debug_bounds(selector).unwrap();
        assert!(action.top() >= px(0.) && action.bottom() <= px(480.));
        let button = ui.node(&format!("permission-{name}")).unwrap();
        assert_eq!(button.control.name().to_lowercase(), name);
        assert!(button.bounds.y >= 0. && button.bounds.y + button.bounds.height <= 480.);
    }
    let desktop = cx.debug_bounds("desktop-permission-input").unwrap();
    assert!(desktop.size.height > px(0.) && desktop.size.height <= px(120.));
    let review = ui.node("permission-input").unwrap();
    assert!(review.bounds.height > 0. && review.bounds.height <= 120.);
    let Control::Document { text, .. } = &review.control else {
        panic!()
    };
    chat.read_with(cx, |chat, _| {
        let request = chat.pending_permission.as_ref().unwrap();
        assert_eq!(
            permission_input_markdown(&request.input),
            format!("```json\n{}\n```", text.text())
        );
        assert_eq!(
            ui.node("permission-summary").unwrap().control.name(),
            format!("Bash: {}", input["command"].as_str().unwrap())
        );
    });

    for (id, pending) in [("stale", true), ("first", false)] {
        send(&tx, AgentUiEvent::PermissionCancelled(id.into()));
        assert!(writer.send(Event::PermissionCancelled(id.into())).is_ok());
        ui.poll_local(|| {});
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("desktop-permission-prompt").is_some(),
            pending
        );
        assert_eq!(ui.node("permission-title").is_some(), pending);
        chat.read_with(cx, |chat, _| assert!(chat.is_streaming));
        assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
    }
    send(&tx, AgentUiEvent::Done);
    assert!(writer.send(Event::Done).is_ok());
    ui.poll_local(|| {});
    cx.run_until_parked();
    chat.read_with(cx, |chat, _| assert!(!chat.is_streaming));
    assert_eq!(ui.node("send").unwrap().control.name(), "Send");
}

#[test]
fn peel_matches_desktop_attachment_prompts_in_selection_order() {
    use super::super::files::{turn_prompt, visible_with_files};
    use bruhs_models::logic::attachments::UploadedFile;
    use bruhs_peel::chat::{desktop_with_files, FileStore};

    let root = bruhs_os::temp::tempdir().unwrap();
    let mut originals = Vec::new();
    let mut receipts = Vec::new();
    for name in ["z notes.md", "a 🍊.txt"] {
        let path = root.path().join(name);
        std::fs::write(&path, name).unwrap();
        originals.push(path);
        receipts.push(UploadedFile {
            name: name.into(),
            path: format!("private/{name}"),
        });
    }
    for text in ["", "  Read these  "] {
        let visible = visible_with_files(text, &[], &receipts);
        let expected = turn_prompt(&visible, &[], &receipts, None);
        let store = FileStore::new(
            |name, bytes| {
                assert_eq!(bytes, name.as_bytes());
                Ok(UploadedFile {
                    name: name.into(),
                    path: format!("private/{name}"),
                })
            },
            |path| path.starts_with("private/"),
        );
        let requests = Rc::new(RefCell::new(Vec::new()));
        let captured = requests.clone();
        let model = desktop_with_files(
            None,
            Some(root.path()),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            store,
            move |request| {
                captured.borrow_mut().push(request.prompt);
                Box::new(Reply(unbounded_channel().1))
            },
        )
        .unwrap();
        let mut ui = Session::new(model, 1280., 740.);
        if !text.is_empty() {
            assert!(ui.input("draft", Input::Edit(text.into())));
        }
        assert!(ui.input("attach", Input::Activate));
        let panel = ui.take_file_prompt().unwrap();
        assert!(ui.complete(panel.finish(Ok(originals.clone())).unwrap()));
        for _ in &receipts {
            assert!(!ui.input("send", Input::Activate));
            let job = ui.take_requests().pop().unwrap();
            assert!(ui.complete(job.run().unwrap()));
        }
        assert!(ui.input("send", Input::Activate));
        assert_eq!(*requests.borrow(), [expected]);
        let Control::Document { text: document, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        let rendered = document.text();
        assert!(!rendered.contains("private/"));
        for receipt in &receipts {
            assert_eq!(rendered.matches(&receipt.name).count(), 1);
        }
    }
}
