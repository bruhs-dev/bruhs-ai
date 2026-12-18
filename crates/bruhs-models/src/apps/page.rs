//! Settings, Apps (D21): the wire types both apps and the server share, the
//! rules that read a token's test call, and the page's copy.
//!
//! The write-only bodies ([`AppConnect`], [`AppReplace`]) hold a token, so
//! they derive neither `Debug` nor `Clone`. Every other type here is value
//! free.

use super::{AccountTenant, AppConnector, CONNECTORS, REDACTED};
use crate::connections::ServiceProvider;
use crate::crew::BruhLook;
use crate::secrets::{review_text, SavedCredentialState};
use crate::vault::{
    server_port, CredentialScope, VaultAttention, VaultBusy, MAX_APP_ACCOUNT_CHARS, MAX_NAME_CHARS,
    WAIT_FOR_CHANGE, WAIT_FOR_CHECK,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

mod form;
pub use form::*;

// Page copy.
pub const APPS_TITLE: &str = "Plugins";
pub const APPS_DESCRIPTION: &str = "Connect plugins with tokens stored in your OS keychain.";
pub const CONNECT: &str = "Connect";
pub const TEST: &str = "Test";
pub const REPLACE_TOKEN: &str = "Replace token";
pub const DISCONNECT: &str = "Disconnect";
pub const TEST_AND_CONNECT: &str = "Test and connect";
pub const GET_TOKEN: &str = "Get a token";
pub const SCOPE_SHARED: &str = "Bruhs you grant it to";
pub const NO_MAILBOXES: &str = "No mail accounts connected.";
pub const NO_BRUHS_FOR_APPS: &str = "Make a bruh to grant it plugins.";
/// Names the line of bruhs that may use a plugin, account or mailbox.
pub const GRANTS_LABEL: &str = "Bruhs with access";
/// The page's three groups: accounts that failed, accounts that work, and
/// plugins with no account.
pub const ATTENTION_GROUP: &str = "Needs attention";
pub const ACTIVE_GROUP: &str = "Active";
pub const INACTIVE_GROUP: &str = "Not active";
/// The fix beside an account that needs attention.
pub const RECONNECT: &str = "Reconnect";
pub const CHECK_AGAIN: &str = "Check again";
/// The short word beside a failing account, whose full reason sits under it.
pub const TEST_FAILED: &str = "Test failed";
pub const CHANGE_UNFINISHED: &str = "Change unfinished";
pub const TOKEN_LOCKED: &str = "Locked";
pub const TOKEN_UNREADABLE: &str = "Unreadable";
/// Connect, on an app that already has an account.
pub const ADD_ACCOUNT: &str = "Add account";
pub const APPS_SEARCH: &str = "Filter your plugins";
pub const NO_APPS_MATCH: &str = "No plugins match.";
/// Settings, Inbox: a Google account's calendars, and the events left from
/// an account disconnected before disconnecting removed them.
pub const CALENDARS_HEADING: &str = "Calendars";
pub const NO_CALENDARS_YET: &str = "No calendars yet. Wait for the next sync.";
pub const IMPORTED_EVENTS: &str = "Events imported before it was disconnected";
pub const REMOVE_IMPORTED: &str = "Remove all";
pub const APPS_LOADING: &str = "Loading plugins.";
/// Under a connect form's Name.
pub const APP_NAME_HINT: &str = "Leave it empty to name it after the plugin and account.";
/// A replacement token whose test call names another account (ruling F24).
pub const ANOTHER_ACCOUNT: &str =
    "That token belongs to another account. Connect it as a new account.";
/// The same app, account and scope connected twice (ruling F24).
pub const ACCOUNT_CONNECTED: &str = "That account is already connected. Replace its token instead.";
/// The mail cache couldn't list its mailboxes.
pub const MAILBOXES_UNAVAILABLE: &str = "Bruhs couldn't read your mail accounts. Try again.";
/// A connect or replace body that isn't one: never serde's text, which can
/// quote the token.
pub const INVALID_APP_ACCOUNT: &str = "Invalid plugin account.";

/// The listing refused to a page on another address (D23).
/// [`open_apps_from_own_address`] names the address when it knows the port.
pub const OPEN_APPS_FROM_OWN_ADDRESS: &str =
    "Open Bruhs from its own address to see and change plugins.";

/// [`OPEN_APPS_FROM_OWN_ADDRESS`] naming the exact address that may see
/// and change apps, as the vault's notice does: the server binds only
/// `127.0.0.1`. `server` is the client's own server URL.
#[must_use]
pub fn open_apps_from_own_address(server: &str) -> String {
    server_port(server).map_or_else(
        || OPEN_APPS_FROM_OWN_ADDRESS.to_owned(),
        |port| {
            format!(
                "Open Bruhs at http://{}:{port} to see and change plugins.",
                crate::api::SERVER_BIND_HOST
            )
        },
    )
}

/// The failing account's short word for an attention the vault stored.
#[must_use]
pub fn attention_word(attention: VaultAttention) -> &'static str {
    match attention {
        VaultAttention::OnePasswordNeedsYou
        | VaultAttention::BitwardenLocked
        | VaultAttention::KeychainNeedsYou => TOKEN_LOCKED,
        VaultAttention::OnePasswordMissing
        | VaultAttention::OnePasswordNotFound
        | VaultAttention::BitwardenMissing
        | VaultAttention::BitwardenReadFailed
        | VaultAttention::Failed => TOKEN_UNREADABLE,
    }
}

