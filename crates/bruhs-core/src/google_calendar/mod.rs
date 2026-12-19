//! Public surface for Google Calendar sync.
//!
//! `GoogleCalendarHandle::from_env` builds an instance from env vars. When
//! BRUHS_GOOGLE_CLIENT_ID / BRUHS_GOOGLE_CLIENT_SECRET are unset the handle
//! still loads, but every OAuth action returns a clear "not configured"
//! error and the sync loop never starts.
//!
//! Constructing a handle does no I/O and spawns nothing; call
//! [`GoogleCalendarHandle::start_background`] from inside the runtime that
//! should own the sync loop.
//!
//! Several Google accounts can connect side by side (see [`accounts`]).
//! Methods (all idempotent enough to be safely retried):
//!   - `start_oauth(login_hint) -> { auth_url, state }`: add an account
//!   - `complete_oauth(code, state) -> Result<account id, HandleError>`
//!   - `disconnect(account) -> Result<(), HandleError>`
//!   - `state() -> Vec<GoogleCalendarSyncState>`: one per connected account

pub mod accounts;
pub mod client;
pub mod config;
pub mod cursor;
mod http;
pub mod mapping;
pub mod oauth;
pub mod paths;
pub mod pending;
pub mod pkce;
pub mod sync_engine;
pub mod tokens;

