use super::*;
use crate::local_tools::{AGENT_KEYS, MAX_SCROLL_PX, MAX_TYPE_CHARS};

#[test]
fn screencast_urls_use_the_api_origin_with_ws() {
    assert_eq!(
        screencast_url("http://127.0.0.1:3001", "s1"),
        "ws://127.0.0.1:3001/api/local-tools/browser/s1/screencast"
    );
    assert_eq!(
        screencast_url("https://api.bruhs.localhost", "s1"),
        "wss://api.bruhs.localhost/api/local-tools/browser/s1/screencast"
    );
    assert_eq!(
        screencast_url("http://127.0.0.1:3001/", "a b"),
        "ws://127.0.0.1:3001/api/local-tools/browser/a%20b/screencast"
    );
}

#[test]
fn every_agent_key_maps_to_cdp() {
    for key in AGENT_KEYS {
        let mapped = cdp_key(key).unwrap_or_else(|| panic!("{key}"));
        assert!(mapped.key_code > 0 && !mapped.code.is_empty(), "{key}");
    }
}

#[test]
fn modifier_bits_fold_the_held_keys() {
    assert_eq!(modifier_bits(false, false, false, false), 0);
    assert_eq!(
        modifier_bits(true, true, true, true),
        MODIFIER_ALT | MODIFIER_CTRL | MODIFIER_META | MODIFIER_SHIFT
    );
    assert_eq!(
        modifier_bits(false, true, false, true),
        MODIFIER_CTRL | MODIFIER_SHIFT
    );
}

#[test]
fn owner_keys_cdp_cannot_map_are_forwarded_without_text() {
    assert_eq!(
        owner_cdp_key("F1", "F1"),
        CdpKey {
            key: "F1".into(),
            code: "F1".into(),
            key_code: 112,
            text: None
        }
    );
    assert_eq!(owner_cdp_key("F12", "F12").key_code, 123);
    assert_eq!(owner_cdp_key("F13", "F13").key_code, 124);
    assert_eq!(owner_cdp_key("F24", "F24").key_code, 135);
    assert_eq!(owner_cdp_key("F25", "F25").key_code, 0);
    assert_eq!(owner_cdp_key("Insert", "Insert").key_code, 45);
    let shift = owner_cdp_key("Shift", "ShiftLeft");
    assert_eq!(
        (shift.code.as_str(), shift.key_code, shift.text),
        ("ShiftLeft", 16, None)
    );
    assert_eq!(owner_cdp_key("Meta", "MetaLeft").key_code, 91);
    assert_eq!(owner_cdp_key("Unidentified", "").key_code, 0);
    // Punctuation keeps its text and takes the client's physical code.
    let bang = owner_cdp_key("!", "Digit1");
    assert_eq!(
        (bang.code.as_str(), bang.text.as_deref()),
        ("Digit1", Some("!"))
    );
    // A key cdp_key maps keeps its own fields.
    assert_eq!(
        owner_cdp_key("Enter", "NumpadEnter"),
        cdp_key("Enter").unwrap()
    );
}

#[test]
fn state_messages_carry_the_state_fields() {
    let state = ComputerState {
        agent_id: "a".into(),
        session_id: Some("s".into()),
        url: Some("https://a.test/".into()),
        control: Control::Owner,
        ..ComputerState::default()
    };
    let message = ScreencastMessage::State(state);
    let wire = serde_json::json!({
        "type": "state",
        "agent_id": "a",
        "session_id": "s",
        "url": "https://a.test/",
        "control": "owner",
        "headed": false,
        "viewport": {"width": 1280, "height": 800},
        "error": null,
        "unsupported": false,
    });
    assert_eq!(serde_json::to_value(&message).unwrap(), wire);
    assert_eq!(
        serde_json::from_value::<ScreencastMessage>(wire).unwrap(),
        message
    );
    // An older service sends no `unsupported`: it reads as supported.
    let older = serde_json::from_value::<ComputerState>(serde_json::json!({"agent_id": "a"}));
    assert!(!older.unwrap().unsupported);
}

