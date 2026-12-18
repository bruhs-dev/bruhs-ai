#[cfg(debug_assertions)]
use super::smoke::{
    desktop_window_smoke_value_enabled, DESKTOP_WINDOW_SMOKE_DONE, DESKTOP_WINDOW_SMOKE_ENV,
    DESKTOP_WINDOW_SMOKE_READY,
};
use super::{DESKTOP_GLOBAL_SHORTCUTS, JUMP_THREAD_FIRST_INDEX};

#[cfg(debug_assertions)]
#[test]
fn window_size_hook_reads_points_and_keeps_the_minimum() {
    use gpui::{px, size};
    assert_eq!(
        super::smoke::parse_window_size("1280x800"),
        Some(size(px(1280.0), px(800.0)))
    );
    assert_eq!(
        super::smoke::parse_window_size(" 1440 x 900 "),
        Some(size(px(1440.0), px(900.0)))
    );
    for bad in ["", "1280", "320x200", "wide x tall", "NaNx800"] {
        assert_eq!(super::smoke::parse_window_size(bad), None, "{bad}");
    }
}

#[test]
fn desktop_global_shortcuts_should_match_web_shell_reference() {
    assert_eq!(
        DESKTOP_GLOBAL_SHORTCUTS,
        [
            "cmd-shift-t",
            "cmd-b",
            "cmd-k",
            "/",
            "c",
            "escape",
            "cmd-shift-p",
            "cmd-shift-s",
            "cmd-shift-c",
            "cmd-d",
            "cmd-alt-b",
            "cmd-w",
            "cmd-shift-m",
            "cmd-n",
            "cmd-shift-o",
            "cmd-shift-n",
            "cmd-shift-[",
            "cmd-shift-]",
            "cmd-/",
            "cmd-p",
            "cmd-j",
            "cmd-shift-j",
            "cmd-shift-f",
            "cmd-shift-space",
            "cmd-shift-y",
            "cmd-shift-k",
            "cmd-shift-i",
            "cmd-shift-g",
            "cmd-shift-x",
            "cmd-shift-e",
            "cmd-shift-l",
            "cmd-1",
            "cmd-2",
            "cmd-3",
            "cmd-4",
            "cmd-5",
            "cmd-6",
            "cmd-7",
            "cmd-8",
            "cmd-9",
        ]
    );
    assert_eq!(DESKTOP_GLOBAL_SHORTCUTS[JUMP_THREAD_FIRST_INDEX], "cmd-1");
    assert_eq!(
        DESKTOP_GLOBAL_SHORTCUTS[JUMP_THREAD_FIRST_INDEX..].len(),
        9,
        "⌘1–⌘9 jump bindings"
    );
}

#[test]
#[cfg(debug_assertions)]
fn desktop_window_smoke_env_should_be_opt_in() {
    assert_eq!(DESKTOP_WINDOW_SMOKE_ENV, "BRUHS_DESKTOP_WINDOW_SMOKE");
    assert_eq!(
        DESKTOP_WINDOW_SMOKE_READY,
        "BRUHS_DESKTOP_WINDOW_SMOKE ready"
    );
    assert_eq!(DESKTOP_WINDOW_SMOKE_DONE, "BRUHS_DESKTOP_WINDOW_SMOKE done");

    assert!(!desktop_window_smoke_value_enabled(""));
    assert!(!desktop_window_smoke_value_enabled("  "));
    assert!(!desktop_window_smoke_value_enabled("0"));
    assert!(!desktop_window_smoke_value_enabled("false"));
    assert!(desktop_window_smoke_value_enabled("1"));
    assert!(desktop_window_smoke_value_enabled("true"));
}
