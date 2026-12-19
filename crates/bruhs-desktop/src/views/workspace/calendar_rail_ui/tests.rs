use super::CalendarTaskDrop;
use bruhs_time::Date;

#[test]
fn a_dropped_task_keeps_its_estimate_inside_the_day() {
    let date = Date::new(2026, 12, 8).expect("date");
    let drop = CalendarTaskDrop {
        date,
        start_seconds: 14 * 3600 + 15 * 60,
        minutes: 45,
    };
    let (start, end) = drop.range();
    assert_eq!((start.hour(), start.minute()), (14, 15));
    assert_eq!((end.hour(), end.minute()), (15, 0));
    let late = CalendarTaskDrop {
        start_seconds: 23 * 3600 + 30 * 60,
        minutes: 90,
        ..drop
    };
    let (start, end) = late.range();
    assert_eq!((start.hour(), start.minute()), (22, 30));
    assert_eq!(
        end,
        Date::new(2026, 12, 9)
            .expect("date")
            .and_hms(0, 0, 0)
            .expect("midnight")
    );
}
