//! Conversation data shared by Bruhs import and export. Native provider sessions
//! can resume by ID. Other imports carry their transcripts into a new thread.
//! Portable messages also support Markdown export.

use crate::agent::{AgentProvider, Role};
use crate::time::EpochMs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write as _;

/// A tool whose threads bruhs can import: an agent tool on this machine
/// ([`Self::LOCAL`]), a chat service's data export ([`Self::EXPORTS`]), or a
/// local agent whose persona and memory become a bruh ([`Self::AGENTS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportSource {
    ClaudeCode,
    Codex,
    Cursor,
    #[serde(rename = "chatgpt")]
    ChatGpt,
    ClaudeAi,
    Grok,
    #[serde(rename = "openclaw")]
    OpenClaw,
    Hermes,
}

impl ImportSource {
    /// Every source: the local tools, then the exports, then the agents.
    pub const ALL: [Self; 8] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::Cursor,
        Self::ChatGpt,
        Self::ClaudeAi,
        Self::Grok,
        Self::OpenClaw,
        Self::Hermes,
    ];

    /// The agent tools on this machine, in picker order.
    pub const LOCAL: [Self; 3] = [Self::ClaudeCode, Self::Codex, Self::Cursor];

    /// The chat services whose data exports bruhs reads.
    pub const EXPORTS: [Self; 3] = [Self::ChatGpt, Self::ClaudeAi, Self::Grok];

    /// The local agents whose persona and memory become a bruh.
    pub const AGENTS: [Self; 2] = [Self::OpenClaw, Self::Hermes];

    /// The wire string (`?source=`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::ChatGpt => "chatgpt",
            Self::ClaudeAi => "claude_ai",
            Self::Grok => "grok",
            Self::OpenClaw => "openclaw",
            Self::Hermes => "hermes",
        }
    }

    /// `s` as a source.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == s)
    }

    /// Name shown in pickers.
    pub fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::ChatGpt => "ChatGPT",
            Self::ClaudeAi => "Claude.ai",
            Self::Grok => "Grok",
            Self::OpenClaw => "OpenClaw",
            Self::Hermes => "Hermes Agent",
        }
    }

    /// Whether the source's chats come from an uploaded data export.
    pub fn is_export(self) -> bool {
        Self::EXPORTS.contains(&self)
    }

    /// Whether the source is a local agent whose persona becomes a bruh.
    pub fn is_agent(self) -> bool {
        Self::AGENTS.contains(&self)
    }
}

/// A tool call inside an assistant message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableToolCall {
    pub id: String,
    pub tool: String,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub is_error: bool,
}

/// One ordered piece of a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PortablePart {
    Text(String),
    Thinking(String),
    ToolCall(PortableToolCall),
}

/// One message of an imported or exported thread. A user message holds
/// text; an assistant message holds everything the agent produced between
/// two user messages, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortableMessage {
    pub role: Role,
    pub parts: Vec<PortablePart>,
    #[serde(default)]
    pub started_at_ms: Option<i64>,
    #[serde(default)]
    pub model: Option<String>,
}

impl PortableMessage {
    /// The message's text parts, joined by blank lines.
    pub fn text(&self) -> String {
        let texts: Vec<&str> = self
            .parts
            .iter()
            .filter_map(|part| match part {
                PortablePart::Text(text) => Some(text.trim()),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect();
        texts.join("\n\n")
    }
}

/// A thread another tool has, as the import picker lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportCandidate {
    pub source: ImportSource,
    /// The source’s own identifier.
    pub id: String,
    pub title: String,
    /// Working directory the thread ran in, when known.
    #[serde(default)]
    pub cwd: Option<String>,
    pub updated_at: EpochMs,
    /// The CLI session bruhs resumes, and its provider. `None` for a thread
    /// that comes in as a transcript (Cursor).
    #[serde(default)]
    pub provider: Option<AgentProvider>,
    #[serde(default)]
    pub session_id: Option<String>,
    /// Model of the thread's last turn, when recorded.
    #[serde(default)]
    pub model: Option<String>,
}

/// `GET /api/import/thread`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportThreadQuery {
    pub source: String,
    pub id: String,
    /// The export batch the thread was read into, for an export source.
    #[serde(default)]
    pub upload: Option<String>,
}

