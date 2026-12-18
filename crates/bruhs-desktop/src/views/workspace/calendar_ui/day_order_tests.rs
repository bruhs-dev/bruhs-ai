use super::{at_hour, calendar_month_days, DesktopCalendarEvent};
use bruhs_time::{Date, Span};

fn event(id: &str, title: &str, date: Date, hour: u32, all_day: bool) -> DesktopCalendarEvent {
    DesktopCalendarEvent {
        id: id.into(),
        title: title.into(),
        start_at: at_hour(date, if all_day { 0 } else { hour }),
        end_at: if all_day {
            at_hour(date + Span::days(1), 0)
        } else {
            at_hour(date, hour) + Span::minutes(30)
        },
        all_day,
        ..Default::default()
    }
}

/// PM-45: like the web, a day lists all-day events first, then by start,
/// whatever order they were saved in, and a full cell keeps the earliest.
#[test]
fn a_month_day_lists_events_all_day_first_then_by_start() {
    let date = Date::new(2026, 11, 16).unwrap();
    let events = vec![
        event("focus", "Focus block", date, 13, false),
        event("late", "Late review", date, 17, false),
        event("standup", "Standup", date, 9, false),
        event("holiday", "Holiday", date, 0, true),
        event("lunch", "Lunch", date, 12, false),
    ];
    let days = calendar_month_days(&events, &[], date);
    let ids: Vec<&str> = days[0]
        .events
        .iter()
        .map(|event| event.id.as_str())
        .collect();
    assert_eq!(ids, ["holiday", "standup", "lunch"]);
    assert_eq!(days[0].total_records, 5);
}
