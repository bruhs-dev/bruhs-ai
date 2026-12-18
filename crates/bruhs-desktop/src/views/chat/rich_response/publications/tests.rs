use super::{artifact_blocks, export_markdown};
use crate::views::chat::{DesktopToolCall, Message, TurnState};

#[test]
fn publisher_results_are_previewed_before_final_text_and_exported_once() {
    let output = "```bruhs-artifact\n{\"id\":\"00000000-0000-4000-8000-000000000000\",\"title\":\"Counter\"}\n```";
    let wrapped = serde_json::json!({"content":[{"type":"text","text":output}]}).to_string();
    assert_eq!(artifact_blocks(&wrapped).len(), 1);
    let mut message = Message::assistant_streaming(1, None);
    message.state = TurnState::Finished;
    message.tool_calls.push(DesktopToolCall {
        text_offset: None,
        id: "tool".into(),
        tool: "mcp__bruhs_artifacts__publish_artifact".into(),
        input: serde_json::Value::Null,
        output: Some(wrapped),
        is_error: false,
    });
    assert_eq!(artifact_blocks(&export_markdown(&message)).len(), 1);
    message.content = output.into();
    assert_eq!(artifact_blocks(&export_markdown(&message)).len(), 1);
}
