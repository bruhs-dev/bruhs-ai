//! Wall-clock arithmetic for calendar grids and provider dates.
//!
//! Events are stored as UTC instants. Grids, availability rules and all-day
//! dates are wall-clock concepts, and a day is 23 or 25 hours long when
//! daylight saving starts or ends. These helpers convert between the two
//! through an `offset_at` function: the zone's offset east of UTC, in
//! minutes, at a UTC instant in milliseconds. The web reads it from
//! `Date.getTimezoneOffset()` (negated); native code reads it from
//! `bruhs_time::Zone::local`. Tests pass a synthetic zone, so no helper reads the host zone.

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;
/// Offsets in use stay within ±14 hours of UTC.
pub(crate) const MAX_OFFSET_MS: i64 = 14 * 60 * MINUTE_MS;

/// The wall-clock reading of `instant_ms`, expressed as milliseconds since
/// 1970-01-01T00:00 *on the wall clock* (so `div_euclid(DAY_MS)` is the
/// local date and the remainder is the local time of day).
pub fn wall_clock_ms(instant_ms: i64, offset_at: impl Fn(i64) -> i32) -> i64 {
    instant_ms.saturating_add(i64::from(offset_at(instant_ms)).saturating_mul(MINUTE_MS))
}

/// The instant whose wall clock reads `wall_ms` (see [`wall_clock_ms`]).
///
/// Matches JavaScript's `new Date(y, m, d, h, min)`: a wall time skipped by
/// a spring-forward change resolves with the offset before the change (so
/// 02:30 becomes 03:30), and a wall time repeated by a fall-back change
/// resolves to its first occurrence.
pub fn instant_from_wall_clock(wall_ms: i64, offset_at: impl Fn(i64) -> i32) -> i64 {
    let offset_ms = |instant: i64| i64::from(offset_at(instant)).saturating_mul(MINUTE_MS);
    // At most one transition is assumed within ±14 hours of the wall time.
    let before = offset_ms(wall_ms.saturating_sub(MAX_OFFSET_MS));
    let after = offset_ms(wall_ms.saturating_add(MAX_OFFSET_MS));
    let with_before = wall_ms.saturating_sub(before);
    let with_after = wall_ms.saturating_sub(after);
    let valid = |instant: i64, offset: i64| offset_ms(instant) == offset;
    match (valid(with_before, before), valid(with_after, after)) {
        (true, true) => with_before.min(with_after),
        (true, false) => with_before,
        (false, true) => with_after,
        // Skipped wall time: keep the offset in force before the change.
        (false, false) => with_before,
    }
}

/// Local midnight of the date containing `instant_ms`.
pub fn local_day_start(instant_ms: i64, offset_at: impl Fn(i64) -> i32 + Copy) -> i64 {
    let wall = wall_clock_ms(instant_ms, offset_at);
    instant_from_wall_clock(wall.div_euclid(DAY_MS) * DAY_MS, offset_at)
}

/// Wall-clock milliseconds between local midnight `day_start_ms` and
/// `instant_ms`: the position on a 24-row day grid. On a spring-forward day
/// 10:00 is still ten rows down although only nine hours have elapsed.
pub fn wall_offset_in_day(
    instant_ms: i64,
    day_start_ms: i64,
    offset_at: impl Fn(i64) -> i32 + Copy,
) -> i64 {
    wall_clock_ms(instant_ms, offset_at) - wall_clock_ms(day_start_ms, offset_at)
}

/// The instant `wall_offset_ms` of wall-clock time after local midnight
/// `day_start_ms`: the inverse of [`wall_offset_in_day`], used when a grid
/// position becomes an event time.
pub fn instant_at_wall_offset(
    day_start_ms: i64,
    wall_offset_ms: i64,
    offset_at: impl Fn(i64) -> i32 + Copy,
) -> i64 {
    instant_from_wall_clock(
        wall_clock_ms(day_start_ms, offset_at).saturating_add(wall_offset_ms),
        offset_at,
    )
}

/// Providers send an all-day event as a date (`2026-05-15`), which the sync
/// engine carries as that date's UTC midnight. Returns the local midnight
/// of the same date, which is how local all-day events are stored, so the
/// event lands on its own day in every zone.
pub fn provider_all_day_to_local(utc_midnight_ms: i64, offset_at: impl Fn(i64) -> i32) -> i64 {
    instant_from_wall_clock(utc_midnight_ms, offset_at)
}

/// Whether `ms` is a provider all-day boundary that has not been moved to
/// local midnight yet: a UTC midnight in a zone that is not on UTC then.
/// A local midnight is never a UTC midnight unless the offset is zero, so
/// normalizing twice is harmless.
pub fn is_unnormalized_provider_all_day(ms: i64, offset_at: impl Fn(i64) -> i32) -> bool {
    ms.rem_euclid(DAY_MS) == 0 && offset_at(ms) != 0
}

#[cfg(test)]
mod tests;
