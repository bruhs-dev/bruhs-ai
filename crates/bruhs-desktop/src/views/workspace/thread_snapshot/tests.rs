use super::{Message, PersistedMessage, TurnState};

#[test]
fn a_saved_partial_reply_keeps_its_restart_status_and_content() {
    let mut reply = Message::assistant_streaming(123, Some("model".into()));
    reply.content = "Partial response".into();
    reply.state = TurnState::InterruptedByRestart;
    let value = serde_json::to_value(PersistedMessage::from_message(&reply)).unwrap();
    assert_eq!(value["interrupted_by_restart"], true);
    let restored = serde_json::from_value::<PersistedMessage>(value)
        .unwrap()
        .into_message();
    assert_eq!(restored.state, TurnState::InterruptedByRestart);
    assert_eq!(restored.content, reply.content);
    assert_eq!(restored.started_at_ms, Some(123));
}
