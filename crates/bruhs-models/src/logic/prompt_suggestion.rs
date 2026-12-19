//! A next-message prediction is never draft text until the user accepts it.

use serde::{Deserialize, Serialize};

use crate::agent::{AgentProvider, Role};

// Product budgets: one short sentence, six recent conversational messages,
// at most 12k characters of context. Tool output and thinking never enter it.
pub const MAX_SUGGESTION_CHARS: usize = 240;
pub const MAX_CONTEXT_MESSAGES: usize = 6;
pub const MAX_MESSAGE_CHARS: usize = 2_000;
pub const SUGGESTION_HELP: &str = "Suggest a follow-up after each reply. Tab accepts.";

/// Stay on the thread's provider without inheriting its expensive chat model.
/// An empty id disables suggestions for runtimes without an isolated no-tools request.
pub fn default_suggestion_model(provider: AgentProvider) -> &'static str {
    match provider {
        AgentProvider::Claude => "claude-haiku-4-5",
        AgentProvider::Codex => "gpt-6-luna",
        AgentProvider::Cursor
        | AgentProvider::Antigravity
        | AgentProvider::Grok
        | AgentProvider::OpenCode
        | AgentProvider::Acp => "",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptLine {
    pub role: Role,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestionRequest {
    pub model: String,
    pub messages: Vec<PromptLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuggestionReply {
    pub suggestion: String,
}

/// Keep the end of recent messages: the answer's conclusion often names the
/// next step. Callers pass only user text and assistant prose, in order.
pub fn recent_context(lines: impl DoubleEndedIterator<Item = PromptLine>) -> Vec<PromptLine> {
    let mut lines: Vec<_> = lines
        .rev()
        .filter(|line| !line.text.trim().is_empty())
        .take(MAX_CONTEXT_MESSAGES)
        .map(|mut line| {
            let start = line
                .text
                .char_indices()
                .rev()
                .nth(MAX_MESSAGE_CHARS - 1)
                .map_or(0, |(offset, _)| offset);
            line.text = line.text[start..].to_string();
            line
        })
        .collect();
    lines.reverse();
    lines
}

impl SuggestionRequest {
    pub fn is_valid(&self) -> bool {
        !self.model.is_empty()
            && !self.messages.is_empty()
            && self.messages.len() <= MAX_CONTEXT_MESSAGES
            && self
                .messages
                .last()
                .is_some_and(|line| line.role == Role::Assistant && !line.text.trim().is_empty())
            && self.messages.iter().any(|line| line.role == Role::User)
            && self.messages.iter().all(|line| {
                line.role != Role::Tool && line.text.chars().count() <= MAX_MESSAGE_CHARS
            })
    }
}

impl SuggestionReply {
    pub fn is_valid(&self) -> bool {
        self.suggestion.chars().count() <= MAX_SUGGESTION_CHARS
            && !self.suggestion.chars().any(char::is_control)
            && self.suggestion == self.suggestion.trim()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionKey {
    pub thread: String,
    pub turn: String,
    pub model: String,
}

#[derive(Debug, Clone, Default)]
pub struct PromptSuggestion {
    key: Option<SuggestionKey>,
    state: Prediction,
}

#[derive(Debug, Clone, Default)]
enum Prediction {
    #[default]
    Dismissed,
    Loading,
    Ready(String),
}

impl PromptSuggestion {
    /// At most one attempt for this completed reply, including failures and
    /// dismissals. A late result may only finish its own pending request.
    pub fn begin(&mut self, key: SuggestionKey) -> bool {
        if self.key.as_ref() == Some(&key) {
            return false;
        }
        self.key = Some(key);
        self.state = Prediction::Loading;
        true
    }

    pub fn finish(&mut self, key: &SuggestionKey, reply: SuggestionReply) {
        if self.key.as_ref() == Some(key) && matches!(self.state, Prediction::Loading) {
            self.state = if reply.is_valid() && !reply.suggestion.is_empty() {
                Prediction::Ready(reply.suggestion)
            } else {
                Prediction::Dismissed
            };
        }
    }

    pub fn dismiss(&mut self) {
        self.state = Prediction::Dismissed;
    }

    /// The real draft must be an exact prefix and the selection collapsed at
    /// its end. No replacement, cursor movement, or partial Unicode slicing.
    pub fn suffix(&self, draft: &str, selection: std::ops::Range<usize>) -> Option<&str> {
        if selection != (draft.len()..draft.len()) {
            return None;
        }
        let Prediction::Ready(text) = &self.state else {
            return None;
        };
        text.strip_prefix(draft).filter(|suffix| !suffix.is_empty())
    }
}

#[cfg(test)]
mod tests;