/// A thread read from another tool, ready to become a bruhs thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedThread {
    pub candidate: ImportCandidate,
    pub messages: Vec<PortableMessage>,
    /// The transcript the first bruhs turn sends along (see
    /// [`with_import_context`]), for a thread bruhs cannot resume.
    #[serde(default)]
    pub context: Option<String>,
}

/// Longest transcript, in characters, sent with the first turn of a thread
/// imported without a session: the most recent messages are kept.
pub const IMPORT_CONTEXT_MAX_CHARS: usize = 48_000;

/// Longest tool output kept per call in a transcript, in characters.
const TOOL_OUTPUT_MAX_CHARS: usize = 1_200;

impl ImportedThread {
    /// A thread with its context filled in when it has no session to resume.
    pub fn new(candidate: ImportCandidate, messages: Vec<PortableMessage>) -> Self {
        let context = candidate.session_id.is_none().then(|| {
            transcript_markdown(
                &candidate.title,
                candidate.source.label(),
                &messages,
                IMPORT_CONTEXT_MAX_CHARS,
            )
        });
        Self {
            candidate,
            messages,
            context,
        }
    }
}

/// The model an imported thread continues on: its own last model when that
/// belongs to its session's provider, else the default model of that
/// provider (a resumed session must stay on its provider), else the
/// default model (a transcript import can go anywhere).
pub fn import_model(candidate: &ImportCandidate) -> String {
    let Some(provider) = candidate.provider else {
        return crate::agent::DEFAULT_AGENT_MODEL.to_string();
    };
    candidate
        .model
        .as_deref()
        .filter(|model| AgentProvider::for_model(model) == provider)
        .map(str::to_string)
        .or_else(|| provider.default_model().map(str::to_owned))
        .unwrap_or_else(|| crate::agent::DEFAULT_AGENT_MODEL.to_string())
}

/// A prompt sent without a session that holds the earlier conversation (an
/// import with no session, or a thread whose session could not be resumed):
/// that conversation, then what the user asks now. A slash command goes out
/// as typed, since the CLI reads it only at the start of the prompt.
pub fn with_import_context(context: &str, prompt: &str) -> String {
    if prompt.trim_start().starts_with('/') {
        return prompt.to_string();
    }
    format!(
        "This thread continues an earlier conversation, which follows; use it \
         as context.\n\n{context}\n\n---\n\n{prompt}"
    )
}

/// The earlier conversation of a thread whose session is gone, as context
/// for its next prompt; `None` when there is nothing before it.
pub fn thread_context(title: &str, messages: &[PortableMessage]) -> Option<String> {
    (!messages.is_empty())
        .then(|| transcript_markdown(title, "bruhs", messages, IMPORT_CONTEXT_MAX_CHARS))
}

