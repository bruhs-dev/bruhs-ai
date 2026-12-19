use super::*;

#[test]
fn steps_follow_chrome_and_stop_at_the_ends() {
    assert_eq!(zoom_in(1.0), 1.1);
    assert_eq!(zoom_in(1.1), 1.25);
    assert_eq!(zoom_out(1.0), 0.9);
    assert_eq!(zoom_in(3.0), 3.0);
    assert_eq!(zoom_out(0.67), 0.67);
    // Off-step values move to the neighbouring step.
    assert_eq!(zoom_in(1.2), 1.25);
    assert_eq!(zoom_out(1.2), 1.1);
}

#[test]
fn saved_zoom_is_restored_only_in_range() {
    assert_eq!(restore(Some(1.5)), 1.5);
    assert_eq!(restore(None), 1.0);
    assert_eq!(restore(Some(0.25)), 1.0);
    assert_eq!(restore(Some(f32::NAN)), 1.0);
    assert!(is_default(1.0) && !is_default(1.1));
}

#[test]
fn traffic_lights_keep_their_window_place() {
    assert_eq!(traffic_light_top(44.0, 1.0), 15.0);
    assert_eq!(traffic_light_top(44.0, 2.0), 37.0);
}
