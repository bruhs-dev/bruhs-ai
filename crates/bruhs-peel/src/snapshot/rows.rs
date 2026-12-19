use super::History;
use bruhs_models::logic::{
    tools::ToolKind,
    transcript::{ToolCall, Visibility},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RowKey {
    Fold(usize),
    Thinking(usize),
    Work(usize),
    Tool(usize, usize),
}

impl RowKey {
    fn message(self) -> usize {
        match self {
            Self::Fold(index)
            | Self::Thinking(index)
            | Self::Work(index)
            | Self::Tool(index, _) => index,
        }
    }
}

pub(super) fn tool_has_body(kind: ToolKind, call: &ToolCall) -> bool {
    let has = |key: &str| {
        call.input
            .get(key)
            .and_then(serde_json::Value::as_str)
            .is_some_and(|value| !value.is_empty())
    };
    let has_output = call.output.as_deref().is_some_and(|o| !o.trim().is_empty());
    match kind {
        ToolKind::Bash => has("command") || has_output,
        ToolKind::Edit => {
            has("old_string")
                || has("new_string")
                || has("new_source")
                || call
                    .input
                    .get("edits")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|edits| !edits.is_empty())
        }
        ToolKind::Write => has("content"),
        ToolKind::Read => has_output,
        ToolKind::Search | ToolKind::Web | ToolKind::Other => {
            has_output || call.input.as_object().is_some_and(|o| !o.is_empty())
        }
    }
}

pub(super) fn work_open_by_default(streaming: bool, calls: usize, failed: bool) -> bool {
    !(!streaming && calls >= 2 && !failed)
}

impl History {
    pub(super) fn row_open(&self, key: RowKey, default: bool) -> bool {
        self.rows
            .get(&key)
            .copied()
            .unwrap_or(self.expanded || default)
    }

    pub(super) fn row_default(&self, key: RowKey) -> bool {
        let RowKey::Work(index) = key else {
            return false;
        };
        let Some(message) = self.messages.get(index) else {
            return false;
        };
        let states: Vec<_> = message
            .tool_calls
            .iter()
            .map(|call| bruhs_models::logic::tools::tool_state(call, message.streaming))
            .filter(|state| self.visibility.shows(*state))
            .collect();
        let failed = self.visibility != Visibility::ShowAll
            && states.contains(&bruhs_models::logic::tools::ToolState::Error);
        work_open_by_default(message.streaming, states.len(), failed)
    }

    pub(crate) fn toggle_row(&mut self, key: RowKey) {
        if key.message() >= self.messages.len() {
            return;
        }
        let next = !self.row_open(key, self.row_default(key));
        self.rows.insert(key, next);
        self.invalidate();
    }

    pub(super) fn forget_rows_from(&mut self, len: usize) {
        self.rows.retain(|key, _| key.message() < len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(tool: &str, input: serde_json::Value, output: Option<&str>) -> ToolCall {
        serde_json::from_value(json!({
            "tool": tool, "id": "1", "input": input, "output": output
        }))
        .unwrap()
    }

    #[test]
    fn tool_rows_open_only_onto_a_body_like_gpui() {
        let kind = bruhs_models::logic::tools::tool_kind;
        let bash = call("Bash", json!({"command": "ls"}), None);
        assert!(tool_has_body(kind("Bash"), &bash));
        let read = call("Read", json!({"file_path": "/a"}), None);
        assert!(!tool_has_body(kind("Read"), &read));
        let read = call("Read", json!({"file_path": "/a"}), Some("text"));
        assert!(tool_has_body(kind("Read"), &read));
        let edit = call("Edit", json!({"file_path": "/a", "edits": []}), Some("ok"));
        assert!(!tool_has_body(kind("Edit"), &edit));
        let write = call("Write", json!({"content": "x"}), None);
        assert!(tool_has_body(kind("Write"), &write));
        let other = call("Task", json!({}), Some("  "));
        assert!(!tool_has_body(kind("Task"), &other));
    }

    #[test]
    fn work_groups_close_once_settled_unless_a_call_failed() {
        assert!(work_open_by_default(true, 3, false));
        assert!(!work_open_by_default(false, 2, false));
        assert!(work_open_by_default(false, 2, true));
        assert!(work_open_by_default(false, 1, false));
    }
}