/// A newer service's control or message never stops a state from
/// reading: the rest of it still shows.
#[test]
fn unknown_controls_and_messages_still_read() {
    let state = serde_json::from_value::<ScreencastMessage>(serde_json::json!({
        "type": "state",
        "agent_id": "a",
        "session_id": "s",
        "control": "shared",
    }))
    .unwrap();
    let ScreencastMessage::State(state) = state else {
        panic!("not a state: {state:?}");
    };
    assert_eq!(state.control, Control::Other);
    assert_eq!(state.session_id.as_deref(), Some("s"));
    assert_eq!(
        serde_json::from_value::<ScreencastMessage>(serde_json::json!({"type": "cursor", "x": 1}))
            .unwrap(),
        ScreencastMessage::Other
    );
}

#[test]
fn owner_wheels_keys_and_modifiers_are_bounded() {
    let v = COMPUTER_VIEWPORT;
    let wheel = |x: f64, dy: f64| ComputerInput::Wheel {
        x,
        y: 10.0,
        dx: 0.0,
        dy,
    };
    assert!(validate_input(&wheel(10.0, -MAX_SCROLL_PX), v).is_ok());
    assert_eq!(
        validate_input(&wheel(-1.0, 1.0), v),
        Err("Scroll inside the page view.")
    );
    for dy in [MAX_SCROLL_PX + 1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            validate_input(&wheel(10.0, dy), v),
            Err("Scroll at most 10,000 pixels at once.")
        );
    }
    let key = |key: &str, code: &str, modifiers: u8| ComputerInput::Key {
        kind: KeyKind::Down,
        key: key.into(),
        code: code.into(),
        modifiers,
    };
    let all = MODIFIER_ALT | MODIFIER_CTRL | MODIFIER_META | MODIFIER_SHIFT;
    assert!(validate_input(&key("a", "KeyA", all), v).is_ok());
    assert!(validate_input(&key("a", "KeyA", 16), v).is_err());
    assert!(validate_input(&key("", "KeyA", 0), v).is_err());
    assert!(validate_input(&key("a", &"x".repeat(32), 0), v).is_ok());
    assert!(validate_input(&key("a", &"x".repeat(33), 0), v).is_err());
    let mouse = |modifiers: u8| ComputerInput::Mouse {
        kind: MouseKind::Down,
        x: 1.0,
        y: 1.0,
        button: MouseButton::Left,
        clicks: 1,
        modifiers,
    };
    assert!(validate_input(&mouse(MODIFIER_SHIFT), v).is_ok());
    assert!(validate_input(&mouse(0x80), v).is_err());
}

