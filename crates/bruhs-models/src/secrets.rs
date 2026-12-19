//! Public metadata and private submissions for a harness credential request.

use crate::{ids::ThreadId, vault::SavedSource};
use serde::{Deserialize, Serialize};

/// The operation the user must review before supplying a credential.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretOperation {
    pub name: String,
    pub reason: String,
    pub env_var: String,
    /// Executable followed by literal arguments. Shells must be explicit.
    pub command: Vec<String>,
}

impl SecretOperation {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self
            .name
            .chars()
            .chain(self.reason.chars())
            .chain(self.command.iter().flat_map(|arg| arg.chars()))
            .any(is_format_control)
        {
            return Err("Credential request text cannot contain invisible formatting controls.");
        }
        if self.name.trim().is_empty() || self.reason.trim().is_empty() {
            return Err("A credential name and reason are required.");
        }
        if self.command.first().is_none_or(|s| s.trim().is_empty())
            || self.command.iter().any(|s| s.contains('\0'))
        {
            return Err("Provide an executable and literal arguments without NUL characters.");
        }
        if self
            .name
            .chars()
            .chain(self.reason.chars())
            .any(char::is_control)
        {
            return Err("Credential names and reasons cannot contain control characters.");
        }
        validate_credential_variable(&self.env_var)
    }
}

pub fn validate_credential_variable(name: &str) -> Result<(), &'static str> {
    let mut chars = name.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    if !valid
        || matches!(
            name,
            "PATH"
                | "HOME"
                | "SHELL"
                | "ENV"
                | "BASH_ENV"
                | "ZDOTDIR"
                | "IFS"
                | "SHELLOPTS"
                | "BASHOPTS"
                | "NODE_OPTIONS"
                | "PYTHONPATH"
                | "PYTHONHOME"
        )
        || ["LD_", "DYLD_", "BRUHS_"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        return Err(
            "Use an uppercase credential variable, not a process-control or Bruhs variable.",
        );
    }
    Ok(())
}

fn is_format_control(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// LINE SEPARATOR and PARAGRAPH SEPARATOR, which text views break lines at
/// but `is_control` doesn't cover. The other line breaks (`\n`, `\r`,
/// U+000B, U+000C, U+0085) are controls.
fn is_line_separator(c: char) -> bool {
    matches!(c, '\u{2028}' | '\u{2029}')
}

/// Preserve readable Unicode while making controls in host-supplied paths
/// visible. Line separators are escaped too, so reviewed text stays on the
/// line it was given and can't fake a line of a card.
pub fn review_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_control() || is_format_control(c) || is_line_separator(c) {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// Safe to stream and display. This type never contains a credential value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretRequest {
    pub id: String,
    pub thread_id: ThreadId,
    pub operation: SecretOperation,
    pub cwd: String,
    pub saved_available: bool,
    #[serde(default)]
    pub storage_unavailable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<Box<crate::connections::ServiceConnection>>,
    /// Which entry Use saved reads (D17). `None` when nothing matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_source: Option<SavedSource>,
}

/// Refused Forget saved on a shared or 1Password entry: forgetting it from
/// one thread would remove it everywhere.
pub const FORGET_SHARED: &str = "Manage shared entries in Settings, Vault.";

/// What the form says beside Use saved.
pub fn saved_source_label(source: SavedSource) -> &'static str {
    match source {
        SavedSource::Project => "Saved for this project",
        SavedSource::Global => "Saved for all projects",
        SavedSource::OnePassword => "From 1Password",
        SavedSource::Bitwarden => "From Bitwarden",
    }
}

/// The thread form's last line while nothing is sent. It describes Save
/// securely, so it reads true beside any saved source (V Task 7 minor).
pub const SECRET_FORM_FOOTER: &str =
    "Save securely keeps it in your OS keychain for this project. Every use needs approval.";

/// Forget saved is offered only for a project's own saved value. A request
/// from an older service has no source and is a project's own.
pub fn forget_offered(request: &SecretRequest) -> bool {
    request.saved_available
        && request
            .saved_source
            .is_none_or(|source| source == SavedSource::Project)
}

/// Sent only to the private submission endpoint, never to the provider.
/// Deliberately has no Debug or Clone implementation.
#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum SecretDecision {
    Provide { value: String, save: bool },
    UseSaved,
    UseConnection { id: String },
    ForgetSaved,
    Decline,
}

/// Metadata only. Neither listings nor mutation responses include a credential value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCredential {
    pub id: String,
    pub name: String,
    pub project_path: String,
    pub state: SavedCredentialState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedCredentialState {
    Saved,
    NeedsAttention,
}

#[cfg(test)]
mod tests;
