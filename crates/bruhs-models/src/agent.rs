//! Agent domain enums and the model catalog shared by every surface.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::UnknownVariant;

/// How much the agent may do without asking. Wire values are the Claude
/// CLI's: `"default"`, `"acceptEdits"`, `"plan"`, `"bypassPermissions"`.
/// Deserializing rejects anything else; use [`PermissionMode::parse_lossy`]
/// for saved preferences that should fall back to asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    /// Ask before every tool the CLI's rules don't already allow.
    #[default]
    Default,
    /// Approve file edits without asking.
    AcceptEdits,
    /// Plan only; nothing is changed.
    Plan,
    /// Never ask. Only for sandboxes.
    BypassPermissions,
}

impl PermissionMode {
    /// The wire string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::AcceptEdits => "acceptEdits",
            Self::Plan => "plan",
            Self::BypassPermissions => "bypassPermissions",
        }
    }

    /// `s` as a mode, or [`PermissionMode::Default`] (ask first) when it is
    /// not one: the safe reading of a missing or corrupted preference.
    pub fn parse_lossy(s: &str) -> Self {
        s.parse().unwrap_or_default()
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::AcceptEdits => "Accept edits",
            Self::Plan => "Plan",
            Self::BypassPermissions => "Full access",
        }
    }

    /// Lucide-style icon name. Render via `<Icon name=… />`.
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Default => "shield",
            Self::AcceptEdits => "shield-check",
            Self::Plan => "clipboard-list",
            Self::BypassPermissions => "hand-metal",
        }
    }

    /// One-line description for the access-mode menus. `provider` is the CLI
    /// that will run the turn; `None` (the Settings default, which applies to
    /// every model) notes where Codex behaves differently.
    ///
    /// Codex has no way to ask for approval through bruhs, so its Default is
    /// read-only rather than "ask first" (see `bruhs-core`'s `codex_access`).
    pub fn description(self, provider: Option<AgentProvider>) -> &'static str {
        match (self, provider) {
            (Self::Default, Some(AgentProvider::Codex)) => "Read only: Codex can't ask first",
            (Self::Default, Some(AgentProvider::Claude)) => "Ask before edits and commands",
            (Self::Default, Some(_)) => "Read only when supported by the selected runtime",
            (Self::Default, None) => "Ask before edits and commands; Codex is read only",
            (Self::AcceptEdits, Some(AgentProvider::Codex)) => {
                "Edit and run commands in the sandbox"
            }
            (Self::AcceptEdits, Some(provider)) if provider.is_external() => {
                "Allow edits only when the runtime can enforce this mode"
            }
            (Self::AcceptEdits, _) => "Approve edits, ask for commands",
            (Self::Plan, _) => "Read only, propose a plan",
            (Self::BypassPermissions, Some(AgentProvider::Codex)) => "Never ask, no sandbox",
            (Self::BypassPermissions, _) => "Never ask",
        }
    }

    /// Tooltip for the composer's access-mode chip. Explains why a Codex
    /// turn in Default mode can't edit, and how to let it.
    pub fn chip_title(self, provider: AgentProvider) -> &'static str {
        match (self, provider) {
            (Self::Default, AgentProvider::Codex) => {
                "Codex can't ask for approval, so Default is read only. Choose Accept edits to let it edit."
            }
            (Self::Default, provider) if provider.is_external() => {
                "Default uses the runtime's read-only mode. Unsupported modes fail before running."
            }
            _ => "Access mode",
        }
    }

    /// The mode after this one in [`PermissionMode::all`] order, wrapping
    /// around: the status bar's click-to-cycle.
    pub fn next(self) -> Self {
        match self {
            Self::Default => Self::AcceptEdits,
            Self::AcceptEdits => Self::Plan,
            Self::Plan => Self::BypassPermissions,
            Self::BypassPermissions => Self::Default,
        }
    }

    pub fn all() -> &'static [PermissionMode] {
        &[
            Self::Default,
            Self::AcceptEdits,
            Self::Plan,
            Self::BypassPermissions,
        ]
    }
}

impl FromStr for PermissionMode {
    type Err = UnknownVariant;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::all()
            .iter()
            .copied()
            .find(|mode| mode.as_str() == s)
            .ok_or_else(|| UnknownVariant::new("permission mode", s))
    }
}