/// Whose an account's row is: its own name when that says more than the
/// app's, the account, and who has it when it isn't one the switches share.
#[must_use]
pub fn app_account_line(app: &AppConnector, account: &AppAccount, bruhs: &[AppsBruh]) -> String {
    let mut parts = Vec::new();
    // The name a Connect gives when the owner types none repeats both.
    if account.name != app.name && account.name != default_account_name(app.name, &account.account)
    {
        parts.push(review_text(&account.name));
    }
    parts.push(review_text(&account.account));
    if account.scope != CredentialScope::Global {
        parts.push(app_scope_line(&account.scope, bruhs));
    }
    parts.join(", ")
}

/// What puts a failing account right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountFix {
    /// The token or a change to it failed: paste one again.
    Reconnect,
    /// Something on this computer was in the way: test it again.
    CheckAgain,
}

impl AccountFix {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Reconnect => RECONNECT,
            Self::CheckAgain => CHECK_AGAIN,
        }
    }
}

/// Why an account needs attention, if it does: the short word beside it and
/// the fix it offers. `tested` is whether its last Test passed, which
/// stands in for the attention the vault stored.
#[must_use]
pub fn account_trouble(
    account: &AppAccount,
    tested: Option<bool>,
) -> Option<(&'static str, AccountFix)> {
    if tested == Some(false) {
        return Some((TEST_FAILED, AccountFix::Reconnect));
    }
    if account.state == SavedCredentialState::NeedsAttention {
        return Some((CHANGE_UNFINISHED, AccountFix::Reconnect));
    }
    account
        .attention
        .filter(|_| tested.is_none())
        .map(|attention| (attention_word(attention), AccountFix::CheckAgain))
}

