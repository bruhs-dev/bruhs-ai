use super::{
    fenced_source, standalone_document, BlockKey, ChatView, WidgetEvent, WidgetMessage,
    WidgetState, WIDGET_PROTOCOL,
};
use crate::views::chat::behavior_tests::{chat_window, rich_message};
use gpui::{Entity, TestAppContext, VisualTestContext};

fn widget(cx: &mut TestAppContext) -> (Entity<ChatView>, &mut VisualTestContext, BlockKey) {
    let (chat, cx) = chat_window(cx);
    chat.update(cx, |chat, cx| {
        chat.messages = vec![rich_message(
            "```bruhs-html Example\n<input id='name' value='Original'><button>Click</button>\n```",
        )];
        cx.notify();
    });
    cx.run_until_parked();
    let key = chat.read_with(cx, |chat, _| {
        chat.rich_embeds
            .borrow()
            .entries
            .keys()
            .next()
            .unwrap()
            .clone()
    });
    (chat, cx, key)
}

#[gpui::test]
fn reload_retains_values_and_reset_rejects_old_frame_state(cx: &mut TestAppContext) {
    let (chat, cx, key) = widget(cx);
    let old = chat.update(cx, |chat, _| {
        let mut embeds = chat.rich_embeds.borrow_mut();
        let entry = embeds.entries.get_mut(&key).unwrap();
        entry.state.custom = serde_json::json!({"counter":8});
        entry.revision = 8;
        entry.nonce.clone()
    });
    let reload = cx.debug_bounds("desktop-widget-reload-0-0").unwrap();
    cx.simulate_click(reload.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    let before_reset = chat.read_with(cx, |chat, _| {
        let embeds = chat.rich_embeds.borrow();
        let entry = &embeds.entries[&key];
        assert_ne!(entry.nonce, old);
        assert_eq!(entry.state.custom, serde_json::json!({"counter":8}));
        entry.nonce.clone()
    });
    let reset = cx.debug_bounds("desktop-widget-reset-0-0").unwrap();
    cx.simulate_click(reset.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    chat.update(cx, |chat, cx| {
        let packet = serde_json::to_string(&WidgetMessage {
            bruhs: WIDGET_PROTOCOL,
            nonce: before_reset.clone(),
            event: WidgetEvent::State {
                state: WidgetState {
                    custom: serde_json::json!({"counter":999}),
                    ..WidgetState::default()
                },
            },
        })
        .unwrap();
        chat.receive_widget_message(&key, &before_reset, &packet, cx);
        let embeds = chat.rich_embeds.borrow();
        assert_eq!(embeds.entries[&key].state, WidgetState::default());
        assert_eq!(embeds.entries[&key].revision, 9);
    });
}

/// After bruhs-server failed to answer, Reload asks it again and leaves
/// the widget's own state alone.
#[gpui::test]
fn reload_checks_the_server_again_after_it_failed(cx: &mut TestAppContext) {
    let (chat, cx, key) = widget(cx);
    chat.update(cx, |chat, cx| {
        let nonce = {
            let mut embeds = chat.rich_embeds.borrow_mut();
            embeds.shell = super::ShellStatus::Failed(super::super::SERVER_DOWN_MESSAGE.into());
            embeds.entries[&key].nonce.clone()
        };
        chat.restart_widget(&key, false, cx);
        let embeds = chat.rich_embeds.borrow();
        assert!(matches!(embeds.shell, super::ShellStatus::Unchecked));
        assert_eq!(
            embeds.entries[&key].nonce, nonce,
            "the widget is not restarted"
        );
    });
}

#[gpui::test]
fn expanded_and_fullscreen_views_keep_the_widget_instance(cx: &mut TestAppContext) {
    let (chat, cx, key) = widget(cx);
    let nonce = chat.read_with(cx, |chat, _| {
        chat.rich_embeds.borrow().entries[&key].nonce.clone()
    });
    let expand = cx.debug_bounds("desktop-widget-expand-0-0").unwrap();
    cx.simulate_click(expand.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-widget-expanded").is_some());
    chat.read_with(cx, |chat, _| {
        let embeds = chat.rich_embeds.borrow();
        assert_eq!(embeds.expanded.as_ref(), Some(&key));
        assert_eq!(embeds.entries[&key].nonce, nonce);
    });
    cx.update(|window, cx| {
        chat.update(cx, |chat, cx| chat.expand_widget(&key, true, window, cx));
        assert!(window.is_fullscreen());
        chat.update(cx, |chat, cx| chat.collapse_widget(window, cx));
        assert!(!window.is_fullscreen());
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-widget-expanded").is_none());
    chat.read_with(cx, |chat, _| {
        assert_eq!(chat.rich_embeds.borrow().entries[&key].nonce, nonce)
    });
}

#[gpui::test]
fn standalone_html_excludes_entered_state(cx: &mut TestAppContext) {
    let (chat, cx, key) = widget(cx);
    chat.update(cx, |chat, cx| {
        let mut embeds = chat.rich_embeds.borrow_mut();
        let entry = embeds.entries.get_mut(&key).unwrap();
        entry.state.custom = serde_json::json!({"secret":"private-entered-value"});
        let document = standalone_document(entry, cx).unwrap();
        assert!(document.contains("Original"));
        assert!(!document.contains("private-entered-value"));
    });
}

#[gpui::test]
fn reload_ack_captures_latest_state_before_rebinding_the_frame(cx: &mut TestAppContext) {
    let (chat, cx, key) = widget(cx);
    chat.update(cx, |chat, cx| {
        let nonce = {
            let mut embeds = chat.rich_embeds.borrow_mut();
            let entry = embeds.entries.get_mut(&key).unwrap();
            entry.reload_pending = true;
            entry.nonce.clone()
        };
        let state = WidgetState {
            custom: serde_json::json!({"latest":12}),
            ..WidgetState::default()
        };
        let packet = serde_json::to_string(&WidgetMessage {
            bruhs: WIDGET_PROTOCOL,
            nonce: nonce.clone(),
            event: WidgetEvent::State {
                state: state.clone(),
            },
        })
        .unwrap();
        chat.receive_widget_message(&key, &nonce, &packet, cx);
        assert_eq!(chat.rich_embeds.borrow().entries[&key].nonce, nonce);
        chat.apply_acked_widget_reload(&key);
        let embeds = chat.rich_embeds.borrow();
        assert_ne!(embeds.entries[&key].nonce, nonce);
        assert_eq!(embeds.entries[&key].state, state);
        assert!(!embeds.entries[&key].reload_pending);
    });
}

#[gpui::test]
fn reset_persists_default_after_a_failed_older_write_without_foreground_dispatch(
    cx: &mut TestAppContext,
) {
    use crate::app_state::DesktopState;
    use crate::server_client::ServerClient;
    use futures_util::FutureExt as _;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let (chat, cx, key) = widget(cx);
    let runtime = chat.read_with(cx, |_, app| {
        Arc::clone(&app.global::<DesktopState>().runtime)
    });
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let request = runtime.spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let (header, length) = loop {
            let mut chunk = [0_u8; 4096];
            let read = socket.read(&mut chunk).await.unwrap();
            assert_ne!(read, 0);
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
                let header = end + 4;
                let text = String::from_utf8_lossy(&bytes[..header]);
                let length = text
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap();
                break (header, length);
            }
        };
        while bytes.len() < header + length {
            let mut chunk = [0_u8; 4096];
            let read = socket.read(&mut chunk).await.unwrap();
            assert_ne!(read, 0);
            bytes.extend_from_slice(&chunk[..read]);
        }
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        serde_json::from_slice::<WidgetState>(&bytes[header..header + length]).unwrap()
    });
    let write = chat.update(cx, |chat, cx| {
        {
            let mut embeds = chat.rich_embeds.borrow_mut();
            embeds.client = Some(ServerClient::new(base, "http://127.0.0.1:9").unwrap());
            let entry = embeds.entries.get_mut(&key).unwrap();
            entry.saving = true;
            entry.revision = 2;
            entry.state.custom = serde_json::json!({"old":2});
            entry.write = Some(
                async { Err("older request failed".to_string()) }
                    .boxed()
                    .shared(),
            );
        }
        chat.restart_widget(&key, true, cx);
        chat.rich_embeds.borrow().entries[&key]
            .write
            .clone()
            .unwrap()
    });
    runtime.block_on(async {
        // No GPUI run_until_parked: shutdown must complete from Tokio IO
        // receipts even after ordinary foreground scheduling has stopped.
        tokio::time::timeout(std::time::Duration::from_secs(5), write)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(request.await.unwrap(), WidgetState::default());
    });
    chat.update(cx, |chat, _| {
        let mut embeds = chat.rich_embeds.borrow_mut();
        let entry = embeds.entries.get_mut(&key).unwrap();
        entry.saved_revision = entry.revision;
        entry.write = None;
        entry.save_task.take();
        entry.saving = false;
    });
}

#[test]
fn expanded_source_fence_cannot_be_closed_by_widget_source() {
    let source = "````\n<img src='https://example.com/private'>\n````";
    assert!(fenced_source(source).starts_with("`````html\n"));
}
