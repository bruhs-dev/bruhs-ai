use super::*;

#[test]
fn booking_slots_include_notice_and_reserve_buffers() {
    let mut preferences = SchedulingPreferences::default();
    preferences.availability[0].weekdays = (0..=6).collect();
    let mut link = SchedulingLink::new("Review", 30);
    link.minimum_notice_hours = 4;
    link.buffer_before_minutes = 15;
    link.buffer_after_minutes = 15;
    let monday = 4 * DAY_MS;
    let slots =
        available_booking_slots(&preferences, &link, &[], monday + 4 * 60 * MINUTE_MS, |_| 0);
    assert_eq!(slots[0].0, monday + 9 * 60 * MINUTE_MS + 15 * MINUTE_MS);
    assert_eq!(slots[0].1 - slots[0].0, 30 * MINUTE_MS);
    assert!(slots.len() <= BOOKING_SLOT_COUNT);
}

#[test]
fn labels_read_in_the_zone_and_dates_follow_the_calendar() {
    // 2026-11-17 14:15 UTC.
    let instant = 1_794_924_900_000;
    assert_eq!(booking_slot_label(instant, |_| 0), "Nov 17, 2:15 PM");
    assert_eq!(booking_slot_label(instant, |_| -8 * 60), "Nov 17, 6:15 AM");
    assert_eq!(booking_slot_label(instant, |_| 10 * 60), "Nov 18, 12:15 AM");
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
}

#[test]
fn a_booking_writes_a_local_event_with_buffers_and_the_guest() {
    let mut preferences = SchedulingPreferences::default();
    let mut link = SchedulingLink::new("Review", 30);
    link.buffer_before_minutes = 10;
    link.buffer_after_minutes = 5;
    preferences.links.push(link.clone());
    assert_eq!(
        booking_link(&preferences, &link.slug).map(|found| found.id.as_str()),
        Some(link.id.as_str())
    );
    let event = booking_event(
        &link,
        "  Ada ",
        (60 * MINUTE_MS, 90 * MINUTE_MS),
        "e".into(),
        7,
    );
    assert_eq!(event.title, "Review, Ada");
    assert_eq!(event.start_at_ms, f64::from(50 * 60_000_i32));
    assert_eq!(event.end_at_ms, f64::from(95 * 60_000_i32));
    assert_eq!(event.source, EventSource::Local);
    assert_eq!(
        booking_event(&link, " ", (0, 0), "f".into(), 0).title,
        "Review"
    );
    link.enabled = false;
    preferences.links[0].enabled = false;
    assert!(booking_link(&preferences, &link.slug).is_none());
    assert_eq!(
        booking_confirmation("Nov 17, 2:15 PM"),
        "Booked for Nov 17, 2:15 PM. It is saved on your calendar."
    );
}
