use super::*;

#[test]
fn no_overlap_each_in_lane_zero() {
    let events = [(0, 60), (60, 120), (120, 180)];
    let layout = assign_lanes(&events);
    assert_eq!(layout.lanes, 1);
    assert!(layout.placements.iter().all(|p| p.lane == 0));
}

#[test]
fn full_overlap_grows_lanes() {
    let events = [(0, 100), (10, 90), (20, 80)];
    let layout = assign_lanes(&events);
    assert_eq!(layout.lanes, 3);
}

#[test]
fn day_lanes_reflect_max_concurrency() {
    // First two events overlap (lanes=2), third is isolated. The whole
    // day uses 2 lanes so columns align across the day.
    let events = [(0, 60), (30, 90), (200, 260)];
    let layout = assign_lanes(&events);
    assert_eq!(layout.lanes, 2);
}

#[test]
fn snap_rounds_to_nearest_grid_line() {
    // 27 minutes from start -> 30
    assert_eq!(snap_minutes_from_offset(18.0, 40.0, 15), 30);
    // 7 minutes -> 0 (rounds down)
    assert_eq!(snap_minutes_from_offset(4.7, 40.0, 15), 0);
    // 8 minutes -> 15 (rounds up)
    assert_eq!(snap_minutes_from_offset(5.4, 40.0, 15), 15);
}

#[test]
fn snap_clamps_negative_to_zero() {
    assert_eq!(snap_minutes_from_offset(-100.0, 40.0, 15), 0);
}
