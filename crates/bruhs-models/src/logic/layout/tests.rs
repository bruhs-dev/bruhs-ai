use super::*;

#[test]
fn panel_width_clamps_to_viewport() {
    assert_eq!(clamp_panel_width(540.0, 1440.0), 540.0);
    assert_eq!(clamp_panel_width(100.0, 1440.0), RIGHT_PANEL_MIN_WIDTH);
    assert_eq!(clamp_panel_width(2000.0, 1440.0), 1008.0);
    // Narrow viewport: cap by the chat column floor, never below the minimum.
    assert_eq!(clamp_panel_width(600.0, 800.0), 440.0);
    assert_eq!(clamp_panel_width(600.0, 600.0), RIGHT_PANEL_MIN_WIDTH);
}

#[test]
fn a_docked_panel_gives_way_to_the_chat_column() {
    // 800px beside the 248px sidebar: the chat keeps 360, the panel 192.
    assert_eq!(docked_panel_range(800.0, 248.0), (192.0, 192.0));
    assert_eq!(docked_panel_width(540.0, 800.0, 248.0), 192.0);
    // The sidebar hidden: the panel's own clamp.
    assert_eq!(docked_panel_range(800.0, 0.0), (360.0, 440.0));
    assert_eq!(docked_panel_width(540.0, 800.0, 0.0), 440.0);
    // Wide windows keep the remembered width.
    assert_eq!(docked_panel_width(540.0, 1440.0, 248.0), 540.0);
    assert_eq!(docked_panel_range(1440.0, 248.0), (360.0, 832.0));
}
