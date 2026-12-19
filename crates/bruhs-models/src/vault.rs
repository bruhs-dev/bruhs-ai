//! The vault: logins, keys and 1Password references the owner keeps for
//! threads and bruhs. Entries, scopes and kinds, their validation, sign-in
//! origins, one-time code setup (`totp`) and the forms and rows both apps
//! show (`form`).
//!
//! Only metadata lives in these types: names, scopes, sign-in pages,
//! usernames and `op://` references. A value (key, password, one-time code
//! setup key) travels only in the write-only request bodies
//! ([`VaultCreate`], [`VaultUpdate`]), which have no `Debug` or `Clone`, and
//! no error here repeats one.

mod form;
mod totp;
pub use form::*;
pub use totp::*;

use crate::api::SERVER_BIND_HOST;
use crate::secrets::{review_text, SavedCredentialState};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;

// Page copy.
pub const VAULT_TITLE: &str = "Vault";
pub const VAULT_DESCRIPTION: &str = "Manage logins, keys, and linked password-manager items.";
pub const NEW_ENTRY: &str = "New entry";
pub const SAVE_ENTRY: &str = "Save entry";
pub const CANCEL: &str = "Cancel";
pub const EDIT: &str = "Edit";
pub const CHECK: &str = "Check";
pub const DELETE: &str = "Delete";
pub const KEEP: &str = "Keep";

// Kind, scope and source labels.
pub const KIND_LOGIN: &str = "Login";
pub const KIND_KEY: &str = "Key";
pub const KIND_BITWARDEN: &str = "Bitwarden";
pub const BITWARDEN_REFERENCE_HINT: &str =
    "Use bw://ITEM-ID/username, bw://ITEM-ID/password, or bw://ITEM-ID/totp.";
pub const STATE_IN_BITWARDEN: &str = "Read from Bitwarden when used.";
pub const KIND_ONE_PASSWORD: &str = "1Password";
/// An app token, kept for Settings, Apps (D8).
pub const KIND_APP: &str = "Plugin";
/// An entry of a kind a newer Bruhs wrote.
pub const KIND_OTHER: &str = "Other";
pub const SCOPE_GLOBAL: &str = "All projects";
pub const SCOPE_PROJECT: &str = "One project";
pub const SCOPE_BRUH: &str = "One bruh";
pub const SOURCE_SAVED: &str = "Saved here";
pub const SOURCE_ONE_PASSWORD: &str = "1Password";

// Field labels.
pub const FIELD_NAME: &str = "Name";
pub const FIELD_KIND: &str = "Kind";
pub const FIELD_USED_BY: &str = "Used by";
pub const FIELD_PROJECT: &str = "Project folder";
pub const FIELD_BRUH: &str = "Bruh";
pub const FIELD_VALUE: &str = "Value";
pub const FIELD_SIGN_IN: &str = "Sign-in page";
pub const FIELD_STORED_IN: &str = "Stored in";
pub const FIELD_USERNAME: &str = "Username";
pub const FIELD_PASSWORD: &str = "Password";
pub const FIELD_TOTP: &str = "One-time code setup key";
pub const FIELD_REMOVE_TOTP: &str = "Remove one-time code";
pub const FIELD_USERNAME_REF: &str = "Username reference";
pub const FIELD_PASSWORD_REF: &str = "Password reference";
pub const FIELD_TOTP_REF: &str = "One-time code reference";
pub const FIELD_REFERENCE: &str = "Reference";
pub const SEARCH_PLACEHOLDER: &str = "Search by name, site or project";

// Hints.
pub const TOTP_HINT: &str = "Paste the setup key or the otpauth link from the site's QR code.";
pub const KEEP_HINT: &str = "Values are never shown. Leave a value empty to keep it.";
pub const REFERENCE_HINT: &str = "References look like op://Vault/Item/field.";
pub const OP_MISSING_HINT: &str =
    "1Password CLI not found. Install it and turn on its app integration to use references.";
pub const FIXED_HINT: &str = "Delete it and create it again to change its name or where it's used.";
/// An app token's row: the Apps page tests, replaces and grants it (D8).
/// Also the vault routes' refusal of the kind.
pub const MANAGE_IN_APPS: &str = "Manage it in Settings, Plugins.";
/// An entry of a kind a newer Bruhs wrote: this one can only delete it.
pub const FROM_NEWER: &str = "From a newer Bruhs.";

