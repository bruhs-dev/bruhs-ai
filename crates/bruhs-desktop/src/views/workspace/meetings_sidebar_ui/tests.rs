use super::coming_up_when;
use bruhs_time::Date;

#[test]
fn coming_up_says_now_then_the_time_then_the_weekday() {
    crate::clock_format::set_for_test(true);
    let day = Date::new(2026, 12, 9).expect("date");
    let at = |date: Date, h: u32, m: u32| date.and_hms(h, m, 0).expect("time");
    let now = at(day, 10, 0);
    assert_eq!(coming_up_when(at(day, 9, 30), at(day, 10, 30), now), "Now");
    assert_eq!(coming_up_when(at(day, 14, 0), at(day, 15, 0), now), "14:00");
    let tomorrow = Date::new(2026, 12, 10).expect("date");
    assert_eq!(
        coming_up_when(at(tomorrow, 9, 5), at(tomorrow, 9, 30), now),
        "Thu 09:05"
    );
}