impl fmt::Display for PermissionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The agent runtime that runs a turn. Model vendors are selected within a runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentProvider {
    Claude,
    Codex,
    Cursor,
    Antigravity,
    Grok,
    OpenCode,
    Acp,
}

impl AgentProvider {
    pub const ALL: [Self; 7] = [
        Self::Claude,
        Self::Codex,
        Self::Cursor,
        Self::Antigravity,
        Self::Grok,
        Self::OpenCode,
        Self::Acp,
    ];

    /// The wire string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Antigravity => "antigravity",
            Self::Grok => "grok",
            Self::OpenCode => "opencode",
            Self::Acp => "acp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Cursor => "Cursor",
            Self::Antigravity => "Antigravity",
            Self::Grok => "Grok",
            Self::OpenCode => "OpenCode",
            Self::Acp => "ACP agent",
        }
    }

    pub fn is_external(self) -> bool {
        matches!(
            self,
            Self::Cursor | Self::Antigravity | Self::Grok | Self::OpenCode | Self::Acp
        )
    }

    /// Explicit routing keeps the same model usable through different agent runtimes.
    pub fn model_prefix(self) -> &'static str {
        match self {
            Self::Claude => "claude/",
            Self::Codex => "codex/",
            Self::Cursor => "cursor/",
            Self::Antigravity => "antigravity/",
            Self::Grok => "grok/",
            Self::OpenCode => "opencode/",
            Self::Acp => "acp/",
        }
    }

    pub fn model_id(self, id: &str) -> &str {
        id.strip_prefix(self.model_prefix()).unwrap_or(id)
    }

    /// The provider that serves `model_id`; see [`provider_for_model_id`].
    pub fn for_model(model_id: &str) -> Self {
        provider_for_model_id(model_id)
    }

    /// Default catalog model for switching directly to this runtime.
    pub fn default_model(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some(DEFAULT_AGENT_MODEL),
            Self::Codex => Some("gpt-6.1-sol"),
            Self::Acp => None,
            provider => MODEL_CATALOG
                .iter()
                .find(|model| model.provider == provider)
                .map(|model| model.id),
        }
    }
}

impl FromStr for AgentProvider {
    type Err = UnknownVariant;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "claude" => Ok(Self::Claude),
            "codex" => Ok(Self::Codex),
            "cursor" => Ok(Self::Cursor),
            "antigravity" => Ok(Self::Antigravity),
            "grok" => Ok(Self::Grok),
            "opencode" => Ok(Self::OpenCode),
            "acp" => Ok(Self::Acp),
            _ => Err(UnknownVariant::new("agent provider", s)),
        }
    }
}