// State and result lines.
pub const STATE_SAVED: &str = "Stored in your OS keychain. Value hidden.";
pub const STATE_IN_ONE_PASSWORD: &str = "Read from 1Password when used.";
pub const STATE_NEEDS_ATTENTION: &str = "Needs attention. Replace or delete it to finish a change.";
/// A newer Bruhs' entry: this build can't say where its value is.
pub const STATE_UNKNOWN: &str = "This Bruhs can only delete it.";
/// The empty vault's heading, and the line under it.
pub const EMPTY: &str = "No entries yet";
pub const EMPTY_HINT: &str = "New entry adds a login, a key or a password-manager item.";
pub const NO_MATCH: &str = "Nothing in the vault matches your search.";
pub const CHECK_OK: &str = "Ready.";
pub const ENTRY_UPDATED: &str = "Saved.";
pub const REFRESH: &str = "Refresh";
pub const LOADING: &str = "Loading the vault.";
/// Follows a listing's error.
pub const LOAD_RETRY: &str = "Refresh to try again.";
/// Why the page's buttons wait while one change runs.
pub const WAIT_FOR_CHANGE: &str = "Wait for the current change to finish.";
/// Why the page's buttons wait while one entry's Check reads it.
pub const WAIT_FOR_CHECK: &str = "Wait for the check to finish.";
/// Why One bruh can't be chosen yet.
pub const NO_BRUHS: &str = "Make a bruh first to give it an entry of its own.";
/// The listing refused to a page on another address (ruling F26 and its
/// Task 10 amendment): the page can neither show nor change the vault.
/// [`open_from_own_address`] names the address when it knows the port.
pub const OPEN_FROM_OWN_ADDRESS: &str =
    "Open Bruhs from its own address to see and change the vault.";

/// [`OPEN_FROM_OWN_ADDRESS`] naming the exact address that may change the
/// vault (rereview I1): the server binds only `127.0.0.1`, so another
/// loopback name of its port can be another program's page. `server` is the
/// client's own server URL; with no port in it the copy names none.
#[must_use]
pub fn open_from_own_address(server: &str) -> String {
    server_port(server).map_or_else(
        || OPEN_FROM_OWN_ADDRESS.to_owned(),
        |port| {
            format!("Open Bruhs at http://{SERVER_BIND_HOST}:{port} to see and change the vault.")
        },
    )
}

/// How every refusal of a change only the owner may make begins.
const FROM_OWN_ADDRESS: &str = "Open Bruhs from its own address ";

/// Whether `message` is the service's refusal of a change only the owner's
/// own app may make: a vault, app or access change, a card's answer, a
/// bruh's deletion or its Computer (rulings F26, BC I2, A2 I1 and BC M1).
#[must_use]
pub fn is_owner_refusal(message: &str) -> bool {
    [
        OWNER_ONLY,
        OWNER_ONLY_CARD,
        OWNER_ONLY_DELETE_BRUH,
        crate::crew::OWNER_ONLY_APPS,
        crate::crew::OWNER_ONLY_ACCESS,
        crate::crew::COMPUTER_OWNER_ONLY,
    ]
    .contains(&message)
}

/// `message`, naming the exact address when it is an owner refusal
/// ([`is_owner_refusal`]) and `server`, the client's own server URL, has a
/// port, as the vault's and the Apps page's notices do. Any other message
/// comes back as it is.
#[must_use]
pub fn at_own_address(message: &str, server: &str) -> String {
    match (
        is_owner_refusal(message),
        message.strip_prefix(FROM_OWN_ADDRESS),
        server_port(server),
    ) {
        (true, Some(rest), Some(port)) => {
            format!("Open Bruhs at http://{SERVER_BIND_HOST}:{port} {rest}")
        }
        _ => message.to_owned(),
    }
}

/// The explicit port of an `http(s)://host:port` URL.
pub(crate) fn server_port(url: &str) -> Option<u16> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, authority)| authority);
    let (_, port) = authority.rsplit_once(':')?;
    port.parse().ok()
}

/// A vault call that got no answer: the service isn't reachable.
pub const VAULT_UNREACHABLE: &str =
    "Bruhs couldn't reach its service. Check that it's running, then refresh.";
/// A vault call the service failed in a way that has no fixed copy.
pub const VAULT_FAILED: &str = "The vault couldn't do that. Refresh and try again.";
/// How long either app waits for one vault call. A change or a check can
/// wait on a keychain or 1Password prompt: the server bounds a read by 30
/// seconds and `op` by 25, so the page waits longer than both before it
/// gives up with [`VAULT_UNREACHABLE`] and its buttons come back.
pub const VAULT_CALL_TIMEOUT_MS: u32 = 75_000;
/// The longest service sentence a vault page shows; a longer body isn't
/// one of the routes' messages.
const MAX_VAULT_MESSAGE_LEN: usize = 512;

/// A change (a save or a delete) that got no answer may still have landed
/// on the server (rereview M5): the page reloads its listing and says so.
pub const MAY_HAVE_CHANGED: &str =
    "Bruhs didn't answer, so the change may have gone through. Check the list before you try again.";

/// The line a vault page shows above its list after a change, on both apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultNotice {
    /// The change landed: [`ENTRY_UPDATED`].
    Saved,
    /// The change got no answer and the listing reloads:
    /// [`MAY_HAVE_CHANGED`].
    MayHaveChanged,
}

impl VaultNotice {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Saved => ENTRY_UPDATED,
            Self::MayHaveChanged => MAY_HAVE_CHANGED,
        }
    }

    /// Whether the line warns (durian) rather than confirms (pandan).
    #[must_use]
    pub const fn warns(self) -> bool {
        matches!(self, Self::MayHaveChanged)
    }
}

/// Why a vault call failed, as either app saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultFailure<'a> {
    /// No answer in time: the service is down, unreachable or stuck.
    NoAnswer,
    /// The service answered `code`, with `error` its `{"error": …}`
    /// sentence when it sent one.
    Status { code: u16, error: Option<&'a str> },
    /// An answer the app couldn't read, or a call it couldn't send.
    Other,
}

