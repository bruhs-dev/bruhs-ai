use super::*;

#[test]
fn calendar_waits_for_its_slot_then_emits_once_with_missed_slots() {
    let times = vec!["09:00".to_owned()];
    let start = 1_763_100_000_000_u64; // 2025-11-14T06:00:00Z
    let first = calendar_batch(None, start, &times, &[], "UTC").unwrap();
    assert!(first.events.is_empty());
    let cursor: CalendarCursor = decode_cursor(Some(first.cursor.clone())).unwrap();
    assert_eq!(cursor.next_due_ms, 1_763_110_800_000); // 09:00 UTC same day
                                                       // Three days later: one event, two further missed slots.
    let later = start + 3 * 86_400_000;
    let batch = calendar_batch(Some(first.cursor), later, &times, &[], "UTC").unwrap();
    assert_eq!(batch.events.len(), 1);
    assert_eq!(batch.events[0].payload["missed_slots"], 2);
    let cursor: CalendarCursor = decode_cursor(Some(batch.cursor)).unwrap();
    assert!(cursor.next_due_ms > i64::try_from(later).unwrap());
}
