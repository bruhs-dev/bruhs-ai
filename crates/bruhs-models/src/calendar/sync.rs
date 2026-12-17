use crate::{Calendar, CalendarEvent, GoogleCalendarSyncState};
use std::collections::HashSet;

/// The Google Calendar account that reads `calendar_id`: the listed
/// calendar's account; for an unlisted id, the further account a
/// `primary:{key}` stand-in names, else the legacy account (all an older
/// build knew).
pub fn google_account_of_calendar<'a>(
    calendars: &'a [Calendar],
    calendar_id: Option<&'a str>,
) -> &'a str {
    let Some(id) = calendar_id else {
        return crate::LEGACY_GOOGLE_ACCOUNT;
    };
    match calendars.iter().find(|c| c.id == id) {
        Some(calendar) => crate::google_account(calendar.account.as_deref()),
        None => id
            .strip_prefix("primary:")
            .unwrap_or(crate::LEGACY_GOOGLE_ACCOUNT),
    }
}

/// Where the copy of Google event `google_id` from `calendar_id` sits: the
/// same calendar's copy, else (a record saved under another calendar id of
/// the same account, such as the first sync's stand-in) the same
/// account's. Without a calendar, any copy.
pub fn google_event_position(
    list: &[CalendarEvent],
    calendars: &[Calendar],
    calendar_id: Option<&str>,
    google_id: &str,
) -> Option<usize> {
    let same_id = |e: &CalendarEvent| e.google_event_id.as_deref() == Some(google_id);
    let Some(calendar_id) = calendar_id else {
        return list.iter().position(same_id);
    };
    list.iter()
        .position(|e| same_id(e) && e.calendar_id.as_deref() == Some(calendar_id))
        .or_else(|| {
            let account = google_account_of_calendar(calendars, Some(calendar_id));
            list.iter().position(|e| {
                same_id(e)
                    && google_account_of_calendar(calendars, e.calendar_id.as_deref()) == account
            })
        })
}

/// Replace the event's copy from its calendar (or account), or add it.
pub fn upsert_google_event(
    list: &mut Vec<CalendarEvent>,
    calendars: &[Calendar],
    event: CalendarEvent,
) {
    let existing = event
        .google_event_id
        .as_deref()
        .and_then(|gid| google_event_position(list, calendars, event.calendar_id.as_deref(), gid));
    match existing {
        Some(idx) => list[idx] = event,
        None => list.push(event),
    }
}

/// Remove Google event `google_id` from `calendar_id` (falling back to the
/// same account's copies, as upsert does). A delete without a calendar (an
/// older server's) removes every copy.
pub fn delete_google_event(
    list: &mut Vec<CalendarEvent>,
    calendars: &[Calendar],
    google_id: &str,
    calendar_id: Option<&str>,
) {
    let same_id = |e: &CalendarEvent| e.google_event_id.as_deref() == Some(google_id);
    let Some(calendar_id) = calendar_id else {
        list.retain(|e| !same_id(e));
        return;
    };
    let before = list.len();
    list.retain(|e| !(same_id(e) && e.calendar_id.as_deref() == Some(calendar_id)));
    if list.len() == before {
        let account = google_account_of_calendar(calendars, Some(calendar_id));
        list.retain(|e| {
            !(same_id(e)
                && google_account_of_calendar(calendars, e.calendar_id.as_deref()) == account)
        });
    }
}

/// Merge one account's refreshed calendar list: that account's calendars
/// are replaced, the others' kept. A list without an account (an older
/// server's) replaces every calendar.
pub fn merge_google_calendars(
    current: &mut Vec<Calendar>,
    refreshed: Vec<Calendar>,
    account: Option<&str>,
) {
    match account {
        Some(account) => {
            current.retain(|c| crate::google_account(c.account.as_deref()) != account);
            current.extend(refreshed.into_iter().map(|mut c| {
                c.account.get_or_insert_with(|| account.to_owned());
                c
            }));
        }
        None => *current = refreshed,
    }
}

/// Filter before merging invitations so another account's visible copy survives.
pub fn visible_events<'a>(
    events: &'a [CalendarEvent],
    calendars: &'a [Calendar],
    accounts: &'a [GoogleCalendarSyncState],
) -> impl Iterator<Item = &'a CalendarEvent> {
    let hidden: HashSet<&str> = calendars
        .iter()
        .filter(|calendar| !calendar.sync_enabled)
        .map(|calendar| calendar.id.as_str())
        .collect();
    let paused: Vec<&str> = accounts
        .iter()
        .filter(|state| state.paused)
        .map(GoogleCalendarSyncState::account_id)
        .collect();
    events.iter().filter(move |event| {
        let id = event.calendar_id.as_deref();
        if id.is_some_and(|id| hidden.contains(id)) {
            return false;
        }
        paused.is_empty() || !paused.contains(&google_account_of_calendar(calendars, id))
    })
}
