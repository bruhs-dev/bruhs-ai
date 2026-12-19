use super::*;

fn ms(text: &str) -> i64 {
    parse_rfc3339(text).unwrap()
}

#[test]
fn weekday_mornings_skip_weekends_in_the_named_zone() {
    let times = vec!["08:00".to_owned()];
    // Friday 2026-11-13 09:00 in Los Angeles -> next is Monday 08:00 local.
    let after = ms("2026-11-13T09:00:00-08:00");
    let due = next_calendar_due(&times, &[1, 2, 3, 4, 5], "America/Los_Angeles", after).unwrap();
    assert_eq!(due, ms("2026-11-16T08:00:00-08:00"));
    // Same instant, every day -> Saturday 08:00.
    let due = next_calendar_due(&times, &[], "America/Los_Angeles", after).unwrap();
    assert_eq!(due, ms("2026-11-14T08:00:00-08:00"));
}

#[test]
fn dst_gaps_fire_after_the_jump_and_offsets_follow_the_zone() {
    // 2026-03-08 02:30 does not exist in New York; it fires at 03:30 EDT.
    let after = ms("2026-03-08T00:00:00-05:00");
    let due = next_calendar_due(&["02:30".into()], &[], "America/New_York", after).unwrap();
    assert_eq!(due, ms("2026-03-08T03:30:00-04:00"));
    // After the change, 08:00 local is UTC-4.
    let due = next_calendar_due(&["08:00".into()], &[], "America/New_York", due).unwrap();
    assert_eq!(due, ms("2026-03-08T08:00:00-04:00"));
}

#[test]
fn missed_slots_are_counted_and_bad_zones_rejected() {
    let from = ms("2026-11-09T00:00:00Z");
    let to = ms("2026-11-16T00:00:00Z");
    assert_eq!(
        missed_between(
            &["09:00".into(), "17:00".into()],
            &[1, 2, 3, 4, 5],
            "UTC",
            from,
            to
        )
        .unwrap(),
        10
    );
    assert!(next_calendar_due(&["09:00".into()], &[], "Mars/Olympus", from).is_err());
}

#[test]
fn quiet_hours_use_the_owner_zone() {
    let hours = QuietHours {
        start: "22:00".into(),
        end: "07:00".into(),
        time_zone: "Asia/Tokyo".into(),
    };
    // 14:00 UTC is 23:00 in Tokyo.
    assert!(in_quiet_hours(&hours, ms("2026-11-14T14:00:00Z")).unwrap());
    assert!(!in_quiet_hours(&hours, ms("2026-11-14T03:00:00Z")).unwrap());
}