impl VaultFailure<'_> {
    /// Whether a failed change may still have landed, so the page reloads
    /// its listing and shows [`VaultNotice::MayHaveChanged`] rather than
    /// the failure: only a call that got no answer. An answered failure
    /// changed nothing.
    #[must_use]
    pub const fn may_have_landed(self) -> bool {
        matches!(self, Self::NoAnswer)
    }
}

/// What a vault page shows for a failed call, on both apps. A refusal
/// (4xx) or an unavailable keychain or 1Password (503) shows the vault
/// routes' own sentence, which is fixed copy from this module and core's
/// vault errors and never holds a value (`bruhs-server` `routes/vault.rs`).
/// Anything else, a 500 or a body that isn't a short sentence, shows
/// [`VAULT_FAILED`], and no answer at all [`VAULT_UNREACHABLE`].
#[must_use]
pub fn vault_failure_message(failure: VaultFailure<'_>) -> &str {
    match failure {
        VaultFailure::NoAnswer => VAULT_UNREACHABLE,
        VaultFailure::Other => VAULT_FAILED,
        VaultFailure::Status { code, error } => error
            .map(str::trim)
            .filter(|_| (400..500).contains(&code) || code == 503)
            .filter(|error| !error.is_empty() && error.len() <= MAX_VAULT_MESSAGE_LEN)
            .unwrap_or(VAULT_FAILED),
    }
}

// Route copy (D22).
/// A vault request body that isn't an entry. Never repeats the body.
pub const INVALID_ENTRY: &str = "Invalid vault entry.";
/// An entry another save or another window deleted.
pub const ENTRY_GONE: &str = "That entry is gone. Refresh the vault.";
pub const PROJECT_MISSING: &str = "That project folder doesn't exist.";
pub const BRUH_MISSING: &str = "That bruh doesn't exist.";
/// A vault change, or a bruh's grants, sent from a page other than this
/// server's own or a configured one (ruling F26).
pub const OWNER_ONLY: &str = "Open Bruhs from its own address to change the vault.";
/// An answer to a bruh's ask to use a vault key from such a page.
pub const OWNER_ONLY_CARD: &str = "Open Bruhs from its own address to answer this card.";
/// Deleting a bruh, which deletes its own vault entries, from such a page
/// (ruling BC I2).
pub const OWNER_ONLY_DELETE_BRUH: &str = "Open Bruhs from its own address to delete a bruh.";

// Validation copy.
pub const DUPLICATE_NAME: &str = "Another entry used there has that name.";
/// Two saves of one entry crossed; the later one changed nothing.
pub const ENTRY_CHANGED: &str = "This entry changed while you were saving. Try again.";
pub const ENTER_NAME: &str = "Enter a name.";
pub const NAME_CHARACTERS: &str = "Names can't contain control or formatting characters.";
pub const NAME_TOO_LONG: &str = "Keep names under 80 characters.";
pub const ENTER_VALUE: &str = "Enter a value.";
pub const ENTER_PASSWORD: &str = "Enter a password.";
pub const VALUE_NUL: &str = "Values can't contain NUL characters.";
pub const VALUE_TOO_LONG: &str = "Keep values under 16 KB.";
pub const PASSWORD_TOO_LONG: &str = "Keep the password under 4 KB.";
pub const USERNAME_TOO_LONG: &str = "Keep the username under 256 characters.";
pub const USERNAME_CHARACTERS: &str = "Usernames can't contain control characters.";
pub const ENTER_PROJECT: &str = "Enter the project folder.";
pub const CHOOSE_BRUH: &str = "Choose a bruh.";
/// An app token is for bruhs, never a project's threads (D8).
pub const APPS_NOT_PROJECTS: &str =
    "Plugins are for bruhs. Choose Bruhs you grant it to, or One bruh.";
pub const CHOOSE_APP: &str = "Choose a plugin.";
pub const REFERENCE_SHAPE: &str = "Use a reference like op://Vault/Item/field.";
pub const KIND_FIXED: &str = "Keep the entry's kind. Delete it and create another to change it.";
pub const ORIGIN_FIXED: &str = "Delete it and create it again to use it on another site.";
pub const SIGN_IN_SCHEME: &str = "Use an http or https sign-in page.";
pub const SIGN_IN_LOCAL: &str =
    "Use a sign-in page on another computer. Bruh browsers can't reach this one.";
pub const SIGN_IN_ENCODED: &str = "Use the site's plain address, not an encoded one.";
pub const SIGN_IN_ADDRESS: &str =
    "Use a sign-in page without a username, password or spaces in its address.";

/// Most bytes a key value may hold (16 KiB).
pub const MAX_VALUE_BYTES: usize = 16 * 1024;
/// Most bytes a login password may hold (4 KiB).
pub const MAX_PASSWORD_BYTES: usize = 4 * 1024;
/// Most characters in a login username.
pub const MAX_USERNAME_CHARS: usize = 256;
/// Most characters in an entry name, after trimming.
pub const MAX_NAME_CHARS: usize = 80;
/// Most bytes in an `op://` reference.
pub const MAX_REFERENCE_BYTES: usize = 512;
/// Most characters in an app token's account, the label its test call
/// named (ruling F24). The same cap as a call's `account`, so a bruh can
/// name any stored account when more than one fits.
pub const MAX_APP_ACCOUNT_CHARS: usize = crate::apps::MAX_ACCOUNT_CHARS;