/// One row of the Plugins page.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PluginRow {
    /// A connected account, by its app's id and its vault entry id.
    Account { app: &'static str, id: String },
    /// An app with no account.
    App(&'static str),
}

/// The page's groups, in order, as [`plugin_groups`] fills them.
pub const PLUGIN_GROUPS: [&str; 3] = [ATTENTION_GROUP, ACTIVE_GROUP, INACTIVE_GROUP];

/// Whether the filter keeps a row known by any of `names`.
#[must_use]
pub fn plugin_matches(query: &str, names: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || names
            .iter()
            .any(|name| name.to_lowercase().contains(&query))
}

/// The rows of [`PLUGIN_GROUPS`], each group by name, as the filter leaves
/// them. `tested` is what an account's last Test said, if it ran.
#[must_use]
pub fn plugin_groups(
    listing: &AppsListing,
    query: &str,
    tested: impl Fn(&str) -> Option<bool>,
) -> [Vec<PluginRow>; 3] {
    let mut groups: [Vec<(&str, PluginRow)>; 3] = Default::default();
    let [attention, active, inactive] = &mut groups;
    for app in CONNECTORS
        .iter()
        .filter(|app| plugin_matches(query, &[app.name]))
    {
        let mut connected = false;
        for account in listing.accounts.iter().filter(|a| a.app == app.id) {
            connected = true;
            let row = PluginRow::Account {
                app: app.id,
                id: account.id.clone(),
            };
            if account_trouble(account, tested(&account.id)).is_some() {
                attention.push((app.name, row));
            } else {
                active.push((app.name, row));
            }
        }
        if !connected {
            inactive.push((app.name, PluginRow::App(app.id)));
        }
    }
    groups.map(|mut rows| {
        rows.sort_by_key(|(name, _)| name.to_lowercase());
        rows.into_iter().map(|(_, row)| row).collect()
    })
}

/// How many bruhs a plugin's line names before it counts the rest.
pub const BRUH_ACCESS_SHOWN: usize = 3;
/// A plugin's line when no bruh has it.
pub const NO_BRUH_ACCESS: &str = "None";

/// What follows the named bruhs when `count` have the plugin.
#[must_use]
pub fn bruh_access_more(count: usize) -> Option<String> {
    (count > BRUH_ACCESS_SHOWN).then(|| format!("and {} more", count - BRUH_ACCESS_SHOWN))
}

/// The bruhs that have an account or mailbox, in words.
#[must_use]
pub fn bruh_access_names(names: &[String]) -> String {
    if names.is_empty() {
        return NO_BRUH_ACCESS.into();
    }
    let shown = names[..names.len().min(BRUH_ACCESS_SHOWN)].join(", ");
    match bruh_access_more(names.len()) {
        Some(more) => format!("{shown} {more}"),
        None => shown,
    }
}

/// Why the page's buttons are disabled right now, if they are: the
/// listing loading, a test call, or a change.
#[must_use]
pub fn apps_wait_reason(busy: VaultBusy, loading: bool) -> Option<&'static str> {
    match busy {
        VaultBusy::Idle => None,
        _ if loading => Some(APPS_LOADING),
        VaultBusy::Checking => Some(WAIT_FOR_CHECK),
        VaultBusy::Changing => Some(WAIT_FOR_CHANGE),
    }
}

/// An account's Used by line: [`SCOPE_SHARED`], or "{bruh}'s own" by the
/// bruh's name when the listing has it.
#[must_use]
pub fn app_scope_line(scope: &CredentialScope, bruhs: &[AppsBruh]) -> String {
    match scope {
        CredentialScope::Global => SCOPE_SHARED.into(),
        CredentialScope::Bruh { agent_id } => {
            let name = bruhs
                .iter()
                .find(|bruh| &bruh.agent_id == agent_id)
                .map_or(agent_id.as_str(), |bruh| bruh.name.as_str());
            format!("{}'s own", review_text(name))
        }
        CredentialScope::Project { path } => format!("Project: {}", review_text(path)),
    }
}

/// One connected app account, value free (`GET /api/apps`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AppAccount {
    /// The vault entry's id.
    pub id: String,
    /// The connector id.
    pub app: String,
    pub name: String,
    /// The label the token's test call named.
    pub account: String,
    pub scope: CredentialScope,
    pub state: SavedCredentialState,
    #[serde(default)]
    pub attention: Option<VaultAttention>,
}

/// A connected Gmail or Outlook mailbox a bruh may be granted (D18).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AppMailbox {
    pub mailbox_id: String,
    pub provider: ServiceProvider,
    pub account: String,
}

/// A bruh with its app and mail grants, and why it can't use them now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AppsBruh {
    pub agent_id: String,
    pub name: String,
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub mail: Vec<String>,
    #[serde(default)]
    pub unavailable: Option<String>,
    /// Its face. The default one from an older server.
    #[serde(default)]
    pub look: BruhLook,
}

