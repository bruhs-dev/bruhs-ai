use super::*;

#[test]
fn arrow_keys_move_in_appkit_coordinates() {
    for (key, x, y) in [
        ("left", -10.0, 0.0),
        ("right", 10.0, 0.0),
        ("up", 0.0, 10.0),
        ("down", 0.0, -10.0),
    ] {
        assert_eq!(
            Movement::from_key(&Keystroke::parse(key).unwrap()),
            Some(Movement::By { x, y })
        );
    }
}

#[test]
fn shift_moves_faster_and_home_centers() {
    assert_eq!(
        Movement::from_key(&Keystroke::parse("shift-right").unwrap()),
        Some(Movement::By { x: 40.0, y: 0.0 })
    );
    assert_eq!(
        Movement::from_key(&Keystroke::parse("home").unwrap()),
        Some(Movement::Center)
    );
}

#[test]
fn unrelated_keys_and_system_shortcuts_do_not_move_the_dock() {
    for key in ["tab", "enter", "space", "cmd-left", "ctrl-right", "alt-up"] {
        assert_eq!(
            Movement::from_key(&Keystroke::parse(key).unwrap()),
            None,
            "{key}"
        );
    }
}

#[test]
fn movement_stays_in_visible_screen_including_negative_origins() {
    assert_eq!(bounded_axis(-2000.0, -1920.0, 1920.0, 280.0), -1920.0);
    assert_eq!(bounded_axis(100.0, -1920.0, 1920.0, 280.0), -280.0);
    assert_eq!(bounded_axis(-1000.0, -1920.0, 1920.0, 280.0), -1000.0);
    assert_eq!(bounded_axis(900.0, 25.0, 800.0, 52.0), 773.0);
}

#[test]
fn undersized_visible_area_pins_to_its_origin() {
    assert_eq!(bounded_axis(100.0, 25.0, 40.0, 52.0), 25.0);
}