/// Who an entry serves (D2). Project entries serve thread requests in that
/// canonical folder, Global ones every thread and the bruhs they are
/// granted to, and Bruh entries only that bruh.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CredentialScope {
    Project { path: String },
    Global,
    Bruh { agent_id: String },
}

impl CredentialScope {
    /// The scope's part of a keychain account (D5): `global`,
    /// `bruh:<agent_id>` or `project:<first 16 hex of sha256(path)>`.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Global => "global".into(),
            Self::Bruh { agent_id } => format!("bruh:{agent_id}"),
            Self::Project { path } => {
                let hash = format!("{:x}", Sha256::digest(path.as_bytes()));
                format!("project:{}", &hash[..16])
            }
        }
    }
}

/// One field of a login a bruh can fill.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SecretField {
    Username,
    Password,
    Totp,
}

impl SecretField {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Password => "password",
            Self::Totp => "one-time code",
        }
    }
}

/// Where a login's values live. Saved keeps the username as metadata and the
/// password and setup key in the keychain; 1Password keeps `op://`
/// references only.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum LoginFields {
    Saved {
        username: String,
        #[serde(default)]
        totp: bool,
    },
    OnePassword {
        username: String,
        password: String,
        #[serde(default)]
        totp: Option<String>,
    },
    Bitwarden {
        username: String,
        password: String,
        #[serde(default)]
        totp: Option<String>,
    },
}

/// A login's metadata: its sign-in page and where its values live.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LoginMeta {
    pub url: String,
    pub fields: LoginFields,
}

impl LoginMeta {
    /// The exact origin a fill needs ([`login_origin`]).
    #[must_use]
    pub fn origin(&self) -> Option<String> {
        login_origin(&self.url).ok()
    }

    /// The fields a bruh can fill: the password always, the username unless
    /// a Saved login has none (a fill never types an empty one), and the
    /// one-time code when the login has one.
    #[must_use]
    pub fn fields(&self) -> Vec<SecretField> {
        let (username, totp) = match &self.fields {
            LoginFields::Saved { username, totp } => (!username.is_empty(), *totp),
            LoginFields::OnePassword { totp, .. } | LoginFields::Bitwarden { totp, .. } => {
                (true, totp.is_some())
            }
        };
        let mut fields = Vec::with_capacity(3);
        if username {
            fields.push(SecretField::Username);
        }
        fields.push(SecretField::Password);
        if totp {
            fields.push(SecretField::Totp);
        }
        fields
    }
}

/// An app token's metadata (D8): the connector id, the account its test
/// call named, and any legacy account metadata. Secrets live in the keychain.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AppTokenMeta {
    pub app: String,
    pub account: String,
    #[serde(default)]
    pub params: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VaultKind {
    Value,
    Login(LoginMeta),
    OnePassword {
        reference: String,
    },
    Bitwarden {
        reference: String,
    },
    /// Serves `app_request` and app polls only: no fill, thread request or
    /// key use ever matches it (D8).
    AppToken(AppTokenMeta),
    /// A kind a newer Bruhs wrote. Listed and deletable, never used or
    /// written back (ruling F3).
    #[serde(other)]
    Other,
}

impl VaultKind {
    /// Old plugin credentials can still be deleted from the vault, but cannot be used.
    #[must_use]
    pub fn supported_app_token(&self) -> bool {
        matches!(self, Self::AppToken(meta) if crate::apps::connector(&meta.app).is_some())
    }

    /// Whether the Vault page's form can change it: an app token is the
    /// Apps page's, and a newer Bruhs' kind isn't understood here.
    #[must_use]
    pub fn editable(&self) -> bool {
        !matches!(self, Self::AppToken(_) | Self::Other)
    }
}

/// The last failure on an entry, kept in memory and shown on its row.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VaultAttention {
    OnePasswordNeedsYou,
    OnePasswordMissing,
    OnePasswordNotFound,
    BitwardenMissing,
    BitwardenLocked,
    BitwardenReadFailed,
    KeychainNeedsYou,
    Failed,
}

impl VaultAttention {
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::OnePasswordNeedsYou => {
                "1Password needs you. Sign in to the 1Password app, then check again."
            }
            Self::OnePasswordMissing => "1Password CLI isn't installed.",
            Self::OnePasswordNotFound => "1Password has no item at that reference.",
            Self::BitwardenMissing => "Install the Bitwarden Password Manager CLI on this host.",
            Self::BitwardenLocked => {
                "Unlock Bitwarden and make BW_SESSION available to this host’s Bruhs service."
            }
            Self::BitwardenReadFailed => {
                "Could not read this Bitwarden field. Check the item ID and the unlocked session."
            }
            Self::KeychainNeedsYou => {
                "Your keychain needs you. Allow access on this computer, then check again."
            }
            Self::Failed => "Bruhs couldn't read this entry. Check it again.",
        }
    }
}

/// One vault entry as listed. Never holds a value.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VaultEntry {
    pub id: String,
    pub name: String,
    pub scope: CredentialScope,
    pub kind: VaultKind,
    pub state: SavedCredentialState,
    #[serde(default)]
    pub attention: Option<VaultAttention>,
}