/// `GET /api/apps`. No `deny_unknown_fields`: a newer server may add more.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct AppsListing {
    #[serde(default)]
    pub accounts: Vec<AppAccount>,
    #[serde(default)]
    pub mailboxes: Vec<AppMailbox>,
    #[serde(default)]
    pub bruhs: Vec<AppsBruh>,
    /// The crew protocol the server speaks (ruling F19): grant switches
    /// work only when `apps_ready(protocol)`. 0 from an older server.
    #[serde(default)]
    pub protocol: u32,
}

/// `POST /api/apps/accounts`. Write-only: deliberately no `Debug` or
/// `Clone`. Older clients may include extra account fields.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConnect {
    pub app: String,
    #[serde(default)]
    pub name: Option<String>,
    pub scope: CredentialScope,
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    pub token: String,
    #[serde(default)]
    pub key: Option<String>,
}

/// `PUT /api/apps/accounts/{id}`. Write-only: deliberately no `Debug` or
/// `Clone`. A legacy secondary key is rejected.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppReplace {
    pub token: String,
    #[serde(default)]
    pub key: Option<String>,
}

/// What a token's test call showed. Never holds the token.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AppTestResult {
    pub ok: bool,
    #[serde(default)]
    pub account: Option<String>,
    pub message: String,
}

/// Why a token's test call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestFailure {
    /// The app said no: 401 or 403, or an `ok` of `false`.
    Refused,
    /// The call never got an answer.
    Unreachable,
    /// Any other answer: another status, or no account in it.
    Unexpected,
}

/// The owner copy for a failed test call.
#[must_use]
pub fn test_failure_message(app_name: &str, failure: TestFailure) -> String {
    match failure {
        TestFailure::Refused => {
            format!("{app_name} refused the token. Check it and what it may do.")
        }
        TestFailure::Unreachable => {
            format!("Bruhs couldn't reach {app_name}. Check your connection and try again.")
        }
        TestFailure::Unexpected => format!(
            "{app_name} answered in a way Bruhs didn't expect. Check the token's account and try again."
        ),
    }
}

#[must_use]
pub fn connected_as(account: &str) -> String {
    format!("Connected as {account}.")
}

/// An account's name when the owner gives none: "{App} {account}", cut to
/// [`MAX_NAME_CHARS`] so a long label never fails the save (ruling F24).
#[must_use]
pub fn default_account_name(app_name: &str, account: &str) -> String {
    let name: String = format!("{app_name} {account}")
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    name.trim_end().to_owned()
}

#[must_use]
pub fn disconnect_confirm(name: &str) -> String {
    format!("Disconnect {name}? Bruhs lose it, and routines that watch it stop.")
}

/// A bruh's own app account, in its Settings (D22).
#[must_use]
pub fn own_app_line(name: &str) -> String {
    format!("{name}: its own")
}

/// A mailbox's account as the page and `list_apps` show it: its label, or
/// "{provider} account" when the cache has none (ruling F14).
#[must_use]
pub fn mailbox_account(provider: ServiceProvider, label: &str) -> String {
    let label = review_text(label.trim());
    if label.is_empty() {
        format!("{} account", provider.name())
    } else {
        label
    }
}

/// The order a bruh's Settings and a poll's choices list app accounts in:
/// by name ignoring case, then by name, then by id.
#[must_use]
pub fn account_order(a: &AppAccount, b: &AppAccount) -> std::cmp::Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.id.cmp(&b.id))
}

/// An app account's name as both apps show it, escaped.
#[must_use]
pub fn app_account_name(account: &AppAccount) -> String {
    review_text(&account.name)
}

/// Beside an account a write left unfinished: the listing keeps it, but
/// its token may not read until it is replaced.
pub const ACCOUNT_NEEDS_ATTENTION: &str = "needs attention";

/// `label` with the account's state when it isn't usable as saved:
/// "{label} (needs attention)".
#[must_use]
pub fn with_account_state(label: String, state: SavedCredentialState) -> String {
    match state {
        SavedCredentialState::Saved => label,
        SavedCredentialState::NeedsAttention => format!("{label} ({ACCOUNT_NEEDS_ATTENTION})"),
    }
}

