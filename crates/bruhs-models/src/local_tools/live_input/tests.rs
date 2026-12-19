use super::*;
use crate::local_tools::{
    COMPUTER_VIEWPORT, MODIFIER_ALT, MODIFIER_CTRL, MODIFIER_META, MODIFIER_SHIFT,
};

fn key(kind: KeyKind, key: &str, code: &str, modifiers: u8) -> ComputerInput {
    ComputerInput::Key {
        kind,
        key: key.into(),
        code: code.into(),
        modifiers,
    }
}

#[test]
fn keys_go_to_the_page_except_app_shortcuts_paste_and_f6() {
    assert_eq!(
        key_action("a", "KeyA", 0, true, true),
        KeyAction::Send(key(KeyKind::Down, "a", "KeyA", 0))
    );
    assert_eq!(
        key_action(".", "Period", MODIFIER_META, true, true),
        KeyAction::App
    );
    assert_eq!(
        key_action("v", "KeyV", MODIFIER_META, true, true),
        KeyAction::Paste
    );
    assert_eq!(key_action("F6", "F6", 0, true, true), KeyAction::Leave);
    assert!(matches!(
        key_action("Tab", "Tab", 0, true, true),
        KeyAction::Send(_)
    ));
    // Alt and Shift go to the page with the key.
    assert_eq!(
        key_action("a", "KeyA", MODIFIER_SHIFT | MODIFIER_ALT, false, false),
        KeyAction::Send(key(KeyKind::Up, "a", "KeyA", MODIFIER_SHIFT | MODIFIER_ALT))
    );
}

#[test]
fn the_app_modifier_and_a_paste_release_stay_with_the_app() {
    // ⌘ itself, pressed or released, never reaches the page on a Mac;
    // Ctrl elsewhere.
    assert_eq!(
        key_action("Meta", "MetaLeft", MODIFIER_META, true, true),
        KeyAction::App
    );
    assert_eq!(
        key_action("Meta", "MetaLeft", 0, true, false),
        KeyAction::App
    );
    assert_eq!(
        key_action("Control", "ControlLeft", 0, false, false),
        KeyAction::App
    );
    // Ctrl is the page's on a Mac, and ⌘ elsewhere.
    assert!(matches!(
        key_action("Control", "ControlLeft", MODIFIER_CTRL, true, true),
        KeyAction::Send(_)
    ));
    assert!(matches!(
        key_action("a", "KeyA", MODIFIER_CTRL, true, true),
        KeyAction::Send(_)
    ));
    assert_eq!(
        key_action("v", "KeyV", MODIFIER_META, true, false),
        KeyAction::App
    );
    assert_eq!(
        key_action("v", "KeyV", MODIFIER_CTRL, false, true),
        KeyAction::Paste
    );
    assert_eq!(
        key_action(".", "Period", MODIFIER_CTRL, false, true),
        KeyAction::App
    );
}

#[test]
fn a_key_released_with_the_app_modifier_held_still_reaches_the_page() {
    let mut held = HeldKeys::default();
    // Shift goes down to the page, then ⌘ (the app's), then Shift comes
    // up while ⌘ is held: its release still goes to the page.
    assert!(matches!(
        held.route("Shift", "ShiftLeft", MODIFIER_SHIFT, true, true),
        KeyAction::Send(_)
    ));
    assert_eq!(
        held.route(
            "Meta",
            "MetaLeft",
            MODIFIER_SHIFT | MODIFIER_META,
            true,
            true
        ),
        KeyAction::App
    );
    assert_eq!(
        held.route("Shift", "ShiftLeft", MODIFIER_META, true, false),
        KeyAction::Send(key(KeyKind::Up, "Shift", "ShiftLeft", MODIFIER_META))
    );
    // A release whose press never reached the page stays with the app.
    assert_eq!(
        held.route("Meta", "MetaLeft", 0, true, false),
        KeyAction::App
    );
    assert_eq!(held.route("a", "KeyA", 0, true, false), KeyAction::App);
    assert_eq!(held.route("F6", "F6", 0, true, false), KeyAction::Leave);
}

