//! Vault grants on a bruh: which entries it may use, the choices its
//! Settings offer, protocol 4 and the copy both apps show (D2, D3, D23).
//! The entries themselves live in [`crate::vault`].

use super::{service_notice, AccessLevel, VAULT_PROTOCOL};
use crate::agent::AgentProvider;
use crate::secrets::review_text;
use crate::vault::{
    vault_row, CredentialScope, VaultEntry, VaultKind, VaultListing, KIND_APP, KIND_KEY,
    KIND_LOGIN, KIND_ONE_PASSWORD, KIND_OTHER,
};

/// A bruh holds at most this many grants.
pub const MAX_VAULT_GRANTS: usize = 64;
/// The longest entry id a grant names (64 hex legacy ids and `v1-…` fit).
const MAX_GRANT_ID_CHARS: usize = 80;

pub const VAULT_GRANTS_LABEL: &str = "Vault";
pub const VAULT_GRANTS_HINT: &str =
    "Logins it may fill on their own sites without asking. A key still asks each time it's used.";
pub const VAULT_GRANTS_NONE: &str = "No shared logins or keys yet. Add one in Settings, Vault.";
/// A new agent's id is one a deleted bruh had, and that bruh's own vault
/// entries aren't deleted yet: the new agent would inherit them.
pub const BRUH_ID_PENDING_DELETE: &str =
    "A deleted bruh used this ID and its own vault entries aren't removed yet. Use another ID.";
pub const VAULT_NEEDS_CLAUDE: &str = "The vault needs a Claude model.";
pub const VAULT_NEEDS_ASK_OR_FULL: &str = "The vault needs Ask first or Full access.";
const TOO_MANY_GRANTS: &str = "Grant at most 64 vault entries.";
const NOT_AN_ENTRY: &str = "That isn't a vault entry.";

/// Whether a service understands vault grants.
#[must_use]
pub fn vault_ready(protocol: u32) -> bool {
    protocol >= VAULT_PROTOCOL
}

/// Why a bruh's vault grants are off on this service: an older service's
/// update notice once its version is known, and `None` while grants work or
/// the version is still unknown.
#[must_use]
pub fn vault_reason(protocol: Option<u32>) -> Option<&'static str> {
    let protocol = protocol.filter(|protocol| !vault_ready(*protocol))?;
    service_notice(protocol, None).map(|notice| notice.message())
}

/// Why a bruh at `level` on `provider` can't use vault entries, if it
/// can't: logins fill only in a Computer and keys go through a Claude
/// tool at Ask or Full (D18), so neither reaches Codex or Read only.
#[must_use]
pub fn vault_unavailable(level: AccessLevel, provider: AgentProvider) -> Option<&'static str> {
    if provider != AgentProvider::Claude {
        Some(VAULT_NEEDS_CLAUDE)
    } else if level == AccessLevel::ReadOnly {
        Some(VAULT_NEEDS_ASK_OR_FULL)
    } else {
        None
    }
}

pub(super) fn grant_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_GRANT_ID_CHARS
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Grants as a sorted set, without checking them.
pub(super) fn grant_set(entries: &[String]) -> Vec<String> {
    let mut set = entries.to_vec();
    set.sort();
    set.dedup();
    set
}

/// The grants a bruh stores: sorted, deduped, each an entry id
/// (`[A-Za-z0-9_-]`, 1 to 80 characters), at most [`MAX_VAULT_GRANTS`].
///
/// # Errors
///
/// The owner-facing reason when an id isn't an entry id or there are too
/// many.
pub fn normalize_grants(entries: Vec<String>) -> Result<Vec<String>, &'static str> {
    if !entries.iter().all(|id| grant_id_ok(id)) {
        return Err(NOT_AN_ENTRY);
    }
    let set = grant_set(&entries);
    if set.len() > MAX_VAULT_GRANTS {
        return Err(TOO_MANY_GRANTS);
    }
    Ok(set)
}

/// Whether bruh `agent_id` may use `entry` (D2): its own entries always,
/// Global ones it was granted, and nothing else. Never an app token, which
/// only `app_request` and app polls use (D8), nor a newer Bruhs' kind.
#[must_use]
pub fn usable_by(entry: &VaultEntry, agent_id: &str, grants: &[String]) -> bool {
    if !vault_grantable(&entry.kind) {
        return false;
    }
    match &entry.scope {
        CredentialScope::Bruh { agent_id: owner } => owner == agent_id,
        CredentialScope::Global => grants.contains(&entry.id),
        CredentialScope::Project { .. } => false,
    }
}