/// `messages` as Markdown, for another tool to read: a heading, then each
/// message under its role, tool calls as one line each with their output
/// cut short. When it is longer than `max_chars`, the oldest messages are
/// dropped (and a note says so).
pub fn transcript_markdown<'a>(
    title: &str,
    source: &str,
    messages: impl IntoIterator<Item = &'a PortableMessage>,
    max_chars: usize,
) -> String {
    let header = format!("# {}\n\n_Conversation from {source}._\n\n", one_line(title));
    let blocks: Vec<String> = messages.into_iter().filter_map(message_markdown).collect();
    let mut kept = Vec::new();
    let mut used = header.chars().count();
    for block in blocks.iter().rev() {
        let size = block.chars().count() + 2;
        if used + size > max_chars && !kept.is_empty() {
            break;
        }
        used += size;
        kept.push(block.as_str());
    }
    let dropped = blocks.len() - kept.len();
    let mut out = header;
    if dropped > 0 {
        let _ = writeln!(out, "_{dropped} earlier messages omitted._\n");
    }
    for block in kept.into_iter().rev() {
        out.push_str(block);
        out.push_str("\n\n");
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

fn message_markdown(message: &PortableMessage) -> Option<String> {
    let mut body = String::new();
    for part in &message.parts {
        match part {
            PortablePart::Text(text) if !text.trim().is_empty() => {
                let _ = write!(body, "{}\n\n", text.trim());
            }
            PortablePart::ToolCall(call) => {
                let _ = write!(body, "- tool `{}`", call.tool);
                if let Some(summary) = input_summary(&call.input) {
                    let _ = write!(body, ": {summary}");
                }
                body.push('\n');
                if let Some(output) = call.output.as_deref().map(str::trim) {
                    if !output.is_empty() {
                        let mark = if call.is_error { "error" } else { "output" };
                        let _ = writeln!(
                            body,
                            "  {mark}: {}",
                            one_line(&clip(output, TOOL_OUTPUT_MAX_CHARS))
                        );
                    }
                }
            }
            // Thinking stays out: it is long and the next agent re-derives it.
            _ => {}
        }
    }
    let body = body.trim_end();
    if body.is_empty() {
        return None;
    }
    let who = match message.role {
        Role::User => "User",
        Role::Assistant | Role::Tool => "Assistant",
    };
    Some(format!("## {who}\n\n{body}"))
}

/// A tool input in one short line: its command, path or query when it has
/// one, else the JSON.
fn input_summary(input: &Value) -> Option<String> {
    let text = match input {
        Value::Null => return None,
        Value::String(text) => text.clone(),
        Value::Object(map) => [
            "command",
            "cmd",
            "file_path",
            "path",
            "pattern",
            "query",
            "url",
        ]
        .iter()
        .find_map(|key| map.get(*key))
        .map_or_else(
            || input.to_string(),
            |value| {
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_string)
            },
        ),
        other => other.to_string(),
    };
    let text = one_line(&clip(&text, 200));
    (!text.is_empty()).then_some(text)
}

fn clip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A title for a thread that has none: its first prompt, on one line and
/// at most 60 characters.
pub fn title_from_prompt(prompt: &str) -> String {
    let line = one_line(prompt);
    if line.is_empty() {
        "Imported thread".to_string()
    } else {
        clip(&line, 60)
    }
}

/// The shell command that continues `session_id` in its own CLI, from
/// `cwd` (Claude Code finds a session by the directory it ran in; with no
/// `cwd`, a chat that ran in the home directory). Codex finds its sessions
/// from anywhere.
pub fn resume_command(provider: AgentProvider, session_id: &str, cwd: Option<&str>) -> String {
    let resume = match provider {
        AgentProvider::Claude => format!("claude --resume {}", shell_quote(session_id)),
        AgentProvider::Codex => format!("codex resume {}", shell_quote(session_id)),
        AgentProvider::Cursor => format!("cursor-agent --resume {}", shell_quote(session_id)),
        AgentProvider::Antigravity => format!("agy --conversation {}", shell_quote(session_id)),
        AgentProvider::Grok => format!("~/.grok/bin/agent --resume {}", shell_quote(session_id)),
        AgentProvider::OpenCode => format!("opencode --session {}", shell_quote(session_id)),
        AgentProvider::Acp => format!("printf '%s\\n' {}", shell_quote("Resume this ACP session from Bruhs; ACP agents have no portable CLI resume command.")),
    };
    match (cwd.filter(|dir| !dir.is_empty()), provider) {
        (Some(dir), _) => format!("cd {} && {resume}", shell_quote(dir)),
        (None, AgentProvider::Claude) => format!("cd ~ && {resume}"),
        (None, _) => resume,
    }
}

/// `text` as one POSIX shell word: bare when it is only safe characters,
/// else single-quoted.
fn shell_quote(text: &str) -> String {
    let safe = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@%+=,".contains(c));
    if safe {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests;
