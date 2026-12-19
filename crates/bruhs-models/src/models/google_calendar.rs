use serde::{Deserialize, Serialize};

use crate::models::calendar::Calendar;
use crate::models::calendar_event::CalendarEvent;

/// The id of the Google Calendar account that keeps the names a single
/// account has always used (keychain `google-calendar`, state files at the
/// root of `calendar/google`). Every further account is named by 16 hex
/// characters of a hash of its stable subject. A record or frame without an
/// account belongs to this one: that is all an older build wrote.
pub const LEGACY_GOOGLE_ACCOUNT: &str = "default";

/// The account `account` names, [`LEGACY_GOOGLE_ACCOUNT`] when it names none.
pub fn google_account(account: Option<&str>) -> &str {
    account.unwrap_or(LEGACY_GOOGLE_ACCOUNT)
}

/// Whether bruhs holds Google tokens, and for which account. Only a
/// connection has an account, so "disconnected as you@example.com" cannot
/// be represented.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum GoogleConnection {
    #[default]
    Disconnected,
    Connected {
        /// The account's address, when Google reported one.
        email: Option<String>,
    },
}

/// Public, secret-free view of the Google Calendar connection. Safe to
/// serialize over the wire. Tokens live in the OS keychain, never here.
///
/// The sync fields are kept whatever the connection: clients learn sync
/// times from the event stream before they fetch the connection.
///
/// On the wire this is the flat object it has always been:
/// `{connected, email, last_synced_at, last_error, calendars}`, plus
/// `account` when it names one. Reading a disconnected object that still
/// names an email drops the email.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    from = "GoogleCalendarSyncStateWire",
    into = "GoogleCalendarSyncStateWire"
)]
pub struct GoogleCalendarSyncState {
    /// Which Google Calendar account this is; `None` reads as
    /// [`LEGACY_GOOGLE_ACCOUNT`].
    pub account: Option<String>,
    pub connection: GoogleConnection,
    pub last_synced_at: Option<i64>,
    pub last_error: Option<String>,
    pub calendars: Vec<Calendar>,
    /// The account is connected but its sync is paused: its events stay
    /// stored and hidden until it resumes.
    pub paused: bool,
}

impl GoogleCalendarSyncState {
    /// Connected as `email`, with nothing synced yet.
    pub fn connected(email: Option<String>) -> Self {
        Self {
            connection: GoogleConnection::Connected { email },
            ..Self::default()
        }
    }

    /// This state with its account set.
    #[must_use]
    pub fn with_account(mut self, account: impl Into<String>) -> Self {
        self.account = Some(account.into());
        self
    }

    /// The account this state belongs to.
    pub fn account_id(&self) -> &str {
        google_account(self.account.as_deref())
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.connection, GoogleConnection::Connected { .. })
    }

    /// The connected account's address.
    pub fn email(&self) -> Option<&str> {
        match &self.connection {
            GoogleConnection::Connected { email } => email.as_deref(),
            GoogleConnection::Disconnected => None,
        }
    }

    /// Apply a status frame of the sync stream; both apps share this
    /// reducer. Returns whether `event` was a status frame (event and
    /// calendar-list frames are the caller's).
    ///
    /// Only a completed sync advances `last_synced_at`: that time bounds
    /// the remote changes a client has seen, and conflict detection treats
    /// local edits after it as local intent. A failure keeps the previous
    /// sync time and records the error, so the settings never show a failed
    /// attempt as a fresh sync.
    ///
    /// A status frame that names another account is still a status frame
    /// but leaves this state alone; one that names no account (an older
    /// server's) applies to every account.
    pub fn apply_status(&mut self, event: &CalendarSyncEvent) -> bool {
        if !event.is_status() {
            return false;
        }
        if event
            .account()
            .is_some_and(|account| account != self.account_id())
        {
            return true;
        }
        match event {
            CalendarSyncEvent::StreamOpened => {}
            CalendarSyncEvent::SyncStarted { .. } => self.last_error = None,
            CalendarSyncEvent::SyncCompleted { at_ms, .. } => {
                self.last_synced_at = Some(crate::EpochMs::saturating_from_f64(*at_ms).as_millis());
                self.last_error = None;
            }
            CalendarSyncEvent::SyncFailed { message, .. } => {
                self.last_error = Some(message.clone());
            }
            CalendarSyncEvent::Disconnected { .. } => *self = Self::default(),
            CalendarSyncEvent::EventUpserted { .. }
            | CalendarSyncEvent::EventDeleted { .. }
            | CalendarSyncEvent::CalendarsRefreshed { .. } => return false,
        }
        true
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct GoogleCalendarSyncStateWire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    #[serde(default)]
    connected: bool,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    last_synced_at: Option<i64>,
    #[serde(default)]
    last_error: Option<String>,
    #[serde(default)]
    calendars: Vec<Calendar>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    paused: bool,
}

