use super::*;

#[test]
fn a_click_is_a_move_a_press_and_a_release_with_the_left_button() {
    let [moved, pressed, released] = click_events(100.0, 50.5);
    assert_eq!(moved["type"], "mouseMoved");
    assert_eq!(
        (
            pressed["type"].as_str(),
            pressed["button"].as_str(),
            pressed["clickCount"].as_u64()
        ),
        (Some("mousePressed"), Some("left"), Some(1))
    );
    assert_eq!(
        (released["x"].as_f64(), released["y"].as_f64()),
        (Some(100.0), Some(50.5))
    );
}

#[test]
fn keys_press_and_release_with_their_text_and_codes() {
    let [down, up] = key_events(&cdp_key("Enter").unwrap(), MODIFIER_SHIFT);
    assert_eq!(
        (
            down["type"].as_str(),
            down["text"].as_str(),
            down["windowsVirtualKeyCode"].as_u64(),
            down["modifiers"].as_u64()
        ),
        (Some("keyDown"), Some("\r"), Some(13), Some(8))
    );
    assert_eq!(up["type"], "keyUp");
    assert!(up.get("text").is_none());
}

#[test]
fn owner_text_inserts_and_owner_keys_follow_their_kind() {
    assert_eq!(
        owner_events(&ComputerInput::Text { text: "pw".into() }),
        vec![("Input.insertText", serde_json::json!({"text": "pw"}))]
    );
    let up = owner_events(&ComputerInput::Key {
        kind: KeyKind::Up,
        key: "a".into(),
        code: "KeyA".into(),
        modifiers: 0,
    });
    assert_eq!(up.len(), 1);
    assert_eq!(up[0].1["type"], "keyUp");
    assert!(owner_events(&ComputerInput::Back).is_empty());
}

#[test]
fn owner_drags_carry_the_held_button_on_every_move() {
    let mouse = |kind, button| {
        owner_events(&ComputerInput::Mouse {
            kind,
            x: 10.0,
            y: 20.0,
            button,
            clicks: 0,
            modifiers: MODIFIER_ALT,
        })
    };
    let [(method, moved)] = &mouse(MouseKind::Move, MouseButton::Left)[..] else {
        panic!("one move");
    };
    assert_eq!(*method, "Input.dispatchMouseEvent");
    assert_eq!(
        (
            moved["type"].as_str(),
            moved["button"].as_str(),
            moved["buttons"].as_u64(),
            moved["modifiers"].as_u64()
        ),
        (Some("mouseMoved"), Some("left"), Some(1), Some(1))
    );
    let hover = &mouse(MouseKind::Move, MouseButton::None)[0].1;
    assert_eq!(
        (hover["button"].as_str(), hover["buttons"].as_u64()),
        (Some("none"), Some(0))
    );
    let pressed = &mouse(MouseKind::Down, MouseButton::Right)[0].1;
    assert_eq!(
        (
            pressed["type"].as_str(),
            pressed["buttons"].as_u64(),
            pressed["clickCount"].as_u64()
        ),
        (Some("mousePressed"), Some(2), Some(1))
    );
    assert_eq!(
        mouse(MouseKind::Down, MouseButton::Middle)[0].1["buttons"],
        4
    );
    let released = &mouse(MouseKind::Up, MouseButton::Left)[0].1;
    assert_eq!(
        (
            released["type"].as_str(),
            released["button"].as_str(),
            released["buttons"].as_u64()
        ),
        (Some("mouseReleased"), Some("left"), Some(0))
    );
}

#[test]
fn owner_wheels_and_unmapped_keys_reach_the_page() {
    let wheel = owner_events(&ComputerInput::Wheel {
        x: 5.0,
        y: 6.0,
        dx: -1.0,
        dy: 2.0,
    });
    assert_eq!(
        wheel,
        vec![("Input.dispatchMouseEvent", wheel_event(5.0, 6.0, -1.0, 2.0))]
    );
    let down = owner_events(&ComputerInput::Key {
        kind: KeyKind::Down,
        key: "F1".into(),
        code: "F1".into(),
        modifiers: MODIFIER_SHIFT,
    });
    assert_eq!(down.len(), 1);
    let (method, down) = &down[0];
    assert_eq!(*method, "Input.dispatchKeyEvent");
    assert_eq!(
        (
            down["type"].as_str(),
            down["key"].as_str(),
            down["windowsVirtualKeyCode"].as_u64(),
            down["modifiers"].as_u64()
        ),
        (Some("rawKeyDown"), Some("F1"), Some(112), Some(8))
    );
    assert!(down.get("text").is_none());
    assert!(owner_events(&ComputerInput::Reload).is_empty());
    assert!(owner_events(&ComputerInput::Navigate {
        url: "https://a.test/".into()
    })
    .is_empty());
}