/// A release names the key as the release event does: `A` pressed with
/// Shift comes up as `a` once Shift is up first.
#[test]
fn a_release_sends_the_release_events_key() {
    let mut held = HeldKeys::default();
    assert_eq!(
        held.route("A", "KeyA", MODIFIER_SHIFT, true, true),
        KeyAction::Send(key(KeyKind::Down, "A", "KeyA", MODIFIER_SHIFT))
    );
    assert_eq!(
        held.route("a", "KeyA", 0, true, false),
        KeyAction::Send(key(KeyKind::Up, "a", "KeyA", 0))
    );
    assert!(held.release_all().is_empty());
}

#[test]
fn keys_still_held_when_the_view_loses_focus_are_released_once() {
    let mut held = HeldKeys::default();
    assert!(matches!(
        held.route("a", "KeyA", 0, true, true),
        KeyAction::Send(_)
    ));
    // A repeat doesn't hold the key twice.
    assert!(matches!(
        held.route("a", "KeyA", 0, true, true),
        KeyAction::Send(_)
    ));
    assert!(matches!(
        held.route("ArrowDown", "ArrowDown", 0, true, true),
        KeyAction::Send(_)
    ));
    assert_eq!(
        held.release_all(),
        vec![
            key(KeyKind::Up, "a", "KeyA", 0),
            key(KeyKind::Up, "ArrowDown", "ArrowDown", 0),
        ]
    );
    assert!(held.release_all().is_empty());
    assert_eq!(held.route("a", "KeyA", 0, true, false), KeyAction::App);
    // A key with no code is held by its key.
    assert!(matches!(
        held.route("Dead", "", 0, true, true),
        KeyAction::Send(_)
    ));
    assert_eq!(
        held.release_all(),
        vec![key(KeyKind::Up, "Dead", "Dead", 0)]
    );
}

#[test]
fn wheel_turns_sum_in_page_pixels_within_the_budget() {
    let v = COMPUTER_VIEWPORT;
    let first = wheel_input(None, 320.0, 240.0, (640.0, 480.0), (0.0, 120.0), v);
    assert_eq!(
        first,
        Some(ComputerInput::Wheel {
            x: 640.0,
            y: 400.0,
            dx: 0.0,
            dy: 120.0
        })
    );
    let summed = wheel_input(
        first,
        320.0,
        240.0,
        (640.0, 480.0),
        (10.0, MAX_SCROLL_PX),
        v,
    );
    assert_eq!(
        summed,
        Some(ComputerInput::Wheel {
            x: 640.0,
            y: 400.0,
            dx: 10.0,
            dy: MAX_SCROLL_PX
        })
    );
    let odd = wheel_input(None, 320.0, 240.0, (640.0, 480.0), (f64::NAN, -1e12), v);
    assert_eq!(
        odd,
        Some(ComputerInput::Wheel {
            x: 640.0,
            y: 400.0,
            dx: 0.0,
            dy: -MAX_SCROLL_PX
        })
    );
    // The letterbox band.
    assert_eq!(
        wheel_input(None, 10.0, 5.0, (640.0, 480.0), (0.0, 1.0), v),
        None
    );
}

#[test]
fn the_backoff_grows_until_a_frame_arrives() {
    let mut backoff = Backoff::default();
    // A stream that sends its state and fails: no frame, so each close
    // waits longer, up to the cap.
    let waits: Vec<u64> = (0..6).map(|_| backoff.closed()).collect();
    assert_eq!(waits, [1_000, 2_000, 4_000, 8_000, 10_000, 10_000]);
    // The first frame resets it; later frames on the socket aren't first.
    assert!(backoff.frame());
    assert!(!backoff.frame());
    assert_eq!(backoff.closed(), 1_000);
    // A new socket's first frame is first again.
    assert!(backoff.frame());
    backoff.new_socket();
    assert!(backoff.frame());
}
