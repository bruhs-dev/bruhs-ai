//! CDP `Input.*` events for agent actions and the owner's live view input.
//!
//! Each function returns the params of one CDP call. Coordinates are CSS px
//! in the page view.

use bruhs_models::local_tools::*;
use serde_json::{json, Value};

pub(super) const MOUSE: &str = "Input.dispatchMouseEvent";
pub(super) const KEY: &str = "Input.dispatchKeyEvent";
pub(super) const TEXT: &str = "Input.insertText";

/// A left click: a move to the point, then a press and a release there.
pub(super) fn click_events(x: f64, y: f64) -> [Value; 3] {
    [
        mouse("mouseMoved", x, y, MouseButton::None, 0, 0, 0),
        mouse("mousePressed", x, y, MouseButton::Left, 1, 1, 0),
        mouse("mouseReleased", x, y, MouseButton::Left, 0, 1, 0),
    ]
}

/// A key down and its key up. A key with text types it; one without is a
/// raw key down, as Chrome's own input does for named keys.
pub(super) fn key_events(key: &CdpKey, modifiers: u8) -> [Value; 2] {
    let mut down = json!({
        "type": if key.text.is_some() { "keyDown" } else { "rawKeyDown" },
        "key": key.key,
        "code": key.code,
        "windowsVirtualKeyCode": key.key_code,
        "modifiers": modifiers,
    });
    if let Some(text) = &key.text {
        down["text"] = text.as_str().into();
        down["unmodifiedText"] = text.as_str().into();
    }
    let up = json!({
        "type": "keyUp",
        "key": key.key,
        "code": key.code,
        "windowsVirtualKeyCode": key.key_code,
        "modifiers": modifiers,
    });
    [down, up]
}

/// A wheel turn at a point, by `dx` and `dy` CSS px.
pub(super) fn wheel_event(x: f64, y: f64, dx: f64, dy: f64) -> Value {
    json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy})
}

/// The CDP calls for one owner input: mouse, wheel, key and text. Navigate,
/// Back and Reload are the caller's, so they give none.
pub(super) fn owner_events(input: &ComputerInput) -> Vec<(&'static str, Value)> {
    match input {
        ComputerInput::Mouse {
            kind,
            x,
            y,
            button,
            clicks,
            modifiers,
        } => {
            // Chrome reads a move without `buttons` as no button held, which
            // breaks drags; a release leaves no button held.
            let (kind, held, clicks) = match kind {
                MouseKind::Move => ("mouseMoved", held(*button), 0),
                MouseKind::Down => ("mousePressed", held(*button), (*clicks).max(1)),
                MouseKind::Up => ("mouseReleased", 0, (*clicks).max(1)),
            };
            vec![(
                MOUSE,
                mouse(kind, *x, *y, *button, held, clicks, *modifiers),
            )]
        }
        ComputerInput::Wheel { x, y, dx, dy } => vec![(MOUSE, wheel_event(*x, *y, *dx, *dy))],
        ComputerInput::Key {
            kind,
            key,
            code,
            modifiers,
        } => {
            let [down, up] = key_events(&owner_cdp_key(key, code), *modifiers);
            vec![(
                KEY,
                match kind {
                    KeyKind::Down => down,
                    KeyKind::Up => up,
                },
            )]
        }
        ComputerInput::Text { text } => vec![(TEXT, json!({"text": text}))],
        ComputerInput::Navigate { .. } | ComputerInput::Back | ComputerInput::Reload => Vec::new(),
    }
}

/// CDP's `buttons` bit for a held button: left 1, right 2, middle 4.
fn held(button: MouseButton) -> u8 {
    match button {
        MouseButton::None => 0,
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
    }
}

fn mouse(
    kind: &str,
    x: f64,
    y: f64,
    button: MouseButton,
    buttons: u8,
    clicks: u8,
    modifiers: u8,
) -> Value {
    let button = match button {
        MouseButton::None => "none",
        MouseButton::Left => "left",
        MouseButton::Middle => "middle",
        MouseButton::Right => "right",
    };
    json!({
        "type": kind,
        "x": x,
        "y": y,
        "button": button,
        "buttons": buttons,
        "clickCount": clicks,
        "modifiers": modifiers,
    })
}

#[cfg(test)]
#[path = "browser_input/tests.rs"]
mod tests;