#[test]
fn computer_messages_have_stable_wire_names() {
    assert_eq!(
        serde_json::from_str::<ComputerRequest>(r#"{"action":"take_control"}"#).unwrap(),
        ComputerRequest::TakeControl
    );
    let down: ComputerInput = serde_json::from_str(
        r#"{"type":"mouse","kind":"down","x":5,"y":6,"button":"left","clicks":1}"#,
    )
    .unwrap();
    assert!(matches!(
        down,
        ComputerInput::Mouse {
            kind: MouseKind::Down,
            button: MouseButton::Left,
            clicks: 1,
            ..
        }
    ));
    assert_eq!(
        serde_json::to_value(ScreencastMessage::Error { error: "x".into() }).unwrap(),
        serde_json::json!({"type": "error", "error": "x"})
    );
    let state: ComputerState = serde_json::from_str(r#"{"agent_id":"a","future":1}"#).unwrap();
    assert_eq!(
        (state.control, state.headed, state.viewport),
        (Control::Bruh, false, COMPUTER_VIEWPORT)
    );
    assert_eq!(
        screencast_path("s 1"),
        "/api/local-tools/browser/s%201/screencast"
    );
    let back = ScreencastClientMessage::Input {
        input: ComputerInput::Back,
    };
    assert_eq!(
        serde_json::to_value(&back).unwrap(),
        serde_json::json!({"type": "input", "input": {"type": "back"}})
    );
    assert_eq!(
        serde_json::from_str::<ScreencastClientMessage>(
            r#"{"type":"input","input":{"type":"back"}}"#
        )
        .unwrap(),
        back
    );
}

#[test]
fn keys_map_to_cdp_fields() {
    let enter = cdp_key("Enter").unwrap();
    assert_eq!(
        (enter.code.as_str(), enter.key_code, enter.text.as_deref()),
        ("Enter", 13, Some("\r"))
    );
    let a = cdp_key("a").unwrap();
    assert_eq!(
        (a.code.as_str(), a.key_code, a.text.as_deref()),
        ("KeyA", 65, Some("a"))
    );
    let seven = cdp_key("7").unwrap();
    assert_eq!((seven.code.as_str(), seven.key_code), ("Digit7", 55));
    assert_eq!(cdp_key("Space").unwrap().text.as_deref(), Some(" "));
    assert_eq!(cdp_key("é").unwrap().text.as_deref(), Some("é"));
    assert!(cdp_key("").is_none() && cdp_key("NotAKey").is_none());
}

#[test]
fn owner_keys_route_app_shortcuts_paste_and_leave() {
    assert_eq!(owner_key_route("F6", 0, true), KeyRoute::Leave);
    assert_eq!(owner_key_route(".", MODIFIER_META, true), KeyRoute::App);
    assert_eq!(owner_key_route("k", MODIFIER_META, true), KeyRoute::App);
    assert_eq!(owner_key_route("v", MODIFIER_META, true), KeyRoute::Paste);
    assert_eq!(owner_key_route("V", MODIFIER_CTRL, false), KeyRoute::Paste);
    assert_eq!(owner_key_route("Tab", 0, true), KeyRoute::Page);
    assert_eq!(owner_key_route("a", MODIFIER_CTRL, true), KeyRoute::Page); // Ctrl on a Mac is the page's
    assert_eq!(owner_key_route("Escape", 0, false), KeyRoute::Page);
}

#[test]
fn live_view_points_map_into_the_page_view() {
    let v = COMPUTER_VIEWPORT;
    assert_eq!(
        to_viewport(320.0, 200.0, (640.0, 400.0), v),
        Some((640.0, 400.0))
    );
    // 640x480 letterboxes the 16:10 frame with 40px bands above and below.
    assert_eq!(to_viewport(10.0, 20.0, (640.0, 480.0), v), None);
    assert_eq!(
        to_viewport(640.0, 440.0, (640.0, 480.0), v),
        Some((1280.0, 800.0))
    );
    assert_eq!(to_viewport(1.0, 1.0, (0.0, 0.0), v), None);
}

#[test]
fn points_outside_the_frame_clamp_to_its_edges() {
    let v = COMPUTER_VIEWPORT;
    // Inside the frame both mappings agree.
    assert_eq!(
        to_viewport_clamped(320.0, 240.0, (640.0, 480.0), v),
        to_viewport(320.0, 240.0, (640.0, 480.0), v)
    );
    // Below and right of a 640x480 view: the frame's bottom right corner.
    assert_eq!(
        to_viewport_clamped(900.0, 470.0, (640.0, 480.0), v),
        Some((1280.0, 800.0))
    );
    // On the top band and left of the element: the top left corner.
    assert_eq!(
        to_viewport_clamped(-5.0, 10.0, (640.0, 480.0), v),
        Some((0.0, 0.0))
    );
    assert_eq!(to_viewport_clamped(1.0, 1.0, (0.0, 0.0), v), None);
    assert_eq!(to_viewport_clamped(f64::NAN, 1.0, (640.0, 480.0), v), None);
}

#[test]
fn owner_input_is_bounded_and_never_reaches_this_computer() {
    let v = COMPUTER_VIEWPORT;
    assert!(validate_input(
        &ComputerInput::Mouse {
            kind: MouseKind::Move,
            x: 2000.0,
            y: 1.0,
            button: MouseButton::None,
            clicks: 0,
            modifiers: 0
        },
        v
    )
    .is_err());
    assert!(validate_input(
        &ComputerInput::Text {
            text: "x".repeat(MAX_TYPE_CHARS + 1)
        },
        v
    )
    .is_err());
    assert_eq!(
        validate_input(
            &ComputerInput::Navigate {
                url: "http://127.1:3001/".into()
            },
            v
        ),
        Err(crate::crew::LOCAL_HOST_DENIAL)
    );
    assert!(validate_input(
        &ComputerInput::Navigate {
            url: "file:///etc/passwd".into()
        },
        v
    )
    .is_err());
    assert!(validate_input(
        &ComputerInput::Key {
            kind: KeyKind::Down,
            key: "x".repeat(40),
            code: String::new(),
            modifiers: 0
        },
        v
    )
    .is_err());
}
