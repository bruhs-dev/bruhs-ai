use super::{timegrid_floor_seconds, CalendarPopoverSide, CalendarRangeDraw};
use bruhs_time::Date;

#[test]
fn popovers_open_away_from_the_window_edge() {
    assert_eq!(
        CalendarPopoverSide::for_column(0, 7),
        CalendarPopoverSide::Right
    );
    assert_eq!(
        CalendarPopoverSide::for_column(3, 7),
        CalendarPopoverSide::Right
    );
    assert_eq!(
        CalendarPopoverSide::for_column(4, 7),
        CalendarPopoverSide::Left
    );
    assert_eq!(
        CalendarPopoverSide::for_column(0, 1),
        CalendarPopoverSide::Inside
    );
}

#[test]
fn drawn_ranges_snap_and_turn_around_their_press() {
    // 40px an hour: 50px is 01:15.
    assert_eq!(timegrid_floor_seconds(50.0), 75 * 60);
    let date = Date::new(2026, 12, 8).expect("date");
    let down = CalendarRangeDraw {
        date,
        anchor_seconds: 9 * 3600,
        pointer_seconds: 10 * 3600 + 30 * 60,
        side: CalendarPopoverSide::Right,
    };
    let (start, end) = down.range();
    assert_eq!((start.hour(), start.minute()), (9, 0));
    assert_eq!((end.hour(), end.minute()), (10, 30));
    let up = CalendarRangeDraw {
        pointer_seconds: 8 * 3600,
        ..down
    };
    let (start, end) = up.range();
    assert_eq!((start.hour(), end.hour()), (8, 9));
    // A press with no drag is the shortest event.
    let still = CalendarRangeDraw {
        pointer_seconds: 9 * 3600,
        ..down
    };
    let (start, end) = still.range();
    assert_eq!((end - start).num_seconds(), 15 * 60);
}
