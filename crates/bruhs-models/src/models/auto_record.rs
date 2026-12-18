//! Calendar-driven auto-recording: the user's thresholds and the pure
//! per-tick decision policy, shared by the web and the desktop. Settings
//! live in localStorage; per-event opt-outs are a separate
//! `HashSet<google_event_id>` alongside.

use crate::num::ToFloatLossy;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{CalendarEvent, Meeting};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutoRecordSettings {
    /// Master switch. When false, the watcher is a no-op regardless of
    /// the other fields.
    pub enabled: bool,
    /// Minimum number of attendees on a calendar event for auto-record
    /// to consider it a meeting. 0 means "any event"; default is 2.
    pub min_attendees: u32,
    /// Seconds after the event's scheduled `end_at_ms` to keep recording
    /// before stopping. Default 60 — catches the tail of conversations
    /// that run a minute over.
    pub stop_delay_secs: i64,
    /// When true, the watcher shows a confirmation modal before
    /// starting recording on a matched calendar event. When false,
    /// recording starts silently. Default true: silent auto-start is
    /// opt-in.
    #[serde(default = "default_prompt_before_starting")]
    pub prompt_before_starting: bool,
    /// Phase 4c: when true, the activity monitor's `AudioActivityDetected`
    /// events can also trigger the auto-record prompt (if `enabled` is also
    /// true). Default **false** — opt-in for privacy reasons.
    #[serde(default)]
    pub audio_driven_enabled: bool,
}

fn default_prompt_before_starting() -> bool {
    true
}

impl Default for AutoRecordSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            min_attendees: 2,
            stop_delay_secs: 60,
            prompt_before_starting: true,
            audio_driven_enabled: false,
        }
    }
}

/// What the auto-record watcher should do this tick. Produced by [`decide`].
#[derive(Debug, Clone, PartialEq)]
pub enum AutoRecordDecision {
    /// No action this tick.
    Idle,
    /// The live meeting's linked event ended more than `stop_delay_secs`
    /// ago; stop the recording.
    AutoStop { meeting_id: String },
    /// A candidate event matched; start without prompting
    /// (`prompt_before_starting` is off).
    AutoStart(CalendarEvent),
    /// A candidate event matched; show the confirmation prompt.
    Prompt(CalendarEvent),
}

/// Read-only snapshot of every input the policy needs, so [`decide`] stays
/// pure: no signals, no clocks, no I/O.
#[derive(Debug, Clone, Copy)]
pub struct TickInput<'a> {
    pub now_ms: f64,
    pub settings: &'a AutoRecordSettings,
    pub capture_running: bool,
    /// Every calendar event the user can see (Google and local).
    pub events: &'a [CalendarEvent],
    pub meetings: &'a [Meeting],
    pub live_meeting_id: Option<&'a str>,
    pub pending: Option<&'a CalendarEvent>,
    /// Event keys the user opted out of permanently.
    pub suppressed: &'a HashSet<String>,
    /// Event keys skipped for this app session.
    pub session_skipped: &'a HashSet<String>,
    /// A start or stop is already in flight.
    pub in_flight: bool,
}

/// Decide what the watcher should do this tick.
pub fn decide(input: &TickInput<'_>) -> AutoRecordDecision {
    // Hard gates.
    if input.in_flight || !input.settings.enabled || !input.capture_running {
        return AutoRecordDecision::Idle;
    }

    // Auto-stop has priority: while a meeting is live, the only possible
    // action is stopping it.
    if let Some(live_id) = input.live_meeting_id {
        if let Some(live_meeting) = input.meetings.iter().find(|m| m.id == live_id) {
            if should_auto_stop(
                live_meeting,
                input.events,
                input.now_ms,
                input.settings.stop_delay_secs,
            ) {
                return AutoRecordDecision::AutoStop {
                    meeting_id: live_meeting.id.clone(),
                };
            }
        }
        return AutoRecordDecision::Idle;
    }

    // A prompt is already showing.
    if input.pending.is_some() {
        return AutoRecordDecision::Idle;
    }

    let candidate = input.events.iter().find(|e| {
        is_auto_start_candidate(
            e,
            input.now_ms,
            input.settings,
            input.meetings,
            input.suppressed,
            input.session_skipped,
        )
    });

    match candidate {
        None => AutoRecordDecision::Idle,
        Some(event) if input.settings.prompt_before_starting => {
            AutoRecordDecision::Prompt(event.clone())
        }
        Some(event) => AutoRecordDecision::AutoStart(event.clone()),
    }
}

/// The stable key a meeting links to an event by: the Google event id, so a
/// sync pass that mints a fresh local UUID does not re-trigger recording,
/// else the local id for events that never came from Google.
pub fn auto_record_event_key(event: &CalendarEvent) -> &str {
    event
        .google_event_id
        .as_deref()
        .unwrap_or(event.id.as_str())
}

/// Whether `event` should trigger an auto-start at `now_ms`: not opted out,
/// enough attendees, in progress, and not already recorded.
pub fn is_auto_start_candidate(
    event: &CalendarEvent,
    now_ms: f64,
    cfg: &AutoRecordSettings,
    meetings: &[Meeting],
    suppressed: &HashSet<String>,
    session_skipped: &HashSet<String>,
) -> bool {
    let key = auto_record_event_key(event);
    if suppressed.contains(key) || session_skipped.contains(key) {
        return false;
    }
    u32::try_from(event.attendees.len()).unwrap_or(u32::MAX) >= cfg.min_attendees
        && event.start_at_ms <= now_ms
        && now_ms < event.end_at_ms
        && !meetings
            .iter()
            .any(|m| m.calendar_event_id.as_deref() == Some(key))
}

/// Whether `meeting` should be auto-stopped at `now_ms`: its linked event
/// (matched by Google id, then local id) ended `stop_delay_secs` ago or more.
/// A meeting whose event no longer exists (deleted upstream) is never
/// auto-stopped.
pub fn should_auto_stop(
    meeting: &Meeting,
    events: &[CalendarEvent],
    now_ms: f64,
    stop_delay_secs: i64,
) -> bool {
    let Some(linked) = meeting.calendar_event_id.as_deref() else {
        return false;
    };
    let Some(event) = events
        .iter()
        .find(|e| e.google_event_id.as_deref() == Some(linked) || e.id == linked)
    else {
        return false;
    };
    now_ms >= event.end_at_ms + stop_delay_secs.saturating_mul(1000).to_f64_lossy()
}

#[cfg(test)]
mod tests;
