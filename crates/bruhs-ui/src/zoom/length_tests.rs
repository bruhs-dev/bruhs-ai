use super::*;

#[test]
fn design_lengths_scale_and_measurements_do_not() {
    assert_eq!(px(10.0), gpui::px(10.0));
    ZOOM.with(|cell| cell.set(2.0));
    assert_eq!(px(10.0), gpui::px(20.0));
    assert_eq!(window_px(10.0), gpui::px(10.0));
    assert_eq!(css_px(gpui::px(1280.0)), 640.0);
    ZOOM.with(|cell| cell.set(DEFAULT));
}
