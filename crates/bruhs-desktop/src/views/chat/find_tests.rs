use super::{searchable_text, DesktopToolCall, Message, MessageRole, TurnState};

#[test]
fn find_text_includes_the_message_and_tool_strings() {
    let mut message = Message {
        role: MessageRole::Assistant,
        content: "hello rust".into(),
        model: None,
        thinking: "ponder".into(),
        usage: None,
        duration_ms: None,
        started_at_ms: None,
        completed_at_ms: None,
        tool_calls: vec![DesktopToolCall {
            text_offset: None,
            id: "1".into(),
            tool: "Bash".into(),
            input: serde_json::json!({"command": "cargo test"}),
            output: Some("ok".into()),
            is_error: false,
        }],
        files: Vec::new(),
        state: TurnState::Failed {
            error: "boom".into(),
        },
        checkpoint: None,
        peel: None,
    };
    let text = searchable_text(&message);
    assert!(text.contains("hello rust"));
    assert!(text.contains("ponder"));
    assert!(text.contains("boom"));
    assert!(text.contains("cargo test"));
    assert!(text.contains("ok"));

    message.content = "Agent error: boom".into();
    assert_eq!(searchable_text(&message).matches("boom").count(), 1);
}