impl fmt::Display for AgentProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who wrote a chat message. Wire values: `"user"`, `"assistant"`, `"tool"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    /// Tool output recorded as its own message (desktop transcripts).
    Tool,
}

impl Role {
    /// The wire string.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    /// `s` as a role, or [`Role::Assistant`] when it is not one, the way the
    /// desktop has always read saved transcripts.
    pub fn parse_lossy(s: &str) -> Self {
        s.parse().unwrap_or(Self::Assistant)
    }
}

impl FromStr for Role {
    type Err = UnknownVariant;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "user" => Ok(Self::User),
            "assistant" => Ok(Self::Assistant),
            "tool" => Ok(Self::Tool),
            _ => Err(UnknownVariant::new("message role", s)),
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One selectable model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelInfo {
    /// Id passed to the provider CLI (`--model`).
    pub id: &'static str,
    /// Name shown in pickers.
    pub label: &'static str,
    pub provider: AgentProvider,
}

/// Labels and routing for previously saved native model IDs.
pub(crate) const SAVED_NATIVE_MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "gpt-6.1-sol",
        label: "GPT-6.1 Sol",
        provider: AgentProvider::Codex,
    },
    ModelInfo {
        id: "gpt-5.5",
        label: "GPT-5.5",
        provider: AgentProvider::Codex,
    },
    ModelInfo {
        id: "gpt-5.4",
        label: "GPT-5.4",
        provider: AgentProvider::Codex,
    },
    ModelInfo {
        id: "gpt-5.3-codex",
        label: "GPT-5.3 Codex",
        provider: AgentProvider::Codex,
    },
    ModelInfo {
        id: "gpt-6-luna",
        label: "GPT-6 Luna",
        provider: AgentProvider::Codex,
    },
    ModelInfo {
        id: "claude-fable-5",
        label: "Claude Fable 5",
        provider: AgentProvider::Claude,
    },
    ModelInfo {
        id: "claude-opus-4-8",
        label: "Claude Opus 4.8",
        provider: AgentProvider::Claude,
    },
    ModelInfo {
        id: "claude-sonnet-4-6",
        label: "Claude Sonnet 4.6",
        provider: AgentProvider::Claude,
    },
    ModelInfo {
        id: "claude-haiku-4-5",
        label: "Claude Haiku 4.5",
        provider: AgentProvider::Claude,
    },
];

/// Default choices for external runtimes. Native choices come from the CLI.
pub const MODEL_CATALOG: &[ModelInfo] = &[
    ModelInfo {
        id: "cursor/default",
        label: "Cursor default",
        provider: AgentProvider::Cursor,
    },
    ModelInfo {
        id: "antigravity/default",
        label: "Antigravity default",
        provider: AgentProvider::Antigravity,
    },
    ModelInfo {
        id: "grok/default",
        label: "Grok default",
        provider: AgentProvider::Grok,
    },
    ModelInfo {
        id: "opencode/default",
        label: "OpenCode default",
        provider: AgentProvider::OpenCode,
    },
];

/// Model used when neither the request nor a saved preference names one.
pub const DEFAULT_AGENT_MODEL: &str = "claude-sonnet-4-6";

/// The catalog entry for `id`.
pub fn model_info(id: &str) -> Option<&'static ModelInfo> {
    MODEL_CATALOG
        .iter()
        .chain(SAVED_NATIVE_MODELS)
        .find(|model| model.id == id)
}

/// Bare model aliases the Claude CLI resolves itself (`--model opus`).
const CLAUDE_MODEL_ALIASES: &[&str] = &["default", "fable", "opus", "sonnet", "haiku", "opusplan"];

/// The runtime named by an explicit `runtime/model` selection, otherwise
/// the catalog's answer, then the legacy Claude-id/Codex routing.
///
/// Claude id forms, each optionally followed by a context-window suffix such
/// as `[1m]` (`opus[1m]`, `claude-sonnet-4-5[1m]`): `claude-*` ids (including
/// Vertex `claude-…@date`), the CLI's bare aliases (`opus`, `sonnet`, …) and
/// Bedrock ids and ARNs (`us.anthropic.claude-…`).
pub fn provider_for_model_id(model_id: &str) -> AgentProvider {
    if let Some(provider) = AgentProvider::ALL
        .into_iter()
        .find(|provider| model_id.starts_with(provider.model_prefix()))
    {
        return provider;
    }
    if let Some(model) = model_info(model_id) {
        return model.provider;
    }
    let base = strip_context_suffix(model_id);
    if let Some(model) = model_info(base) {
        return model.provider;
    }
    if base.starts_with("claude-")
        || base.contains("anthropic.claude-")
        || CLAUDE_MODEL_ALIASES.contains(&base)
    {
        AgentProvider::Claude
    } else {
        AgentProvider::Codex
    }
}

/// `model_id` without a trailing `[…]` context-window suffix (`opus[1m]` is
/// `opus`).
fn strip_context_suffix(model_id: &str) -> &str {
    model_id
        .strip_suffix(']')
        .and_then(|rest| rest.rfind('[').map(|open| &model_id[..open]))
        .filter(|base| !base.is_empty())
        .unwrap_or(model_id)
}

/// A readable name for `model_id`: the catalog label, also for the dated,
/// region-prefixed and context-suffixed forms the Claude CLI records
/// (`claude-haiku-4-5-20251001`, `us.anthropic.claude-opus-4-8-v1:0`,
/// `claude-sonnet-4-6@20260101`, `opus[1m]`), else a name built from a
/// `claude-<family>-<version>` id, else the id itself.
pub fn model_label(model_id: &str) -> String {
    if let Some(model) = model_info(model_id) {
        return model.label.to_string();
    }
    if let Some(model) = custom_model_selection(model_id) {
        let provider = model.provider();
        let id = provider.model_id(model.as_str());
        return format!("{}: {}", provider.label(), model_label(id));
    }
    let base = strip_context_suffix(model_id);
    let window = (base.len() < model_id.len()).then(|| {
        model_id[base.len()..]
            .trim_matches(|c| c == '[' || c == ']')
            .to_uppercase()
    });
    let name = claude_name(base).unwrap_or_else(|| base.to_string());
    if name == base && window.is_none() {
        return model_id.to_string();
    }
    match window {
        Some(window) => format!("{name} {window}"),
        None => name,
    }
}

/// The readable name of a Claude id in any of its recorded forms.
fn claude_name(base: &str) -> Option<String> {
    let id = base.rsplit_once("anthropic.").map_or(base, |(_, id)| id);
    let id = id.split_once('@').map_or(id, |(id, _)| id);
    let id = id
        .split_once("-v")
        .filter(|(_, rest)| rest.contains(':'))
        .map_or(id, |(id, _)| id);
    let id = id
        .rsplit_once('-')
        .filter(|(_, date)| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))
        .map_or(id, |(id, _)| id);
    if let Some(model) = model_info(id) {
        return Some(model.label.to_string());
    }
    if CLAUDE_MODEL_ALIASES.contains(&id) && id != "default" && id != "opusplan" {
        return Some(format!("Claude {}", capitalized(id)));
    }
    let mut parts = id.strip_prefix("claude-")?.split('-');
    let family = parts
        .next()
        .filter(|f| f.bytes().all(|b| b.is_ascii_alphabetic()))?;
    let version: Vec<&str> = parts.collect();
    if version.is_empty()
        || version
            .iter()
            .any(|v| v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(format!(
        "Claude {} {}",
        capitalized(family),
        version.join(".")
    ))
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Longest model id accepted, in bytes.
pub const MAX_MODEL_ID_LEN: usize = 128;

/// A model id that is safe to hand to a provider CLI as `--model <id>`:
/// non-empty, at most [`MAX_MODEL_ID_LEN`] bytes, ASCII letters, digits and
/// `. _ - : / [ ]` only (catalog ids like `claude-sonnet-4-6`, aliases like
/// `opus` or `opus[1m]`, dated ids), and not starting with `-`, so it can
/// never read as a flag. It need not be in [`MODEL_CATALOG`]: a saved
/// preference may name a model the catalog dropped, and the CLI decides
/// whether it exists.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ModelId(String);

/// A typed provider/model selection from either picker. Bare ids retain their
/// historical routing; custom choices must name a runtime explicitly.
pub fn custom_model_selection(value: &str) -> Option<ModelId> {
    let model = value.trim().parse::<ModelId>().ok()?;
    AgentProvider::ALL
        .into_iter()
        .find(|provider| model.as_str().starts_with(provider.model_prefix()))?;
    Some(model)
}

/// Why a string is not a [`ModelId`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ModelIdError {
    #[error("model id is empty")]
    Empty,
    #[error("model id is longer than {MAX_MODEL_ID_LEN} bytes")]
    TooLong,
    #[error("model id must not start with '-'")]
    LeadingDash,
    #[error("model id contains {0:?}, which is not allowed in model ids")]
    InvalidCharacter(char),
    #[error("provider/model selections need a model id after the provider prefix")]
    InvalidProviderSelection,
}

impl ModelId {
    /// [`DEFAULT_AGENT_MODEL`].
    pub fn default_agent_model() -> Self {
        Self(DEFAULT_AGENT_MODEL.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }

    /// The provider that serves this model; see [`provider_for_model_id`].
    pub fn provider(&self) -> AgentProvider {
        provider_for_model_id(&self.0)
    }
}

impl TryFrom<String> for ModelId {
    type Error = ModelIdError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        if raw.is_empty() {
            return Err(ModelIdError::Empty);
        }
        if raw.len() > MAX_MODEL_ID_LEN {
            return Err(ModelIdError::TooLong);
        }
        if raw.starts_with('-') {
            return Err(ModelIdError::LeadingDash);
        }
        if let Some(c) = raw.chars().find(|c| {
            !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/' | '[' | ']'))
        }) {
            return Err(ModelIdError::InvalidCharacter(c));
        }
        if let Some(id) = AgentProvider::ALL
            .into_iter()
            .find_map(|provider| raw.strip_prefix(provider.model_prefix()))
        {
            if id.is_empty() || id.starts_with(['-', '/']) {
                return Err(ModelIdError::InvalidProviderSelection);
            }
        }
        Ok(Self(raw))
    }
}

impl FromStr for ModelId {
    type Err = ModelIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_from(s.to_string())
    }
}

impl From<ModelId> for String {
    fn from(id: ModelId) -> Self {
        id.0
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests;