/// A bruh's name, for scope lines and the picker.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VaultBruh {
    pub agent_id: String,
    pub name: String,
}

/// `GET /api/vault`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct VaultListing {
    #[serde(default)]
    pub entries: Vec<VaultEntry>,
    #[serde(default)]
    pub bruhs: Vec<VaultBruh>,
    /// Whether the 1Password CLI was found. Finding it never runs it.
    #[serde(default)]
    pub one_password: bool,
}

/// `POST /api/vault/{id}/check`: whether one read worked, never the value.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VaultCheck {
    pub ok: bool,
    pub message: String,
}

/// Which entry answered a thread's credential request.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SavedSource {
    Project,
    Global,
    OnePassword,
    Bitwarden,
}

/// `POST /api/vault`. Write-only: deliberately no `Debug` or `Clone`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultCreate {
    pub name: String,
    pub scope: CredentialScope,
    pub secret: VaultSecretInput,
}

/// `PUT /api/vault/{id}`. Write-only: deliberately no `Debug` or `Clone`.
/// Name, scope, kind and a login's origin stay as created.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultUpdate {
    pub secret: VaultSecretInput,
}

/// An entry's kind with its values. On an update a missing value keeps the
/// stored one.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VaultSecretInput {
    Value {
        #[serde(default)]
        value: Option<String>,
    },
    Login {
        url: String,
        fields: LoginInput,
    },
    OnePassword {
        reference: String,
    },
    Bitwarden {
        reference: String,
    },
    /// An app token (D8). Only the Apps routes send it; `params` are the
    /// account metadata and optional legacy key.
    AppToken {
        app: String,
        account: String,
        #[serde(default)]
        params: BTreeMap<String, String>,
        #[serde(default)]
        token: Option<String>,
        #[serde(default)]
        key: Option<String>,
    },
}

/// A login's values. 1Password fields are `op://` references.
#[derive(Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum LoginInput {
    Saved {
        username: String,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        totp: TotpInput,
    },
    OnePassword {
        username: String,
        password: String,
        #[serde(default)]
        totp: Option<String>,
    },
    Bitwarden {
        username: String,
        password: String,
        #[serde(default)]
        totp: Option<String>,
    },
}

/// What to do with a Saved login's one-time code setup key. It is read
/// through a private strict wire form, so `{"action": "keep", "setup": …}`
/// is refused rather than dropping the key.
#[derive(Serialize, Deserialize, Default)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    deny_unknown_fields,
    from = "TotpWire"
)]
pub enum TotpInput {
    #[default]
    Keep,
    Remove,
    Set {
        setup: String,
    },
}

/// `TotpInput` on the wire. Serde ignores extra fields on an internally
/// tagged unit variant even under `deny_unknown_fields`, so the field-free
/// actions are empty structs here. Holds a value: no `Debug` or `Clone`.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum TotpWire {
    Keep {},
    Remove {},
    Set { setup: String },
}

impl From<TotpWire> for TotpInput {
    fn from(wire: TotpWire) -> Self {
        match wire {
            TotpWire::Keep {} => Self::Keep,
            TotpWire::Remove {} => Self::Remove,
            TotpWire::Set { setup } => Self::Set { setup },
        }
    }
}

impl VaultCreate {
    /// A new entry's checks (D6), apart from uniqueness, the project folder
    /// existing and the bruh existing, which the store and server check.
    /// Trims the name in place first, so a body's `" GitHub "` is stored
    /// (and compared for [`DUPLICATE_NAME`]) as `"GitHub"`.
    pub fn validate(&mut self) -> Result<(), &'static str> {
        let trimmed = self.name.trim();
        if trimmed.len() != self.name.len() {
            self.name = trimmed.to_owned();
        }
        validate_entry_name(&self.name)?;
        let app_token = matches!(self.secret, VaultSecretInput::AppToken { .. });
        match &self.scope {
            CredentialScope::Project { .. } if app_token => return Err(APPS_NOT_PROJECTS),
            CredentialScope::Global => {}
            CredentialScope::Project { path } if path.trim().is_empty() => {
                return Err(ENTER_PROJECT)
            }
            CredentialScope::Bruh { agent_id } if agent_id.trim().is_empty() => {
                return Err(CHOOSE_BRUH)
            }
            CredentialScope::Project { .. } | CredentialScope::Bruh { .. } => {}
        }
        if let VaultSecretInput::AppToken { app, params, .. } = &mut self.secret {
            *params = app_params(app, params)?;
        }
        self.secret.validate(None)
    }
}

