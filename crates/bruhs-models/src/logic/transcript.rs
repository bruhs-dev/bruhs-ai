//! Stored desktop tool calls and turn presentation shared by native clients.
use super::tools::{ToolCallView, ToolState};
use crate::num::{ToFloatLossy, ToIntSaturating};
use serde::{Deserialize, Serialize};

pub const EMPTY_COMPLETION: &str = "Agent completed without text output.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    #[default]
    ShowAll,
    HideSuccessful,
    HideAll,
    Zen,
}
impl Visibility {
    pub fn shows(self, state: ToolState) -> bool {
        match state {
            ToolState::Error => true,
            ToolState::Done => self == Self::ShowAll,
            _ => matches!(self, Self::ShowAll | Self::HideSuccessful),
        }
    }
    pub fn answer(self, streaming: bool, text: &str, final_offset: Option<usize>) -> &str {
        if self != Self::Zen {
            return text;
        }
        if streaming {
            return "";
        }
        final_offset.and_then(|o| text.get(o..)).unwrap_or(text)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    /// Bytes of assistant prose preceding this call. Older transcripts lack this boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_offset: Option<usize>,
    pub id: String,
    pub tool: String,
    #[serde(default)]
    pub input: serde_json::Value,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub is_error: bool,
}

impl ToolCallView for ToolCall {
    fn tool_name(&self) -> &str {
        &self.tool
    }

    fn input(&self) -> &serde_json::Value {
        &self.input
    }

    fn has_output(&self) -> bool {
        self.output.is_some()
    }

    fn is_error(&self) -> bool {
        self.is_error
    }
}

pub fn tool_title(label: &str, state: ToolState) -> String {
    match state {
        ToolState::Interrupted => format!("{label} (interrupted)"),
        ToolState::Error => format!("{label} (failed)"),
        _ => label.to_owned(),
    }
}

/// Prefer wall time when both timestamps exist, even for a historical import.
pub fn duration_ms(
    started: Option<i64>,
    completed: Option<i64>,
    fallback: Option<u64>,
) -> Option<u64> {
    match (started, completed) {
        (Some(start), Some(end)) if end > start => Some(end.abs_diff(start)),
        _ => fallback,
    }
}

/// Web `format::format_duration_ms`: `0.9s`, `12s`, `1m 12s`, `1h 2m`.
pub fn fold_duration_label(ms: u64) -> String {
    let secs = ms.to_f64_lossy() / 1000.0;
    if secs < 10.0 {
        format!("{secs:.1}s")
    } else if secs < 60.0 {
        format!("{}s", secs.round().to_u64_saturating())
    } else if secs < 3600.0 {
        let m = (secs / 60.0).floor().to_u64_saturating();
        let s = (secs % 60.0).round().to_u64_saturating();
        format!("{m}m {s}s")
    } else {
        let h = (secs / 3600.0).floor().to_u64_saturating();
        let m = ((secs % 3600.0) / 60.0).floor().to_u64_saturating();
        format!("{h}h {m}m")
    }
}

/// Label of a settled turn's fold.
pub fn turn_fold_label(duration_ms: Option<u64>, stopped: bool) -> String {
    match (stopped, duration_ms) {
        (true, Some(d)) => format!("You stopped after {}", fold_duration_label(d)),
        (true, None) => "You stopped".to_string(),
        (false, Some(d)) => format!("Worked for {}", fold_duration_label(d)),
        (false, None) => "Worked".to_string(),
    }
}

pub const TOOL_OUTPUT_MAX_CHARS: usize = 2_000;
pub const TERMINAL_COMMAND_PREFIX: &str = "$ ";
pub fn truncate_tool_output(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }

    let mut truncated = value.chars().take(max_chars).collect::<String>();
    truncated.push_str("\n...");
    truncated
}

pub fn desktop_permission_summary(tool: &str, input: &serde_json::Value) -> String {
    let raw = match tool {
        "Bash" => desktop_tool_pick_str(input, "command"),
        "Edit" | "Write" | "Read" => desktop_tool_pick_str(input, "file_path"),
        _ => None,
    };
    raw.map_or_else(
        || serde_json::to_string_pretty(input).unwrap_or_else(|_| input.to_string()),
        str::to_string,
    )
}

