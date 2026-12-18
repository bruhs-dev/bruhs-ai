use serde::{Deserialize, Serialize};

use crate::models::attendee::{ConferencingLink, EventAttendee, EventSource};

/// Calendar event — single record persisted to IndexedDB.
///
/// Times are stored as Unix epoch milliseconds (browser-native via `Date.now()`),
/// not date-time types, so the wire shape stays trivially serializable into a
/// `JsValue` for IDB. UI converts to local-time strings on render.
///
/// New fields below the original block are additive and either
/// `Option<T>` or `#[serde(default)]`, so records written by DB_VERSION 2
/// continue to deserialize unchanged.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_at_ms: f64,
    pub end_at_ms: f64,
    /// All-day events ignore the time portion of start/end and span the
    /// whole day from local midnight to local midnight.
    pub all_day: bool,
    /// Bruhs token name for the event color (persimmon, blueberry, pandan…).
    /// `None` falls back to a neutral chrome tone in the UI.
    pub color: Option<String>,
    pub notes: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,

    // ── Added in Phase 0 of Calendar v1 Google Sync ──
    #[serde(default)]
    pub source: EventSource,
    #[serde(default)]
    pub google_event_id: Option<String>,
    #[serde(default)]
    pub calendar_id: Option<String>,
    #[serde(default)]
    pub attendees: Vec<EventAttendee>,
    #[serde(default)]
    pub organizer: Option<EventAttendee>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub conferencing: Option<ConferencingLink>,
    #[serde(default)]
    pub recurring_event_id: Option<String>,
    #[serde(default)]
    pub html_link: Option<String>,
}

impl CalendarEvent {
    /// Whether the event belongs to a read-only provider calendar. Its
    /// time, title and details come from the provider; bruhs never writes
    /// them back, so the apps must not offer to move or edit it.
    pub fn is_provider_read_only(&self) -> bool {
        !matches!(self.source, EventSource::Local)
    }

    /// Move a provider all-day event from the UTC midnights the sync engine
    /// carries (`date` fields are zone-less) to local midnights of the same
    /// dates, the way local all-day events are stored. Without it a
    /// 2026-05-15 event starts on May 14 west of UTC and spills into May 16
    /// east of it. `offset_at` is minutes east of UTC at an instant.
    /// Idempotent; returns whether the event changed.
    pub fn normalize_provider_all_day(&mut self, offset_at: impl Fn(i64) -> i32 + Copy) -> bool {
        use crate::calendar::zone::{is_unnormalized_provider_all_day, provider_all_day_to_local};
        use crate::EpochMs;
        if !self.all_day || !self.is_provider_read_only() {
            return false;
        }
        let start = EpochMs::saturating_from_f64(self.start_at_ms).as_millis();
        let end = EpochMs::saturating_from_f64(self.end_at_ms).as_millis();
        if !is_unnormalized_provider_all_day(start, offset_at) {
            return false;
        }
        self.start_at_ms =
            EpochMs::saturating_from_i64(provider_all_day_to_local(start, offset_at)).as_f64();
        if is_unnormalized_provider_all_day(end, offset_at) {
            self.end_at_ms =
                EpochMs::saturating_from_i64(provider_all_day_to_local(end, offset_at)).as_f64();
        }
        true
    }
}

#[cfg(test)]
mod tests;
