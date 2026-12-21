use super::*;
use bruhs_models::logic::portable::{PortableMessage, PortablePart};

impl History {
    pub(crate) fn import_messages(&mut self, messages: &[PortableMessage]) {
        self.messages = messages.iter().filter_map(import).collect();
        self.has_activity = self
            .messages
            .iter()
            .any(|m| m.has_activity(self.visibility));
    }
}

fn import(message: &PortableMessage) -> Option<Message> {
    let user = message.role == Role::User;
    let mut stored = StoredMessage {
        role: if user { "user" } else { "assistant" }.into(),
        model: message.model.clone(),
        started_at_ms: message.started_at_ms,
        ..Default::default()
    };
    for part in &message.parts {
        match part {
            PortablePart::Text(text) => append(&mut stored.content, text),
            PortablePart::Thinking(text) if !user => append(&mut stored.thinking, text),
            PortablePart::ToolCall(call) if !user => stored.tool_calls.push(ToolCall {
                text_offset: Some(stored.content.len()),
                id: call.id.clone(),
                tool: call.tool.clone(),
                input: call.input.clone(),
                output: call.output.clone(),
                is_error: call.is_error,
            }),
            _ => {}
        }
    }
    (!stored.content.is_empty() || !stored.thinking.is_empty() || !stored.tool_calls.is_empty())
        .then(|| stored.into())
}

fn append(target: &mut String, text: &str) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        if !target.is_empty() {
            target.push_str("\n\n");
        }
        target.push_str(trimmed);
    }
}