pub fn desktop_tool_pick_str<'a>(input: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(serde_json::Value::as_str)
}

pub fn desktop_tool_body_text(tool_call: &ToolCall) -> String {
    let output = tool_call.output.clone().unwrap_or_default();
    let body = match tool_call.tool.as_str() {
        "Bash" => {
            let command = desktop_tool_pick_str(&tool_call.input, "command").unwrap_or_default();
            if output.is_empty() {
                format!("{TERMINAL_COMMAND_PREFIX}{command}")
            } else {
                format!("{TERMINAL_COMMAND_PREFIX}{command}\n\n{output}")
            }
        }
        "Edit" => desktop_edit_tool_body(&tool_call.input, &output),
        "Write" => desktop_write_tool_body(&tool_call.input, &output),
        "AskUserQuestion" => desktop_question_tool_body(&tool_call.input, &output),
        "Read" => {
            let path = desktop_tool_pick_str(&tool_call.input, "file_path").unwrap_or_default();
            if output.is_empty() {
                path.to_string()
            } else {
                format!("{path}\n\n{output}")
            }
        }
        _ => {
            if output.is_empty() {
                serde_json::to_string_pretty(&tool_call.input)
                    .unwrap_or_else(|_| tool_call.input.to_string())
            } else {
                output
            }
        }
    };

    truncate_tool_output(&body, TOOL_OUTPUT_MAX_CHARS)
}

fn desktop_edit_tool_body(input: &serde_json::Value, output: &str) -> String {
    let path = desktop_tool_pick_str(input, "file_path").unwrap_or_default();
    let old = desktop_tool_pick_str(input, "old_string");
    let new = desktop_tool_pick_str(input, "new_string");
    match (old, new) {
        (Some(old), Some(new)) => format!("{path}\n\n--- old\n{old}\n\n+++ new\n{new}"),
        _ if !output.is_empty() => format!("{path}\n\n{output}"),
        _ => path.to_string(),
    }
}

fn desktop_write_tool_body(input: &serde_json::Value, output: &str) -> String {
    let path = desktop_tool_pick_str(input, "file_path").unwrap_or_default();
    let content = desktop_tool_pick_str(input, "content");
    if let Some(content) = content {
        format!("{path}\n\n+++ new\n{content}")
    } else if output.is_empty() {
        path.to_string()
    } else {
        format!("{path}\n\n{output}")
    }
}

fn desktop_question_tool_body(input: &serde_json::Value, output: &str) -> String {
    let question = desktop_tool_pick_str(input, "question").unwrap_or_default();
    let mut lines = vec![question.to_string()];
    let options = desktop_tool_options(input);
    if !options.is_empty() {
        lines.push(String::new());
        lines.push("Options:".to_string());
        lines.extend(options);
    }
    if !output.is_empty() {
        lines.push(String::new());
        lines.push("Answer:".to_string());
        lines.push(output.to_string());
    }
    lines.join("\n")
}

pub fn desktop_tool_options(input: &serde_json::Value) -> Vec<String> {
    input
        .get("options")
        .and_then(serde_json::Value::as_array)
        .map(|options| {
            options
                .iter()
                .filter_map(|option| {
                    option.as_str().map(str::to_string).or_else(|| {
                        option
                            .get("label")
                            .and_then(serde_json::Value::as_str)
                            .or_else(|| option.get("value").and_then(serde_json::Value::as_str))
                            .map(str::to_string)
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zen_retains_errors_and_the_final_answer_with_older_transcript_fallback() {
        assert!(Visibility::Zen.shows(ToolState::Error));
        assert!(!Visibility::HideSuccessful.shows(ToolState::Done));
        assert!(Visibility::HideSuccessful.shows(ToolState::Running));
        assert_eq!(Visibility::Zen.answer(true, "before", None), "");
        assert_eq!(Visibility::Zen.answer(false, "before後", Some(6)), "後");
        assert_eq!(
            Visibility::Zen.answer(false, "older transcript", None),
            "older transcript"
        );
    }
}
