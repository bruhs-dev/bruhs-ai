//! Token storage. Tokens live in the OS credential store via the `keyring`
//! crate: the login keychain on macOS, the Credential Manager on Windows and
//! the Secret Service (gnome-keyring / KWallet) on Linux. The backends are
//! enabled through keyring's cargo features; without them keyring silently
//! uses an in-memory mock and nothing persists.
//!
//! Keychain calls block (and can wait on an OS prompt), so [`TokenStore`]
//! runs every operation on tokio's blocking pool. Tests build the store with
//! [`TokenStore::in_memory`], which never touches the real keychain.
//!
//! Each Google Calendar account has its own item: the legacy account keeps
//! `bruhs-ai` / `google-calendar`, further accounts use
//! `google-calendar:{h}` (see [`super::accounts::AccountSlot`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::accounts::AccountSlot;

const SERVICE: &str = "bruhs-ai";

/// Buffer (in ms) before `expires_at_ms` at which we proactively refresh.
const REFRESH_BUFFER_MS: i64 = 60_000;

/// Public, no-secrets-leak-via-Debug token bundle.
#[derive(Clone, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_ms: i64,
    pub email: Option<String>,
    pub obtained_at_ms: i64,
    /// Google's stable id for the account (`sub`). Missing on tokens saved
    /// before several accounts could connect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSet")
            .field("access_token", &"<redacted>")
            .field("refresh_token", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("email", &self.email)
            .field("obtained_at_ms", &self.obtained_at_ms)
            .field("subject", &self.subject.as_ref().map(|_| "<set>"))
            .finish()
    }
}

impl TokenSet {
    pub fn is_expiring_soon(&self, now_ms: i64) -> bool {
        (self.expires_at_ms - now_ms) <= REFRESH_BUFFER_MS
    }
}

/// Result type for keychain operations.
pub type TokenResult<T> = Result<T, TokenError>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TokenError {
    #[error("no tokens stored")]
    NotFound,
    #[error("keychain error: {0}")]
    Keyring(#[from] keyring::Error),
    #[error("token serde error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("keychain task did not finish: {0}")]
    Join(#[from] tokio::task::JoinError),
}

/// In-memory entries by keychain account, shared by a store's clones.
type MemoryEntries = Arc<Mutex<HashMap<String, Arc<keyring::Entry>>>>;

/// Where tokens are kept.
#[derive(Clone)]
enum Backend {
    /// The OS credential store, opened per operation.
    Os,
    /// keyring's mock credential, one per keychain account (tests).
    Memory(MemoryEntries),
}

/// Handle to one account's stored Google token bundle. Cheap to clone.
#[derive(Clone)]
pub struct TokenStore {
    backend: Backend,
    /// The keychain account under [`SERVICE`].
    account: String,
}

impl std::fmt::Debug for TokenStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let backend = match self.backend {
            Backend::Os => "os",
            Backend::Memory(_) => "memory",
        };
        f.debug_struct("TokenStore")
            .field("backend", &backend)
            .field("account", &self.account)
            .finish()
    }
}

impl TokenStore {
    /// The OS credential store, at the legacy account (`bruhs-ai` /
    /// `google-calendar`).
    pub fn os() -> Self {
        Self {
            backend: Backend::Os,
            account: AccountSlot::Legacy.keychain_account(),
        }
    }

    /// A private in-memory store backed by keyring's mock credential, at
    /// the legacy account. Every clone (and every [`Self::for_slot`] of it)
    /// shares the same entries, so `put` followed by `get` round-trips.
    pub fn in_memory() -> Self {
        Self {
            backend: Backend::Memory(Arc::default()),
            account: AccountSlot::Legacy.keychain_account(),
        }
    }

    /// The same backend at `slot`'s keychain account.
    #[must_use]
    pub fn for_slot(&self, slot: &AccountSlot) -> Self {
        Self {
            backend: self.backend.clone(),
            account: slot.keychain_account(),
        }
    }

    /// Run `op` against the entry on the blocking pool.
    async fn with_entry<T, F>(&self, op: F) -> TokenResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&keyring::Entry) -> TokenResult<T> + Send + 'static,
    {
        let backend = self.backend.clone();
        let account = self.account.clone();
        tokio::task::spawn_blocking(move || match backend {
            Backend::Os => op(&keyring::Entry::new(SERVICE, &account)?),
            Backend::Memory(entries) => {
                let entry = {
                    let mut map = entries.lock().unwrap_or_else(PoisonError::into_inner);
                    Arc::clone(map.entry(account).or_insert_with(|| {
                        Arc::new(keyring::Entry::new_with_credential(Box::new(
                            keyring::mock::MockCredential::default(),
                        )))
                    }))
                };
                op(&entry)
            }
        })
        .await?
    }

    /// Persist a `TokenSet`. Overwrites any existing entry.
    pub async fn put(&self, tokens: &TokenSet) -> TokenResult<()> {
        let payload = serde_json::to_string(tokens)?;
        self.with_entry(move |entry| Ok(entry.set_password(&payload)?))
            .await
    }

    /// Load the stored `TokenSet`; `NotFound` before the first connect.
    pub async fn get(&self) -> TokenResult<TokenSet> {
        self.with_entry(|entry| match entry.get_password() {
            Ok(payload) => Ok(serde_json::from_str(&payload)?),
            Err(keyring::Error::NoEntry) => Err(TokenError::NotFound),
            Err(e) => Err(TokenError::Keyring(e)),
        })
        .await
    }

    /// Delete the stored tokens. Ok when there were none.
    pub async fn delete(&self) -> TokenResult<()> {
        self.with_entry(|entry| match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(TokenError::Keyring(e)),
        })
        .await
    }
}

#[cfg(test)]
mod tests;