/// What a bruh's Settings offer: its own entries, always usable, and the
/// Global ones it can be granted. Each sorted by name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VaultChoices {
    pub own: Vec<VaultEntry>,
    pub shared: Vec<VaultEntry>,
}

/// Whether a bruh's Vault section deals with this kind: not an app token
/// (the Apps section's) nor a newer Bruhs' kind.
fn vault_grantable(kind: &VaultKind) -> bool {
    !matches!(kind, VaultKind::AppToken(_) | VaultKind::Other)
}

/// The choices for bruh `agent_id`. Project entries, other bruhs' entries,
/// app tokens and newer kinds are never offered.
#[must_use]
pub fn vault_choices(entries: &[VaultEntry], agent_id: &str) -> VaultChoices {
    let mut choices = VaultChoices::default();
    for entry in entries.iter().filter(|entry| vault_grantable(&entry.kind)) {
        match &entry.scope {
            CredentialScope::Bruh { agent_id: owner } if owner == agent_id => {
                choices.own.push(entry.clone());
            }
            CredentialScope::Global => choices.shared.push(entry.clone()),
            CredentialScope::Bruh { .. } | CredentialScope::Project { .. } => {}
        }
    }
    choices.own.sort_by(entry_order);
    choices.shared.sort_by(entry_order);
    choices
}

/// The order a bruh's Settings list entries in: by name ignoring case,
/// then by name, then by id.
pub(super) fn entry_order(a: &VaultEntry, b: &VaultEntry) -> std::cmp::Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.id.cmp(&b.id))
}

/// How a shared entry reads in a bruh's Settings: its name, as the Vault
/// page shows it, and its kind.
#[must_use]
pub fn vault_choice_label(entry: &VaultEntry) -> String {
    let kind = match entry.kind {
        VaultKind::Value => KIND_KEY,
        VaultKind::Login(_) => KIND_LOGIN,
        VaultKind::OnePassword { .. } => KIND_ONE_PASSWORD,
        VaultKind::Bitwarden { .. } => crate::vault::KIND_BITWARDEN,
        VaultKind::AppToken(_) => KIND_APP,
        VaultKind::Other => KIND_OTHER,
    };
    format!("{}, {kind}", review_text(&entry.name))
}

/// Whether a bruh's vault picks should follow the stored grants: while the
/// section is `off` (disabled), while the owner hasn't changed them since
/// the form was filled (`edited == filled`), or once the owner's picks
/// match the stored ones. `Some` is then the grants to show and to count as
/// filled from, so Save never puts back grants another app replaced, nor
/// sends a pick made before the section went off. Compared as sets. Both
/// apps use this rule (as [`super::computer_switch_follows`]).
#[must_use]
pub fn vault_grants_follow(
    edited: &[String],
    filled: &[String],
    stored: &[String],
    off: bool,
) -> Option<Vec<String>> {
    let edited = grant_set(edited);
    (off || edited == grant_set(filled) || edited == grant_set(stored)).then(|| stored.to_vec())
}

/// The line for one of the bruh's own entries.
#[must_use]
pub fn vault_own_line(name: &str) -> String {
    format!("{name}: its own")
}

/// One row of a bruh's Vault section: an entry it owns, as a line, or a
/// shared one it can be granted, as a switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultGrantRow {
    Own { id: String, line: String },
    Shared { id: String, label: String, on: bool },
}

/// The rows for bruh `agent_id` with `grants` picked: its own entries,
/// then the shared ones, each in [`vault_choices`]' order. Names and kinds
/// read as on the Vault page. Both apps draw these.
#[must_use]
pub fn vault_grant_rows(
    listing: &VaultListing,
    agent_id: &str,
    grants: &[String],
) -> Vec<VaultGrantRow> {
    let choices = vault_choices(&listing.entries, agent_id);
    let own = choices.own.iter().map(|entry| VaultGrantRow::Own {
        id: entry.id.clone(),
        line: vault_own_line(&vault_row(entry, &listing.bruhs).name),
    });
    let shared = choices.shared.iter().map(|entry| VaultGrantRow::Shared {
        id: entry.id.clone(),
        label: vault_choice_label(entry),
        on: usable_by(entry, agent_id, grants),
    });
    own.chain(shared).collect()
}

/// Adds or removes one grant, keeping the set sorted as the service stores
/// it, so toggling back to the stored set leaves Save off.
pub fn toggle_vault_grant(grants: &mut Vec<String>, id: &str, on: bool) {
    grants.retain(|grant| grant != id);
    if on {
        grants.push(id.to_owned());
        grants.sort();
    }
}

#[cfg(test)]
mod tests;