impl VaultUpdate {
    /// An update's checks against the stored kind: the kind stays, and so
    /// does a login's origin (ruling F3). A missing value keeps the stored
    /// one, except a Saved password replacing a 1Password login's.
    pub fn validate(&self, existing: &VaultKind) -> Result<(), &'static str> {
        let same_kind = matches!(
            (&self.secret, existing),
            (VaultSecretInput::Value { .. }, VaultKind::Value)
                | (VaultSecretInput::Login { .. }, VaultKind::Login(_))
                | (
                    VaultSecretInput::OnePassword { .. },
                    VaultKind::OnePassword { .. }
                )
                | (
                    VaultSecretInput::Bitwarden { .. },
                    VaultKind::Bitwarden { .. }
                )
        ) || matches!(
            (&self.secret, existing),
            (VaultSecretInput::AppToken { app, .. }, VaultKind::AppToken(meta)) if *app == meta.app
        );
        if !same_kind {
            return Err(KIND_FIXED);
        }
        if let (VaultSecretInput::Login { url, .. }, VaultKind::Login(meta)) =
            (&self.secret, existing)
        {
            if Some(login_origin(url)?) != meta.origin() {
                return Err(ORIGIN_FIXED);
            }
        }
        self.secret.validate(Some(existing))
    }
}

impl VaultSecretInput {
    /// The metadata this input would store; `None` for a Value. A Saved
    /// login's `totp` is true only for `TotpInput::Set`: on an update the
    /// store keeps a stored setup key for `Keep`.
    #[must_use]
    pub fn kind_meta(&self) -> Option<VaultKind> {
        match self {
            Self::Value { .. } => None,
            Self::OnePassword { reference } => Some(VaultKind::OnePassword {
                reference: reference.clone(),
            }),
            Self::Bitwarden { reference } => Some(VaultKind::Bitwarden {
                reference: reference.clone(),
            }),
            Self::AppToken {
                app,
                account,
                params,
                ..
            } => Some(VaultKind::AppToken(AppTokenMeta {
                app: app.clone(),
                account: account.clone(),
                params: params.clone(),
            })),
            Self::Login { url, fields } => {
                let fields = match fields {
                    LoginInput::Saved { username, totp, .. } => LoginFields::Saved {
                        username: username.clone(),
                        totp: matches!(totp, TotpInput::Set { .. }),
                    },
                    LoginInput::OnePassword {
                        username,
                        password,
                        totp,
                    } => LoginFields::OnePassword {
                        username: username.clone(),
                        password: password.clone(),
                        totp: totp.clone(),
                    },
                    LoginInput::Bitwarden {
                        username,
                        password,
                        totp,
                    } => LoginFields::Bitwarden {
                        username: username.clone(),
                        password: password.clone(),
                        totp: totp.clone(),
                    },
                };
                Some(VaultKind::Login(LoginMeta {
                    url: url.clone(),
                    fields,
                }))
            }
        }
    }

    /// `existing` is the stored kind on an update, `None` on a create, where
    /// every value is required.
    fn validate(&self, existing: Option<&VaultKind>) -> Result<(), &'static str> {
        match self {
            Self::Value { value } => match value {
                Some(value) => validate_value(value, MAX_VALUE_BYTES, VALUE_TOO_LONG)
                    .map_err(|error| error.unwrap_or(ENTER_VALUE)),
                None if existing.is_some() => Ok(()),
                None => Err(ENTER_VALUE),
            },
            Self::OnePassword { reference } => validate_op_reference(reference),
            Self::Bitwarden { reference } => bitwarden_reference(reference).map(|_| ()),
            Self::AppToken {
                app,
                account,
                params,
                token,
                key,
            } => validate_app_token(
                app,
                account,
                params,
                token.as_deref(),
                key.as_deref(),
                existing,
            ),
            Self::Login { url, fields } => {
                login_origin(url)?;
                match fields {
                    LoginInput::Saved {
                        username,
                        password,
                        totp,
                    } => {
                        validate_username(username)?;
                        let stored_password = matches!(
                            existing,
                            Some(VaultKind::Login(LoginMeta {
                                fields: LoginFields::Saved { .. },
                                ..
                            }))
                        );
                        match password {
                            Some(password) => {
                                validate_value(password, MAX_PASSWORD_BYTES, PASSWORD_TOO_LONG)
                                    .map_err(|error| error.unwrap_or(ENTER_PASSWORD))?;
                            }
                            None if stored_password => {}
                            None => return Err(ENTER_PASSWORD),
                        }
                        if let TotpInput::Set { setup } = totp {
                            parse_totp_setup(setup)?;
                        }
                        Ok(())
                    }
                    LoginInput::OnePassword {
                        username,
                        password,
                        totp,
                    } => {
                        validate_op_reference(username)?;
                        validate_op_reference(password)?;
                        totp.as_deref().map_or(Ok(()), validate_op_reference)
                    }
                    LoginInput::Bitwarden {
                        username,
                        password,
                        totp,
                    } => {
                        let expect = |reference, field| match bitwarden_reference(reference) {
                            Ok((_, actual)) if actual == field => Ok(()),
                            _ => Err(BITWARDEN_REFERENCE_HINT),
                        };
                        expect(username, SecretField::Username)?;
                        expect(password, SecretField::Password)?;
                        totp.as_deref()
                            .map_or(Ok(()), |reference| expect(reference, SecretField::Totp))
                    }
                }
            }
        }
    }
}

/// The connector an app token names.
fn app_connector(app: &str) -> Result<&'static crate::apps::AppConnector, &'static str> {
    crate::apps::connector(app).ok_or(CHOOSE_APP)
}

