use super::ShortcutMode;
use std::time::Duration;
#[test]
fn dictation_taps_and_holds_match_the_shortcut_mode() {
    for (mode, before, after) in [
        (ShortcutMode::Auto, false, true),
        (ShortcutMode::Hold, true, true),
        (ShortcutMode::Toggle, false, false),
    ] {
        assert_eq!(mode.stops_on_release(Duration::from_millis(299)), before);
        assert_eq!(mode.stops_on_release(Duration::from_millis(300)), after);
    }
}
