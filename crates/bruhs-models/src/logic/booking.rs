//! The local booking page for a saved scheduling link, shared by web and
//! desktop: which times to offer, how a time reads, and the local event a
//! booking writes. Moved from the web crate's `booking_page.rs`.

use crate::calendar::{picker::civil_from_days, zone::wall_clock_ms};
use crate::{CalendarEvent, EpochMs, EventSource, SchedulingLink, SchedulingPreferences};

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;
/// Times a booking page offers at once.
pub const BOOKING_SLOT_COUNT: usize = 6;
/// Space after one offered time's reserved span before the next is sought.
const SLOT_SPACING_MINUTES: i64 = 15;

pub const BOOKING_EYEBROW: &str = "Bruhs scheduling";
pub const BOOKING_BACK: &str = "← Back to calendar";
pub const BOOKING_UNAVAILABLE_TITLE: &str = "Link unavailable";
pub const BOOKING_UNAVAILABLE_DETAIL: &str =
    "This local scheduling link was removed, disabled, or belongs to another workspace.";
pub const BOOKING_NO_SLOTS: &str =
    "No times are currently available inside this link’s booking window.";
pub const BOOKING_NAME_PLACEHOLDER: &str = "Your name";
/// The status while a booking is written, and when it could not be.
pub const BOOKING_PREPARING: &str = "Preparing your booking…";
pub const BOOKING_SAVING: &str = "Saving your booking…";
pub const BOOKING_NOT_SAVED: &str =
    "Booking not saved. Use the save recovery notice to retry; your draft is kept here.";
/// The event color a booking gets.
const BOOKING_COLOR: &str = "persimmon";

/// The enabled link a booking page for `slug` shows.
pub fn booking_link<'a>(
    preferences: &'a SchedulingPreferences,
    slug: &str,
) -> Option<&'a SchedulingLink> {
    preferences
        .links
        .iter()
        .find(|link| link.enabled && link.slug == slug)
}

/// The line under the link's title.
pub fn booking_duration_line(link: &SchedulingLink) -> String {
    format!(
        "{} minutes, protected by your availability and buffers",
        link.duration_minutes
    )
}

/// Up to [`BOOKING_SLOT_COUNT`] meeting times `(start, end)` in UTC ms, from
/// the link's minimum notice through its booking window. Each reserves the
/// link's buffers around the meeting inside the availability rules and
/// clear of `events`. `offset_at` gives the zone's offset per instant, so a
/// window that crosses a daylight-saving change stays right.
pub fn available_booking_slots(
    preferences: &SchedulingPreferences,
    link: &SchedulingLink,
    events: &[CalendarEvent],
    now_ms: i64,
    offset_at: impl Fn(i64) -> i32 + Copy,
) -> Vec<(i64, i64)> {
    available_booking_slots_for_intervals(
        preferences,
        link,
        events.iter().map(|e| {
            (
                EpochMs::saturating_from_f64(e.start_at_ms).as_millis(),
                EpochMs::saturating_from_f64(e.end_at_ms).as_millis(),
            )
        }),
        now_ms,
        offset_at,
    )
}

/// Offer the same times to clients that keep local and provider events
/// separately. The iterator yields occupied UTC intervals in milliseconds.
pub fn available_booking_slots_for_intervals(
    preferences: &SchedulingPreferences,
    link: &SchedulingLink,
    busy: impl Iterator<Item = (i64, i64)> + Clone,
    now_ms: i64,
    offset_at: impl Fn(i64) -> i32 + Copy,
) -> Vec<(i64, i64)> {
    let mut slots = Vec::new();
    let mut cursor = now_ms + i64::from(link.minimum_notice_hours) * 60 * MINUTE_MS;
    let through = now_ms + i64::from(link.booking_window_days.max(1)) * DAY_MS;
    let reserved_minutes = link
        .buffer_before_minutes
        .saturating_add(link.duration_minutes)
        .saturating_add(link.buffer_after_minutes);
    while slots.len() < BOOKING_SLOT_COUNT {
        let Some((reserved_start, reserved_end)) = preferences.first_slot_between_busy_intervals(
            busy.clone(),
            cursor,
            through,
            reserved_minutes,
            offset_at,
        ) else {
            break;
        };
        let meeting_start = reserved_start + i64::from(link.buffer_before_minutes) * MINUTE_MS;
        let meeting_end = meeting_start + i64::from(link.duration_minutes) * MINUTE_MS;
        slots.push((meeting_start, meeting_end));
        cursor = reserved_end + SLOT_SPACING_MINUTES * MINUTE_MS;
    }
    slots
}

/// A time as the page shows it, such as `Nov 17, 9:15 AM`, in the zone
/// `offset_at` describes.
pub fn booking_slot_label(instant_ms: i64, offset_at: impl Fn(i64) -> i32) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let wall = wall_clock_ms(instant_ms, offset_at);
    let (_, month, day) = civil_from_days(wall.div_euclid(DAY_MS));
    let minute_of_day = wall.rem_euclid(DAY_MS) / MINUTE_MS;
    let (hour, minute) = (minute_of_day / 60, minute_of_day % 60);
    let period = if hour >= 12 { "PM" } else { "AM" };
    let display_hour = match hour % 12 {
        0 => 12,
        value => value,
    };
    let month_name = usize::try_from(month.saturating_sub(1))
        .ok()
        .and_then(|index| MONTHS.get(index))
        .copied()
        .unwrap_or("Jan");
    format!("{month_name} {day}, {display_hour}:{minute:02} {period}")
}

/// The local event booking `slot` writes, widened by the link's buffers so
/// the calendar keeps them free. `guest_name` joins the title when given.
pub fn booking_event(
    link: &SchedulingLink,
    guest_name: &str,
    slot: (i64, i64),
    id: String,
    now_ms: i64,
) -> CalendarEvent {
    let (start, end) = slot;
    let guest_name = guest_name.trim();
    CalendarEvent {
        id,
        title: if guest_name.is_empty() {
            link.title.clone()
        } else {
            format!("{}, {guest_name}", link.title)
        },
        start_at_ms: EpochMs::saturating_from_i64(
            start - i64::from(link.buffer_before_minutes) * MINUTE_MS,
        )
        .as_f64(),
        end_at_ms: EpochMs::saturating_from_i64(
            end + i64::from(link.buffer_after_minutes) * MINUTE_MS,
        )
        .as_f64(),
        all_day: false,
        color: Some(BOOKING_COLOR.to_string()),
        notes: Some(format!(
            "Booked locally via #/book/{}; meeting time {start} to {end}",
            link.slug
        )),
        created_at: now_ms,
        updated_at: now_ms,
        source: EventSource::Local,
        google_event_id: None,
        calendar_id: None,
        attendees: Vec::new(),
        organizer: None,
        location: None,
        conferencing: None,
        recurring_event_id: None,
        html_link: None,
    }
}

/// The status after a booking is saved.
pub fn booking_confirmation(label: &str) -> String {
    format!("Booked for {label}. It is saved on your calendar.")
}

#[cfg(test)]
mod tests;