/// An app token's params, normalized: exactly the app's non-secret values,
/// each as [`crate::apps::validate_param`] reads it (ruling F24). A secret
/// or unknown param is refused, so no value is stored as metadata.
fn app_params(
    app: &str,
    params: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, &'static str> {
    let connector = app_connector(app)?;
    let mut normalized = BTreeMap::new();
    for param in connector.params.iter().filter(|param| !param.secret) {
        let value = params.get(param.id).map_or("", String::as_str);
        normalized.insert(
            param.id.to_owned(),
            crate::apps::validate_param(param, value)?,
        );
    }
    if params.keys().any(|id| !normalized.contains_key(id)) {
        return Err(INVALID_ENTRY);
    }
    Ok(normalized)
}

/// An app token's checks (D8, F24): a known app, its params, an account
/// label that shows as stored, and its secrets. Creation requires a token.
/// An update may keep the stored token.
fn validate_app_token(
    app: &str,
    account: &str,
    params: &BTreeMap<String, String>,
    token: Option<&str>,
    key: Option<&str>,
    existing: Option<&VaultKind>,
) -> Result<(), &'static str> {
    let connector = app_connector(app)?;
    app_params(app, params)?;
    if account.trim().is_empty()
        || account.chars().nth(MAX_APP_ACCOUNT_CHARS).is_some()
        || has_hidden_characters(account)
    {
        return Err(INVALID_ENTRY);
    }
    for (id, value) in [("token", token), ("key", key)] {
        let param = connector.params.iter().find(|param| param.id == id);
        match (param, value) {
            (Some(param), Some(value)) => {
                crate::apps::validate_param(param, value)?;
            }
            (Some(_), None) if existing.is_none() => return Err(crate::apps::ENTER_TOKEN),
            (None, Some(_)) => return Err(INVALID_ENTRY),
            (Some(_) | None, None) => {}
        }
    }
    Ok(())
}

/// `Err(None)` for an empty value, so the caller names the field.
fn validate_value(
    value: &str,
    max_bytes: usize,
    too_long: &'static str,
) -> Result<(), Option<&'static str>> {
    if value.is_empty() {
        return Err(None);
    }
    if value.contains('\0') {
        return Err(Some(VALUE_NUL));
    }
    if value.len() > max_bytes {
        return Err(Some(too_long));
    }
    Ok(())
}

fn validate_username(username: &str) -> Result<(), &'static str> {
    if username.chars().nth(MAX_USERNAME_CHARS).is_some() {
        return Err(USERNAME_TOO_LONG);
    }
    if username.chars().any(char::is_control) {
        return Err(USERNAME_CHARACTERS);
    }
    Ok(())
}

/// Whether text holds a control or a Unicode formatting control (bidi
/// overrides, zero-width characters), the characters [`review_text`] makes
/// visible.
fn has_hidden_characters(text: &str) -> bool {
    review_text(text) != text
}

/// An entry's name: 1 to 80 characters after trimming, no control or
/// formatting characters.
pub fn validate_entry_name(name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ENTER_NAME);
    }
    if has_hidden_characters(name) {
        return Err(NAME_CHARACTERS);
    }
    if name.chars().nth(MAX_NAME_CHARS).is_some() {
        return Err(NAME_TOO_LONG);
    }
    Ok(())
}

/// A linked Bitwarden field uses an exact item UUID and a fixed CLI field.
pub fn bitwarden_reference(reference: &str) -> Result<(crate::Uuid, SecretField), &'static str> {
    let invalid = BITWARDEN_REFERENCE_HINT;
    let (item, field) = reference
        .strip_prefix("bw://")
        .and_then(|rest| rest.split_once('/'))
        .ok_or(invalid)?;
    if item.len() != 36 {
        return Err(invalid);
    }
    let item = crate::Uuid::parse_str(item).map_err(|_| invalid)?;
    let field = match field {
        "username" => SecretField::Username,
        "password" => SecretField::Password,
        "totp" => SecretField::Totp,
        _ => return Err(invalid),
    };
    Ok((item, field))
}

/// A 1Password secret reference: `op://<vault>/<item>/<field>` or
/// `op://<vault>/<item>/<section>/<field>`, at most 512 bytes, and an
/// optional `?attribute=<word>`. Each part is 1Password's own syntax:
/// letters, digits, spaces, `-`, `_` and `.`, not blank (other names are
/// written by their ids). So no shell metacharacter or lookalike passes.
pub fn validate_op_reference(reference: &str) -> Result<(), &'static str> {
    if reference.len() > MAX_REFERENCE_BYTES {
        return Err(REFERENCE_SHAPE);
    }
    let rest = reference.strip_prefix("op://").ok_or(REFERENCE_SHAPE)?;
    let (path, query) = match rest.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (rest, None),
    };
    let segment = |s: &&str| {
        !s.trim().is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'))
    };
    let segments: Vec<&str> = path.split('/').collect();
    if !(3..=4).contains(&segments.len()) || !segments.iter().all(segment) {
        return Err(REFERENCE_SHAPE);
    }
    if let Some(query) = query {
        let word = query.strip_prefix("attribute=").ok_or(REFERENCE_SHAPE)?;
        if word.is_empty() || !word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(REFERENCE_SHAPE);
        }
    }
    Ok(())
}