use bruhs_models::{Calendar, CalendarSyncEvent, GoogleCalendarSyncState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use accounts::{AccountRecord, AccountSlot};
use config::{ConfigError, OAuthConfig};
use cursor::{CalendarFiles, CursorError};
use pending::PendingPkceCache;
use sync_engine::{tag_calendars, AccountStore};
use tokens::{TokenError, TokenSet, TokenStore};

/// One-line status the UI consumes.
#[derive(Debug, Clone, serde::Serialize)]
pub struct StartOAuthResponse {
    pub auth_url: String,
    pub state: String,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum HandleError {
    #[error(transparent)]
    NotConfigured(ConfigError),
    #[error(transparent)]
    OAuth(oauth::OAuthError),
    #[error(transparent)]
    Token(TokenError),
    #[error("invalid or expired OAuth state")]
    InvalidState,
    #[error(transparent)]
    Storage(#[from] CursorError),
    /// No connected account has this id.
    #[error("unknown Google Calendar account: {0}")]
    UnknownAccount(String),
    /// Google did not say which account signed in, and the legacy slot is
    /// taken, so there is nowhere safe to keep the tokens.
    #[error("Google did not say which account signed in; try again")]
    UnknownIdentity,
}

pub struct GoogleCalendarHandle {
    config: Option<OAuthConfig>,
    pending: Arc<PendingPkceCache>,
    engine: sync_engine::SyncEngine,
    started: AtomicBool,
}

fn now_ms() -> i64 {
    bruhs_time::Timestamp::now().as_millis()
}

fn same_address(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
}

impl GoogleCalendarHandle {
    /// Build a handle from env using the OS keychain and the per-user state
    /// directory. Missing env vars leave it unconfigured (see module docs).
    pub fn from_env() -> Self {
        Self::new(
            OAuthConfig::from_env().ok(),
            TokenStore::os(),
            CalendarFiles::default_location(),
        )
    }

    /// Build a handle over explicit storage (tests use
    /// [`TokenStore::in_memory`] and a temp [`CalendarFiles`]). Both name
    /// the legacy account; further accounts are derived from them.
    pub fn new(config: Option<OAuthConfig>, tokens: TokenStore, files: CalendarFiles) -> Self {
        Self {
            config,
            pending: Arc::new(PendingPkceCache::new()),
            engine: sync_engine::SyncEngine::new(tokens, files),
            started: AtomicBool::new(false),
        }
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<CalendarSyncEvent> {
        self.engine.subscribe()
    }

    /// Run a sync tick now.
    pub fn force_sync(&self) {
        self.engine.force_sync();
    }

    /// Run a sync tick now that re-lists every enabled calendar instead of
    /// continuing from stored sync tokens. Call this when a subscriber
    /// lagged and dropped events; they are replayed as upserts/deletes.
    pub fn force_full_sync(&self) {
        self.engine.force_full_sync();
    }

    /// Whether a full resync was requested and has not completed yet.
    pub fn full_sync_pending(&self) -> bool {
        self.engine.full_sync_pending()
    }

    /// Spawn the background sync loop on `runtime`. A no-op when OAuth is
    /// not configured or the loop is already running.
    pub fn start_background(&self, runtime: &tokio::runtime::Handle) {
        let Some(cfg) = self.config.clone() else {
            return;
        };
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let engine = self.engine.clone();
        runtime.spawn(async move {
            engine.run_forever(cfg, client::CalendarClient::new()).await;
        });
    }

    fn config(&self) -> Result<&OAuthConfig, HandleError> {
        self.config
            .as_ref()
            .ok_or(HandleError::NotConfigured(ConfigError::MissingClientId))
    }

    /// Start adding a Google Calendar account. Google shows its account
    /// chooser with `login_hint` preselected; whichever account signs in is
    /// added, or updated in place when it is already connected.
    pub fn start_oauth(&self, login_hint: Option<&str>) -> Result<StartOAuthResponse, HandleError> {
        let cfg = self.config()?;
        let (verifier, _challenge) = pkce::generate_verifier_and_challenge();
        let state = pkce::generate_state();
        self.pending
            .insert(state.clone(), verifier.clone(), now_ms());
        let auth_url = oauth::build_auth_url(cfg, &state, &verifier, login_hint);
        Ok(StartOAuthResponse { auth_url, state })
    }

    /// Finish a sign-in: exchange the code and keep the tokens in the slot
    /// of the account that signed in. Returns that account's id.
    pub async fn complete_oauth(&self, code: &str, state: &str) -> Result<String, HandleError> {
        let cfg = self.config()?;
        let pending = self
            .pending
            .take(state, now_ms())
            .ok_or(HandleError::InvalidState)?;
        let exchanged = oauth::exchange_code_for_tokens(cfg, code, &pending.verifier)
            .await
            .map_err(HandleError::OAuth)?;
        // Who signed in decides where the tokens go. Without it the legacy
        // slot (when free) still works, as it always has.
        let who = match oauth::fetch_userinfo(cfg, &exchanged.access_token).await {
            Ok(info) => info,
            Err(e) => {
                tracing::warn!("google userinfo lookup failed: {e}");
                oauth::UserInfo::default()
            }
        };
        let (slot, fresh) = self.slot_for(&who).await?;
        let account = self.engine.account(&slot);
        if fresh {
            // A slot taken by a new account starts empty: an older build's
            // disconnect left the legacy files of whoever used it before.
            account.files.clear_slot(&slot).await?;
        }
        let now = now_ms();
        let tokens = TokenSet {
            access_token: exchanged.access_token,
            refresh_token: exchanged.refresh_token,
            expires_at_ms: now + exchanged.expires_in_secs * 1000,
            email: who.email.clone(),
            obtained_at_ms: now,
            subject: who.sub.clone(),
        };
        account
            .tokens
            .put(&tokens)
            .await
            .map_err(HandleError::Token)?;
        // Signing in again resumes a paused account.
        account.files.set_paused(false).await?;
        if let (AccountSlot::Account(key), Some(subject)) = (&slot, who.sub) {
            self.engine
                .files()
                .upsert_account(AccountRecord {
                    key: key.clone(),
                    subject,
                    email: who.email,
                })
                .await?;
        }
        // List the account's calendars and sync them now.
        self.engine.refresh_now();
        Ok(slot.id().to_owned())
    }

    /// The slot for the account `who` names: its own when it is already
    /// connected (by subject, or by address for legacy tokens saved without
    /// one), else the legacy slot when free, else a new slot. The flag is
    /// whether the slot is new to this account.
    async fn slot_for(&self, who: &oauth::UserInfo) -> Result<(AccountSlot, bool), HandleError> {
        let records = self.engine.files().load_accounts().await?;
        if let Some(record) = who.sub.as_deref().and_then(|sub| {
            records
                .iter()
                .find(|record| record.subject == sub && AccountSlot::from_id(&record.key).is_some())
        }) {
            return Ok((record.slot(), false));
        }
        let legacy_free = match self.engine.tokens().get().await {
            Ok(stored) => {
                let same = match (&stored.subject, &who.sub) {
                    (Some(stored), Some(sub)) => stored == sub,
                    (None, _) => same_address(stored.email.as_deref(), who.email.as_deref()),
                    (Some(_), None) => same_address(stored.email.as_deref(), who.email.as_deref()),
                };
                if same {
                    return Ok((AccountSlot::Legacy, false));
                }
                false
            }
            Err(TokenError::NotFound) => true,
            Err(e) => {
                // Unknown: never overwrite what might be there.
                tracing::warn!("could not read the first Google Calendar account: {e}");
                false
            }
        };
        if legacy_free {
            return Ok((AccountSlot::Legacy, true));
        }
        who.sub
            .as_deref()
            .map(|sub| (AccountSlot::for_subject(sub), true))
            .ok_or(HandleError::UnknownIdentity)
    }

    /// Disconnect one account: delete its tokens, its calendar list and
    /// sync cursors, and its registry row. Other accounts are untouched.
    /// The grant is not revoked at Google: the same OAuth client may serve
    /// other features, and a revoke would end those too.
    pub async fn disconnect(&self, account: &str) -> Result<(), HandleError> {
        let slot = self.known_slot(account).await?;
        let store = self.engine.account(&slot);
        store.tokens.delete().await.map_err(HandleError::Token)?;
        if let AccountSlot::Account(key) = &slot {
            self.engine.files().remove_account(key).await?;
        }
        self.engine.files().clear_slot(&slot).await?;
        // Status only: clients also poll `state()`.
        self.engine.emit(CalendarSyncEvent::Disconnected {
            account: Some(slot.id().to_owned()),
        });
        Ok(())
    }

    /// Pause or resume one account's sync. A paused account keeps its
    /// sign-in, calendars and events; the sync skips it until it resumes,
    /// which syncs it at once.
    pub async fn set_paused(&self, account: &str, paused: bool) -> Result<(), HandleError> {
        let slot = self.known_slot(account).await?;
        self.engine.account(&slot).files.set_paused(paused).await?;
        if !paused {
            self.engine.force_sync();
        }
        Ok(())
    }

    /// The slot `account` names, when it is the legacy slot or in the
    /// registry.
    async fn known_slot(&self, account: &str) -> Result<AccountSlot, HandleError> {
        let slot = AccountSlot::from_id(account)
            .ok_or_else(|| HandleError::UnknownAccount(account.to_owned()))?;
        if let AccountSlot::Account(key) = &slot {
            let known = self
                .engine
                .files()
                .load_accounts()
                .await?
                .iter()
                .any(|record| &record.key == key);
            if !known {
                return Err(HandleError::UnknownAccount(account.to_owned()));
            }
        }
        Ok(slot)
    }

    /// Every account's stored calendars, each naming its account. An
    /// unreadable list is an error, not `[]`.
    pub async fn list_calendars(&self) -> Result<Vec<Calendar>, HandleError> {
        let mut out = Vec::new();
        for account in self.engine.accounts().await? {
            out.extend(tag_calendars(
                account.files.load_calendars().await?,
                &account.slot,
            ));
        }
        Ok(out)
    }

    /// Toggle one calendar's `sync_enabled` (in whichever account holds it)
    /// and trigger an immediate event-sync. Returns the updated calendar or
    /// `None` if no account has the id.
    pub async fn patch_calendar(
        &self,
        id: &str,
        sync_enabled: bool,
    ) -> Result<Option<Calendar>, HandleError> {
        let mut first_error = None;
        for account in self.engine.accounts().await? {
            let list = match account.files.set_sync_enabled(id, sync_enabled).await {
                Ok(Some(list)) => tag_calendars(list, &account.slot),
                Ok(None) => continue,
                Err(e) => {
                    first_error.get_or_insert(e);
                    continue;
                }
            };
            let found = list.iter().find(|c| c.id == id).cloned();
            // Status only: the caller gets the updated calendar in the reply.
            self.engine.emit(CalendarSyncEvent::CalendarsRefreshed {
                calendars: list,
                account: Some(account.slot.id().to_owned()),
            });
            self.engine.force_sync();
            return Ok(found);
        }
        match first_error {
            Some(e) => Err(e.into()),
            None => Ok(None),
        }
    }

    /// One state per connected account: the legacy account (when it holds
    /// tokens) first, then the registry's, each with its calendars and the
    /// last time its primary calendar synced.
    pub async fn state(&self) -> Vec<GoogleCalendarSyncState> {
        let accounts = match self.engine.accounts().await {
            Ok(accounts) => accounts,
            Err(e) => {
                tracing::warn!("could not read the google calendar accounts: {e}");
                vec![self.engine.account(&AccountSlot::Legacy)]
            }
        };
        let records = self
            .engine
            .files()
            .load_accounts()
            .await
            .unwrap_or_default();
        let mut out = Vec::new();
        for account in accounts {
            let email = match &account.slot {
                AccountSlot::Legacy => match account.tokens.get().await {
                    Ok(tokens) => tokens.email,
                    Err(TokenError::NotFound) => continue,
                    Err(e) => {
                        tracing::warn!("could not read google tokens: {e}");
                        continue;
                    }
                },
                // The registry row stands for the connection: no keychain
                // read just to show the account.
                AccountSlot::Account(key) => records
                    .iter()
                    .find(|record| &record.key == key)
                    .and_then(|record| record.email.clone()),
            };
            out.push(Self::account_state(&account, email).await);
        }
        out
    }

    async fn account_state(
        account: &AccountStore,
        email: Option<String>,
    ) -> GoogleCalendarSyncState {
        let calendars = match account.files.load_calendars().await {
            Ok(list) => tag_calendars(list, &account.slot),
            Err(e) => {
                tracing::warn!("could not read the calendar list: {e}");
                Vec::new()
            }
        };
        let primary = calendars
            .iter()
            .find(|c| c.primary)
            .and_then(|c| c.provider_id.clone())
            .unwrap_or_else(|| sync_engine::PRIMARY_CALENDAR.to_owned());
        let mut last_synced_at = match account.files.load_cursor(&primary).await {
            Ok(cursor) => cursor.last_synced_at_ms,
            Err(e) => {
                tracing::warn!("could not read the primary sync cursor: {e}");
                None
            }
        };
        if last_synced_at.is_none() && primary != sync_engine::PRIMARY_CALENDAR {
            last_synced_at = account
                .files
                .load_cursor(sync_engine::PRIMARY_CALENDAR)
                .await
                .ok()
                .and_then(|cursor| cursor.last_synced_at_ms);
        }
        let paused = match account.files.paused().await {
            Ok(paused) => paused,
            Err(e) => {
                tracing::warn!("could not read whether the account is paused: {e}");
                false
            }
        };
        GoogleCalendarSyncState {
            last_synced_at,
            calendars,
            paused,
            ..GoogleCalendarSyncState::connected(email).with_account(account.slot.id())
        }
    }
}

impl Default for GoogleCalendarHandle {
    fn default() -> Self {
        Self::from_env()
    }
}

#[cfg(test)]
mod tests;
