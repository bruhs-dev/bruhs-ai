use super::Choice;
use bruhs_time::{DateTime, Time, Zone, Zoned};

fn utc(year: i32, month: u32, day: u32, hour: u32) -> Zoned {
    DateTime::new(year, month, day, hour, 0, 0)
        .unwrap()
        .assume_utc()
        .to_zone(&Zone::UTC)
}

#[test]
fn saved_snooze_choices_skip_missing_minutes_and_choose_the_next_repeated_time() {
    let zone = Zone::named("America/New_York").unwrap();
    let today = |hour| Choice::At {
        day: "today".into(),
        time: Time::new(hour, 30, 0).unwrap(),
    };
    let local = |month, day, hour| utc(2026, month, day, hour).timestamp().to_zone(&zone);
    assert_eq!(
        today(2).until_in(local(3, 8, 6)),
        Some(utc(2026, 3, 8, 7).as_millis())
    );
    for hour in [5, 6] {
        let now = local(11, 1, hour);
        let expected = now.as_millis() + 30 * 60_000;
        assert_eq!(today(1).until_in(now), Some(expected));
    }
}

#[test]
fn same_weekday_means_next_week_and_elapsed_today_is_omitted() {
    let monday = utc(2026, 11, 16, 10);
    let at = |day: &str| Choice::At {
        day: day.into(),
        time: Time::new(9, 0, 0).unwrap(),
    };
    assert_eq!(
        at("monday").until_in(monday),
        Some(utc(2026, 11, 23, 9).as_millis())
    );
    assert_eq!(at("today").until_in(monday), None);
    assert_eq!(
        Choice::After { minutes: 30 }.until_in(monday),
        Some(monday.as_millis() + 1_800_000)
    );
}
