//! Local event records, civil dates and wall-clock conversions shared by desktop renderers.
pub mod schedule;
pub use bruhs_time::{Date, DateTime, Span};
use bruhs_time::{Time, Zoned};
use serde::{Deserialize, Serialize};

pub fn now() -> DateTime {
    Zoned::now().datetime()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PersistedCalendarEvent {
    pub id: String,
    pub title: String,
    /// The wall-clock start in the zone at save time. Older builds stored
    /// only these floating times; they still read them.
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub color: Option<String>,
    pub notes: Option<String>,
    /// The UTC instants, as the web stores them. Missing in files written
    /// before CAL-13; such times are read in the current zone once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_at_ms: Option<i64>,
}

pub const EVENT_COLOR_OPTIONS: &[(&str, &str)] = &[
    ("persimmon", "Persimmon"),
    ("blueberry", "Blueberry"),
    ("pandan", "Pandan"),
    ("lychee", "Lychee"),
    ("durian", "Durian"),
    ("mangosteen", "Mangosteen"),
    ("dragonfruit", "Dragonfruit"),
];

pub const DESKTOP_DATETIME_INPUT_FORMAT: &str = "%Y-%m-%dT%H:%M";

pub fn shift_month(anchor: Date, delta_months: i32) -> Date {
    let month0 = i32::try_from(anchor.month() - 1).unwrap_or(0);
    let zero_based = anchor.year() * 12 + month0 + delta_months;
    let year = zero_based.div_euclid(12);
    let month = zero_based.rem_euclid(12).unsigned_abs() + 1;
    let day = anchor
        .day()
        .min(bruhs_models::time::days_in_month(year, month).unwrap_or(28));
    Date::new(year, month, day).unwrap_or(anchor)
}

pub fn week_start(anchor: Date) -> Date {
    anchor - Span::days(i64::from(anchor.weekday().num_days_from_sunday()))
}

/// The ISO 8601 week number of `date`.
pub fn iso_week_number(date: Date) -> u32 {
    let week = (date.ordinal() + 10 - date.weekday().number_from_monday()) / 7;
    if week < 1 {
        iso_weeks_in_year(date.year() - 1)
    } else if week > iso_weeks_in_year(date.year()) {
        1
    } else {
        week
    }
}

fn iso_weeks_in_year(year: i32) -> u32 {
    let Some(first) = Date::new(year, 1, 1) else {
        return 52;
    };
    match first.weekday().number_from_monday() {
        4 => 53,
        3 if first.is_leap_year() => 53,
        _ => 52,
    }
}

/// The number shown for a Sunday-first week: the ISO week of its Monday.
pub fn calendar_week_number(anchor: Date) -> u32 {
    iso_week_number(week_start(anchor) + Span::days(1))
}

pub fn month_grid_start(anchor: Date) -> Date {
    let first = Date::new(anchor.year(), anchor.month(), 1).unwrap_or(anchor);
    first - Span::days(i64::from(first.weekday().num_days_from_sunday()))
}

pub fn at_hour(date: Date, hour: u32) -> DateTime {
    date.and_hms(hour, 0, 0)
        .or_else(|| date.and_hms(0, 0, 0))
        .expect("midnight is valid for a Date")
}

pub fn default_event_start(now: DateTime) -> DateTime {
    let mut minutes = now.hour() * 60 + now.minute();
    if now.second() > 0 || now.nanosecond() > 0 {
        minutes += 1;
    }
    let rounded = minutes.div_ceil(30) * 30;
    let date = if rounded >= 24 * 60 {
        now.date() + Span::days(1)
    } else {
        now.date()
    };
    let minutes_in_day = rounded % (24 * 60);
    let hour = minutes_in_day / 60;
    let minute = minutes_in_day % 60;
    let time = Time::new(hour, minute, 0).unwrap_or(Time::MIDNIGHT);
    date.at(time)
}

pub fn format_event_form_datetime(value: DateTime) -> String {
    value.format(DESKTOP_DATETIME_INPUT_FORMAT).to_string()
}

pub fn parse_event_form_datetime(value: &str) -> Option<DateTime> {
    DateTime::parse(value.trim(), DESKTOP_DATETIME_INPUT_FORMAT).ok()
}

pub fn normalize_event_form_times(
    start_at: DateTime,
    end_at: DateTime,
    all_day: bool,
) -> (DateTime, DateTime) {
    if all_day {
        let midnight = at_hour(start_at.date(), 0);
        (midnight, midnight + Span::days(1))
    } else if end_at <= start_at {
        (start_at, start_at + Span::hours(1))
    } else {
        (start_at, end_at)
    }
}

/// The wall clock of a UTC instant in the zone `offset_at` describes
/// (minutes east of UTC at an instant; see `bruhs_models::calendar::zone`).
pub fn wall_clock_from_instant(
    instant_ms: i64,
    offset_at: impl Fn(i64) -> i32,
) -> Option<DateTime> {
    let wall = bruhs_models::calendar::zone::wall_clock_ms(instant_ms, offset_at);
    bruhs_time::Timestamp::from_millis(wall).map(|at| at.datetime())
}

/// The instant a wall-clock time names, as the web's `new Date(y, m, d, h,
/// min)` reads it: a time skipped by spring forward moves past the gap, and
/// a time repeated by fall back is its first occurrence.
pub fn instant_from_wall_clock(wall: DateTime, offset_at: impl Fn(i64) -> i32 + Copy) -> i64 {
    bruhs_models::calendar::zone::instant_from_wall_clock(wall.assume_utc().as_millis(), offset_at)
}

/// The machine zone's offset east of UTC, in minutes, at the UTC instant
/// `ms`: the `offset_at` the shared `bruhs_models::calendar::zone` helpers
/// take, read per instant so a daylight-saving change is honored.
pub fn local_offset_minutes_east(ms: i64) -> i32 {
    bruhs_time::Timestamp::from_millis(ms).map_or(0, |at| at.to_local().offset().seconds() / 60)
}