/// How a shared app account reads beside its switch in a bruh's Settings:
/// "{name}, {App}", or the app id for an app this build doesn't know, with
/// its state when it needs attention.
#[must_use]
pub fn app_account_choice_label(account: &AppAccount) -> String {
    let app = super::connector(&account.app)
        .map_or_else(|| review_text(&account.app), |app| app.name.to_owned());
    with_account_state(
        format!("{}, {app}", app_account_name(account)),
        account.state,
    )
}

/// How a mailbox reads beside its switch or in a poll's account choice:
/// "{account}, {provider}", or [`mailbox_account`]'s "{provider} account"
/// alone when the cache has no label.
#[must_use]
pub fn mailbox_choice_label(mailbox: &AppMailbox) -> String {
    let account = mailbox_account(mailbox.provider, &mailbox.account);
    if review_text(mailbox.account.trim()).is_empty() {
        return account;
    }
    format!("{account}, {}", mailbox.provider.name())
}

/// An account label as stored: shown as [`review_text`] shows it, cut to
/// [`MAX_APP_ACCOUNT_CHARS`] and trimmed (ruling F24). `None` when nothing
/// is left.
#[must_use]
pub fn account_label(raw: &str) -> Option<String> {
    let shown = shown(raw);
    let cut = cut(&shown, MAX_APP_ACCOUNT_CHARS);
    (!cut.is_empty()).then_some(cut)
}

/// The account a test call named, as stored: its label with the tenant the
/// connector names. Slack and Linear use "{label} in {workspace}"
/// when the reply names one. A long label is cut to fit
/// [`MAX_APP_ACCOUNT_CHARS`], never the tenant; only a tenant too long to
/// leave room for any label stands alone, cut. `None` when the label is
/// empty, or when it or the tenant holds a scrubbed secret (an app that
/// echoes the token as the account).
#[must_use]
pub fn account_for(connector: &AppConnector, label: &str, reply: &Value) -> Option<String> {
    let label = shown(label);
    if label.is_empty() || label.contains(REDACTED) {
        return None;
    }
    let (separator, tenant) = match connector.test.tenant {
        AccountTenant::None => return account_label(&label),
        AccountTenant::Workspace(pointer) => match reply.pointer(pointer) {
            Some(Value::String(name)) if !shown(name).is_empty() => (" in ", shown(name)),
            _ => return account_label(&label),
        },
    };
    if tenant.contains(REDACTED) {
        return None;
    }
    let room = MAX_APP_ACCOUNT_CHARS
        .saturating_sub(separator.chars().count())
        .saturating_sub(tenant.chars().count());
    let label = cut(&label, room);
    if label.is_empty() {
        return account_label(&tenant);
    }
    Some(format!("{label}{separator}{tenant}"))
}

/// Reads a test call's answer: 401 and 403 are `Refused`; any other non-2xx
/// is `Unexpected`; an `ok` pointer holding `false` is `Refused` (Slack
/// answers 200 on a bad token) and one holding anything but `true` is
/// `Unexpected`; then the first account pointer holding a string or number
/// names the account, stored as [`account_for`] makes it, or it is
/// `Unexpected`.
pub fn test_account(
    connector: &AppConnector,
    status: u16,
    body: &Value,
) -> Result<String, TestFailure> {
    let test = &connector.test;
    match status {
        401 | 403 => return Err(TestFailure::Refused),
        200..=299 => {}
        _ => return Err(TestFailure::Unexpected),
    }
    if let Some(pointer) = test.ok {
        match body.pointer(pointer) {
            Some(Value::Bool(true)) => {}
            Some(Value::Bool(false)) => return Err(TestFailure::Refused),
            _ => return Err(TestFailure::Unexpected),
        }
    }
    let label = test
        .account
        .iter()
        .find_map(|pointer| match body.pointer(pointer)? {
            Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .ok_or(TestFailure::Unexpected)?;
    account_for(connector, &label, body).ok_or(TestFailure::Unexpected)
}

/// Text as [`review_text`] shows it, trimmed.
fn shown(raw: &str) -> String {
    review_text(raw.trim())
}

/// The first `chars` characters, trimmed at the end.
fn cut(text: &str, chars: usize) -> String {
    let cut: String = text.chars().take(chars).collect();
    cut.trim_end().to_owned()
}

#[cfg(test)]
mod tests;