/// A sign-in page's exact origin (D7): `scheme://host[:port]` as Chrome's
/// `location.origin` shows it. Scheme and host are lowercased, the default
/// port is dropped and an IP host is written canonically (`3232235780` and
/// `192.168.001.004` read `192.168.1.4`), so the origin a fill compares
/// with is the one the page reports. The page must use http or https, have
/// no username, password or spaces in its address, a plain ASCII host
/// without `%` (Chrome decodes and maps those before it resolves them), and
/// not be this computer, which bruh browsers can't reach.
pub fn login_origin(url: &str) -> Result<String, &'static str> {
    let (scheme, rest) = url.split_once("://").ok_or(SIGN_IN_SCHEME)?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(SIGN_IN_SCHEME);
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err(SIGN_IN_SCHEME);
    }
    crate::local_tools::validate_browser_url(&format!("{scheme}://{rest}"))
        .map_err(|_| SIGN_IN_ADDRESS)?;
    if authority.contains('%') || !authority.is_ascii() {
        return Err(SIGN_IN_ENCODED);
    }
    if crate::crew::is_local_host(authority) {
        return Err(SIGN_IN_LOCAL);
    }
    let (host, port) = split_authority(&authority.to_ascii_lowercase()).ok_or(SIGN_IN_SCHEME)?;
    // Checked again in canonical form, whatever spelling reached it.
    if crate::crew::is_local_host(&host) {
        return Err(SIGN_IN_LOCAL);
    }
    let default_port = if scheme == "http" { 80 } else { 443 };
    Ok(match port {
        Some(port) if port != default_port => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    })
}

/// A lowercased authority's canonical host and port, or `None` when either
/// is malformed.
fn split_authority(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (address, after) = inner.split_once(']')?;
        let address = address.parse::<std::net::Ipv6Addr>().ok()?;
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':')?),
        };
        (format!("[{}]", ipv6_origin_text(address)), port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        let valid = host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
        if host.is_empty() || !valid {
            return None;
        }
        let host = if ends_in_number(host) {
            ipv4_host(host)?.to_string()
        } else {
            host.to_owned()
        };
        (host, port)
    };
    let port = match port {
        None => None,
        Some(port) => {
            if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(port.parse::<u16>().ok().filter(|port| *port != 0)?)
        }
    };
    Some((host, port))
}

/// The URL standard's "ends in a number": a host whose last label (a
/// trailing dot aside) is decimal digits or `0x` hex is parsed as IPv4, and
/// fails to load when that parse fails.
fn ends_in_number(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    let last = host.rsplit('.').next().unwrap_or_default();
    (!last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()))
        || last
            .strip_prefix("0x")
            .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The URL standard's IPv4 parser: one to four parts, each decimal, octal
/// (a leading `0`) or hex (`0x`), the last filling the remaining bytes, and
/// one trailing dot allowed.
fn ipv4_host(host: &str) -> Option<std::net::Ipv4Addr> {
    let host = host.strip_suffix('.').unwrap_or(host);
    let number = |part: &str| -> Option<u64> {
        if let Some(hex) = part.strip_prefix("0x") {
            if hex.is_empty() {
                Some(0)
            } else {
                u64::from_str_radix(hex, 16).ok()
            }
        } else if part.len() > 1 && part.starts_with('0') {
            u64::from_str_radix(&part[1..], 8).ok()
        } else if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let parts = host.split('.').map(number).collect::<Option<Vec<u64>>>()?;
    let (last, head) = parts.split_last()?;
    if head.len() > 3 || head.iter().any(|part| *part > 255) {
        return None;
    }
    let room = 8 * (4 - u32::try_from(head.len()).ok()?);
    if *last >= 1u64 << room {
        return None;
    }
    let value = head
        .iter()
        .zip([24u32, 16, 8])
        .fold(*last, |value, (part, shift)| value | part << shift);
    u32::try_from(value).ok().map(std::net::Ipv4Addr::from)
}

/// An IPv6 address as the URL standard writes it: lowercase hex pieces,
/// the first longest run of two or more zero pieces as `::`, and never a
/// dotted IPv4 tail (unlike `Ipv6Addr`'s `Display`).
fn ipv6_origin_text(address: std::net::Ipv6Addr) -> String {
    let pieces = address.segments();
    let mut best: Option<(usize, usize)> = None;
    let mut start = 0;
    while start < pieces.len() {
        if pieces[start] != 0 {
            start += 1;
            continue;
        }
        let end = (start..pieces.len())
            .find(|&index| pieces[index] != 0)
            .unwrap_or(pieces.len());
        if end - start > 1 && best.is_none_or(|(s, e)| end - start > e - s) {
            best = Some((start, end));
        }
        start = end;
    }
    let hex = |range: &[u16]| {
        range
            .iter()
            .map(|piece| format!("{piece:x}"))
            .collect::<Vec<_>>()
            .join(":")
    };
    match best {
        Some((start, end)) => format!("{}::{}", hex(&pieces[..start]), hex(&pieces[end..])),
        None => hex(&pieces),
    }
}

/// Whether a page is on exactly this origin. An unknown page never is.
#[must_use]
pub fn same_origin(page_url: Option<&str>, origin: &str) -> bool {
    page_url
        .and_then(|url| login_origin(url).ok())
        .is_some_and(|page| page == origin)
}

#[cfg(test)]
mod tests;
