use super::super::BlockKey;
use crate::views::chat::{
    behavior_tests::{chat_window, rich_message},
    AgentUiEvent, ChatView, Message,
};
use bruhs_models::logic::rich_response::{WidgetAction, WidgetEvent, WidgetMessage, WidgetState};
use gpui::{Entity, TestAppContext, VisualTestContext};

fn binding(chat: &Entity<ChatView>, cx: &mut VisualTestContext) -> (BlockKey, String) {
    chat.read_with(cx, |chat, _| {
        let embeds = chat.rich_embeds.borrow();
        let (key, entry) = embeds.entries.iter().next().unwrap();
        (key.clone(), entry.nonce.clone())
    })
}

fn send(
    chat: &Entity<ChatView>,
    key: &BlockKey,
    nonce: &str,
    event: WidgetEvent,
    cx: &mut VisualTestContext,
) {
    let body = serde_json::to_string(&WidgetMessage {
        bruhs: 1,
        nonce: nonce.into(),
        event,
    })
    .unwrap();
    let expected = chat.read_with(cx, |chat, _| {
        chat.rich_embeds.borrow().entries[key].nonce.clone()
    });
    chat.update(cx, |chat, cx| {
        chat.receive_widget_message(key, &expected, &body, cx)
    });
    cx.run_until_parked();
}

fn seed(chat: &Entity<ChatView>, cx: &mut VisualTestContext) {
    chat.update(cx, |chat, cx| {
        chat.messages = vec![rich_message("```bruhs-html\n<button>Widget</button>\n```")];
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn widget_draft_waits_for_review_then_preserves_existing_composer(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    seed(&chat, cx);
    let (key, nonce) = binding(&chat, cx);
    chat.update_in(cx, |chat, window, cx| {
        chat.write_composer("Existing draft", window, cx)
    });
    send(
        &chat,
        &key,
        &nonce,
        WidgetEvent::Action {
            action: WidgetAction {
                label: "Use selection".into(),
                message: "Selected A".into(),
            },
        },
        cx,
    );
    chat.read_with(cx, |chat, cx| {
        assert_eq!(chat.input_state.read(cx).value(), "Existing draft");
        assert_eq!(chat.messages.len(), 1);
        assert!(!chat.is_streaming);
        assert!(chat.agent_task.is_none());
    });
    let approve = cx
        .debug_bounds("desktop-widget-accept")
        .expect("visible proposed-draft review");
    cx.simulate_click(approve.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    chat.read_with(cx, |chat, cx| {
        assert_eq!(
            chat.input_state.read(cx).value(),
            "Existing draft\n\nSelected A"
        );
        assert_eq!(chat.messages.len(), 1);
        assert!(chat.agent_task.is_none());
    });
}

#[gpui::test]
fn wrong_nonce_cannot_propose_actions_or_change_widget_state(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    seed(&chat, cx);
    let (key, _) = binding(&chat, cx);
    send(
        &chat,
        &key,
        "forged",
        WidgetEvent::Action {
            action: WidgetAction {
                label: "Do it".into(),
                message: "Injected".into(),
            },
        },
        cx,
    );
    send(
        &chat,
        &key,
        "forged",
        WidgetEvent::State {
            state: WidgetState {
                custom: serde_json::json!({"injected":true}),
                ..WidgetState::default()
            },
        },
        cx,
    );
    chat.read_with(cx, |chat, _| {
        let embeds = chat.rich_embeds.borrow();
        let entry = &embeds.entries[&key];
        assert!(entry.action.is_none());
        assert_eq!(entry.state, WidgetState::default());
        assert_eq!(entry.revision, 0);
    });
}

#[gpui::test]
fn widget_height_is_bounded_and_state_survives_view_disposal(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    seed(&chat, cx);
    let (key, nonce) = binding(&chat, cx);
    send(
        &chat,
        &key,
        &nonce,
        WidgetEvent::Resize { height: 50000.0 },
        cx,
    );
    chat.read_with(cx, |chat, _| {
        assert_eq!(chat.rich_embeds.borrow().entries[&key].height, 20000.0)
    });
    send(
        &chat,
        &key,
        &nonce,
        WidgetEvent::Resize { height: 100.0 },
        cx,
    );
    let state = WidgetState {
        custom: serde_json::json!({"count":8}),
        ..WidgetState::default()
    };
    send(
        &chat,
        &key,
        &nonce,
        WidgetEvent::State {
            state: state.clone(),
        },
        cx,
    );
    chat.update(cx, |chat, _| {
        chat.rich_embeds
            .borrow_mut()
            .entries
            .get_mut(&key)
            .unwrap()
            .host
            .clear()
    });
    chat.read_with(cx, |chat, _| {
        let embeds = chat.rich_embeds.borrow();
        assert_eq!(embeds.entries[&key].state, state);
        assert_eq!(embeds.entries[&key].height, 100.0);
    });
}

#[gpui::test]
fn immutable_source_rewrite_keeps_the_same_media_instance(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    chat.update(cx, |chat, cx| {
        chat.messages = vec![rich_message(
            "```bruhs-media\n{\"kind\":\"video\",\"src\":\"/project/output.mp4\"}\n```",
        )];
        cx.notify();
    });
    cx.run_until_parked();
    let (key, nonce) = binding(&chat, cx);
    chat.update(cx, |chat, cx| {
        chat.apply_agent_event(AgentUiEvent::ResponseMedia(
            std::collections::BTreeMap::from([(
                "/project/output.mp4".into(),
                "/immutable/first.mp4".into(),
            )]),
        ));
        cx.notify();
    });
    cx.run_until_parked();
    chat.read_with(cx, |chat, _| {
        assert!(chat.messages[0].content.contains("/immutable/first.mp4"));
        let embeds = chat.rich_embeds.borrow();
        assert_eq!(embeds.entries.len(), 1);
        assert_eq!(embeds.entries[&key].nonce, nonce);
    });
}

#[gpui::test]
fn result_only_reply_fills_empty_text_without_duplicating_streamed_text(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    chat.update(cx, |chat, _| {
        chat.messages = vec![Message::assistant_streaming(1, None)];
        chat.apply_agent_event(AgentUiEvent::Result {
            result: "Result-only reply".into(),
            duration_ms: 1,
            usage: bruhs_core::UsageInfo::default(),
        });
        assert_eq!(chat.messages[0].content, "Result-only reply");
        chat.apply_agent_event(AgentUiEvent::Result {
            result: "Result-only reply".into(),
            duration_ms: 1,
            usage: bruhs_core::UsageInfo::default(),
        });
        assert_eq!(chat.messages[0].content, "Result-only reply");
    });
}
