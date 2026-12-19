use super::{Message, TurnState};

/// Text `Cmd+F` searches: the message, its thinking, a failed turn's error,
/// and the string values of each tool call.
pub(super) fn searchable_text(message: &Message) -> String {
    let mut out = String::new();
    push_block(&mut out, message.transcript_text());
    push_block(&mut out, &message.thinking);
    if let TurnState::Failed { error } = &message.state {
        push_block(&mut out, error);
    }
    for call in &message.tool_calls {
        push_block(&mut out, &call.tool);
        push_json_strings(&mut out, &call.input);
        if let Some(output) = &call.output {
            push_block(&mut out, output);
        }
    }
    out
}

fn push_block(out: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(text);
}

fn push_json_strings(out: &mut String, value: &serde_json::Value) {
    match value {
        serde_json::Value::String(text) => push_block(out, text),
        serde_json::Value::Array(items) => {
            for item in items {
                push_json_strings(out, item);
            }
        }
        serde_json::Value::Object(map) => {
            for item in map.values() {
                push_json_strings(out, item);
            }
        }
        _ => {}
    }
}
