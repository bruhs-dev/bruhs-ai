use super::timegrid_opening_scroll_px;

/// Web `TimeGridView`: the grid opens two hours before the current
/// hour, at 40px an hour, and never above midnight.
#[test]
fn the_time_grid_opens_two_hours_before_now_like_web() {
    assert_eq!(timegrid_opening_scroll_px(0), 0.0);
    assert_eq!(timegrid_opening_scroll_px(1), 0.0);
    assert_eq!(timegrid_opening_scroll_px(7), 200.0);
    assert_eq!(timegrid_opening_scroll_px(23), 840.0);
}
