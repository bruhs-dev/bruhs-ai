use super::{
    calendar_week_number, format_time_range, gutter_hour_label, gutter_label_under_now_chip,
    now_chip_label, split_title_year, CalendarShortcut, DesktopCalendarMode,
};
use bruhs_time::Date;

fn date(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).expect("valid date")
}

#[test]
fn iso_week_numbers_cross_year_edges() {
    use bruhs_ui::calendar::iso_week_number;
    assert_eq!(iso_week_number(date(2026, 1, 1)), 1);
    assert_eq!(iso_week_number(date(2026, 12, 8)), 50);
    // 2026 starts on a Thursday, so it has a week 53.
    assert_eq!(iso_week_number(date(2026, 12, 31)), 53);
    assert_eq!(iso_week_number(date(2027, 1, 3)), 53);
    assert_eq!(iso_week_number(date(2027, 1, 4)), 1);
    // 2024-12-30 is a Monday in 2025's first week.
    assert_eq!(iso_week_number(date(2024, 12, 30)), 1);
    // A Sunday-first week takes its Monday's number.
    assert_eq!(calendar_week_number(date(2026, 12, 6)), 50);
    assert_eq!(calendar_week_number(date(2026, 12, 12)), 50);
}

#[test]
fn titles_split_off_their_year() {
    assert_eq!(
        split_title_year("December 2026"),
        ("December", Some("2026"))
    );
    assert_eq!(
        split_title_year("May 3 to 9, 2026"),
        ("May 3 to 9", Some("2026"))
    );
    assert_eq!(split_title_year("May 13, 2026"), ("May 13", Some("2026")));
    assert_eq!(split_title_year("Calendar"), ("Calendar", None));
}

#[test]
fn the_gutter_and_now_chip_follow_the_device_clock() {
    let now = date(2026, 12, 9).and_hms(22, 49, 0).expect("time");
    crate::clock_format::set_for_test(true);
    assert_eq!(gutter_hour_label(0), "00:00");
    assert_eq!(gutter_hour_label(22), "22:00");
    assert_eq!(now_chip_label(now), "22:49");
    crate::clock_format::set_for_test(false);
    assert_eq!(gutter_hour_label(0), "12 AM");
    assert_eq!(gutter_hour_label(12), "12 PM");
    assert_eq!(gutter_hour_label(22), "10 PM");
    assert_eq!(now_chip_label(now), "10:49");
}

#[test]
fn an_hour_label_steps_aside_only_under_the_now_chip() {
    let row = super::DESKTOP_HOUR_ROW_PX;
    // 11:02 sits on the 11 o'clock label; by 11:45 the chip has moved
    // below it.
    assert!(gutter_label_under_now_chip(11, Some(row * 11.03)));
    assert!(!gutter_label_under_now_chip(11, Some(row * 11.75)));
    assert!(!gutter_label_under_now_chip(10, Some(row * 11.03)));
    assert!(!gutter_label_under_now_chip(11, None));
}

#[test]
fn time_ranges_use_the_24_hour_clock() {
    crate::clock_format::set_for_test(true);
    let start = date(2026, 12, 8).and_hms(9, 0, 0).expect("time");
    let end = date(2026, 12, 8).and_hms(10, 30, 0).expect("time");
    assert_eq!(format_time_range(start, end), "09:00 – 10:30");
}

#[test]
fn every_calendar_command_has_a_shortcut() {
    assert_eq!(
        CalendarShortcut::from_command("calendar.view.week"),
        Some(CalendarShortcut::View(DesktopCalendarMode::Week))
    );
    assert_eq!(CalendarShortcut::from_command("task.new"), None);
    let calendar_rows: Vec<_> = bruhs_models::logic::keybindings::default_keybindings()
        .into_iter()
        .filter(|rule| rule.command.starts_with("calendar."))
        // Plan my day is an app-wide action (`PlanMyDay`), not a key
        // the Calendar page handles.
        .filter(|rule| rule.command != "calendar.planDay")
        .collect();
    assert_eq!(calendar_rows.len(), 7);
    for rule in calendar_rows {
        assert!(CalendarShortcut::from_command(&rule.command).is_some());
    }
}
