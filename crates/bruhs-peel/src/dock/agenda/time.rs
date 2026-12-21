use super::*;

pub(super) fn wall(ms: i64) -> Option<DateTime> {
    cal::wall_clock_from_instant(ms, offset)
}
pub(super) fn instant(dt: DateTime) -> i64 {
    cal::instant_from_wall_clock(dt, offset)
}

pub(super) fn instants(a: &Appointment) -> Option<(i64, i64)> {
    let (s, e) = match a.start_at_ms.zip(a.end_at_ms) {
        Some(pair) => pair,
        None => (
            instant(DateTime::parse(&a.start_at, STORED).ok()?),
            instant(DateTime::parse(&a.end_at, STORED).ok()?),
        ),
    };
    (e > s).then_some((s, e))
}
pub(super) fn times(a: &Appointment) -> Option<(DateTime, DateTime)> {
    let (s, e) = instants(a)?;
    Some((wall(s)?, wall(e)?))
}