impl From<GoogleCalendarSyncStateWire> for GoogleCalendarSyncState {
    fn from(wire: GoogleCalendarSyncStateWire) -> Self {
        Self {
            account: wire.account,
            connection: if wire.connected {
                GoogleConnection::Connected { email: wire.email }
            } else {
                GoogleConnection::Disconnected
            },
            last_synced_at: wire.last_synced_at,
            last_error: wire.last_error,
            calendars: wire.calendars,
            paused: wire.paused,
        }
    }
}

impl From<GoogleCalendarSyncState> for GoogleCalendarSyncStateWire {
    fn from(state: GoogleCalendarSyncState) -> Self {
        let (connected, email) = match state.connection {
            GoogleConnection::Connected { email } => (true, email),
            GoogleConnection::Disconnected => (false, None),
        };
        Self {
            account: state.account,
            connected,
            email,
            last_synced_at: state.last_synced_at,
            last_error: state.last_error,
            calendars: state.calendars,
            paused: state.paused,
        }
    }
}

/// Sync-channel event broadcast from `bruhs-server` to subscribed
/// clients over `GET /api/calendar/events/stream`. All variants are
/// idempotent — replaying the stream from the beginning produces the
/// same local state.
///
/// Status and calendar-list frames name the Google Calendar account they
/// belong to; a frame without one (an older server's) is about every
/// account. A delete names the calendar its event was in, so the same
/// invitation seen through two accounts is removed only from one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CalendarSyncEvent {
    StreamOpened,
    SyncStarted {
        at_ms: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    EventUpserted {
        event: Box<CalendarEvent>,
    },
    EventDeleted {
        google_event_id: String,
        /// The local id of the calendar the event was deleted from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calendar_id: Option<String>,
    },
    CalendarsRefreshed {
        calendars: Vec<Calendar>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    SyncCompleted {
        at_ms: f64,
        upserted: usize,
        deleted: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    SyncFailed {
        at_ms: f64,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    Disconnected {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
}

impl CalendarSyncEvent {
    /// The account a status or calendar-list frame names.
    pub fn account(&self) -> Option<&str> {
        match self {
            Self::SyncStarted { account, .. }
            | Self::CalendarsRefreshed { account, .. }
            | Self::SyncCompleted { account, .. }
            | Self::SyncFailed { account, .. }
            | Self::Disconnected { account } => account.as_deref(),
            Self::StreamOpened | Self::EventUpserted { .. } | Self::EventDeleted { .. } => None,
        }
    }

    /// Whether this frame only reports sync status (no events, no list).
    pub fn is_status(&self) -> bool {
        matches!(
            self,
            Self::StreamOpened
                | Self::SyncStarted { .. }
                | Self::SyncCompleted { .. }
                | Self::SyncFailed { .. }
                | Self::Disconnected { .. }
        )
    }
}

#[cfg(test)]
mod tests;
