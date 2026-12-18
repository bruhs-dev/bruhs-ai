//! Wall-clock schedules in named time zones: calendar sources, follow-up
//! deadlines and quiet hours.

use super::ReactiveError;
use bruhs_models::reactive::{parse_hhmm, QuietHours};
use bruhs_time::{Date, Span, Time, Timestamp, Zone, Zoned};

/// Occurrences counted when reporting missed slots after downtime.
const MISSED_CAP: u64 = 1_000;

pub(super) fn zone(name: &str) -> Result<Zone, ReactiveError> {
    Zone::named(name.trim()).ok_or_else(|| {
        ReactiveError::Invalid(format!(
            "“{name}” is not a known time zone. Use an IANA name such as America/Los_Angeles."
        ))
    })
}

/// The machine's own zone name, for defaults.
pub fn local_zone_name() -> String {
    bruhs_time::local_zone_name().unwrap_or_else(|| "UTC".into())
}

fn instant(zone: Zone, date: Date, minute: u16) -> Option<i64> {
    let time = Time::new(u32::from(minute / 60), u32::from(minute % 60), 0)?;
    let local = date.at(time);
    // A time skipped by a daylight-saving jump fires at the first valid instant after it.
    let resolved = zone.resolve(local).earliest().or_else(|| {
        (1..=4).find_map(|hours| {
            zone.resolve(local.checked_add(Span::hours(hours))?)
                .earliest()
        })
    })?;
    Some(resolved.as_millis())
}

fn minutes(times: &[String]) -> Result<Vec<u16>, ReactiveError> {
    let mut values = times
        .iter()
        .map(|time| {
            parse_hhmm(time)
                .ok_or_else(|| ReactiveError::Invalid(format!("“{time}” is not a HH:MM time.")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        return Err(ReactiveError::Invalid(
            "Choose at least one time of day.".into(),
        ));
    }
    Ok(values)
}

/// The first scheduled instant strictly after `after_ms`.
pub(super) fn next_calendar_due(
    times: &[String],
    weekdays: &[u8],
    time_zone: &str,
    after_ms: i64,
) -> Result<i64, ReactiveError> {
    let zone = zone(time_zone)?;
    let times = minutes(times)?;
    let start = Timestamp::from_millis(after_ms)
        .ok_or_else(|| ReactiveError::Invalid("The schedule time is outside the clock.".into()))?
        .to_zone(&zone)
        .date();
    // Every weekday occurs within eight local days, including DST transitions.
    for offset in 0..9 {
        let Some(date) = start.add_days(offset) else {
            break;
        };
        let weekday = u8::try_from(date.weekday().number_from_monday()).unwrap_or(0);
        if !weekdays.is_empty() && !weekdays.contains(&weekday) {
            continue;
        }
        if let Some(due) = times
            .iter()
            .filter_map(|minute| instant(zone, date, *minute))
            .filter(|due| *due > after_ms)
            .min()
        {
            return Ok(due);
        }
    }
    Err(ReactiveError::Invalid(
        "This calendar schedule never comes due.".into(),
    ))
}

/// Scheduled instants in `(from_ms, to_ms]`, capped for long downtime.
pub(super) fn missed_between(
    times: &[String],
    weekdays: &[u8],
    time_zone: &str,
    from_ms: i64,
    to_ms: i64,
) -> Result<u64, ReactiveError> {
    let mut count = 0;
    let mut cursor = from_ms;
    while count < MISSED_CAP {
        let due = next_calendar_due(times, weekdays, time_zone, cursor)?;
        if due > to_ms {
            break;
        }
        count += 1;
        cursor = due;
    }
    Ok(count)
}

/// Whether `now_ms` falls inside the owner's quiet hours.
pub(super) fn in_quiet_hours(hours: &QuietHours, now_ms: i64) -> Result<bool, ReactiveError> {
    let zone = zone(&hours.time_zone)?;
    let local = Timestamp::from_millis(now_ms)
        .ok_or_else(|| ReactiveError::Invalid("The clock is out of range.".into()))?
        .to_zone(&zone);
    let minute = u16::try_from(local.hour() * 60 + local.minute()).unwrap_or(0);
    hours
        .contains_minute(minute)
        .ok_or_else(|| ReactiveError::Invalid("Quiet hours use HH:MM times.".into()))
}

pub(super) fn parse_rfc3339(text: &str) -> Result<i64, ReactiveError> {
    Zoned::parse_rfc3339(text.trim())
        .map(|time| time.as_millis())
        .map_err(|_| {
            ReactiveError::Invalid(format!(
                "“{text}” is not an RFC 3339 time with an offset, such as 2026-11-20T09:00:00-08:00."
            ))
        })
}

/// Human-readable local time for prompts, e.g. `2026-11-14 08:00 PST`.
pub(super) fn describe(ms: i64, time_zone: &str) -> String {
    let Ok(zone) = zone(time_zone) else {
        return format!("{ms} ms since the Unix epoch");
    };
    Timestamp::from_millis(ms).map_or_else(
        || format!("{ms} ms since the Unix epoch"),
        |time| time.to_zone(&zone).format("%Y-%m-%d %H:%M %Z").to_string(),
    )
}

#[cfg(test)]
mod tests;
