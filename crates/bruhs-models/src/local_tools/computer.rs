//! A bruh's Computer: its state, the owner's requests and input, the live
//! view protocol and the key and point mapping both apps share.
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};

use super::{
    in_view, validate_navigation, within_scroll, within_type_budget, SCROLL_TOO_FAR, TOO_MUCH_TEXT,
};

/// The page view a Computer's browser renders, in CSS px.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// The headless browser's view: 1280 by 800 CSS px.
pub const COMPUTER_VIEWPORT: Viewport = Viewport {
    width: 1280,
    height: 800,
};

impl Default for Viewport {
    fn default() -> Self {
        COMPUTER_VIEWPORT
    }
}

/// Who drives a Computer's browser right now.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    #[default]
    Bruh,
    Owner,
    /// A newer service's control this app doesn't know, so the rest of its
    /// state still reads.
    #[serde(other)]
    Other,
}

/// What both apps show about a bruh's Computer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct ComputerState {
    pub agent_id: String,
    /// Present while the browser runs.
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub control: Control,
    /// The browser runs in a visible window on this computer.
    #[serde(default)]
    pub headed: bool,
    #[serde(default)]
    pub viewport: Viewport,
    #[serde(default)]
    pub error: Option<String>,
    /// This system can't run a bruh's browser (off macOS and Linux), so
    /// none ever opens here.
    #[serde(default)]
    pub unsupported: bool,
}

/// What the owner asks of a bruh's Computer.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ComputerRequest {
    Open,
    Close,
    TakeControl,
    HandBack,
    OpenWindow,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MouseKind {
    Move,
    Down,
    Up,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    #[default]
    None,
    Left,
    Middle,
    Right,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    Down,
    Up,
}

/// The owner's input into the live view while they hold control. Points are
/// in the page view's CSS px; `modifiers` holds the `MODIFIER_*` bits.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ComputerInput {
    Mouse {
        kind: MouseKind,
        x: f64,
        y: f64,
        /// The pressed button; on a move, the button held for a drag.
        #[serde(default)]
        button: MouseButton,
        #[serde(default)]
        clicks: u8,
        #[serde(default)]
        modifiers: u8,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Key {
        kind: KeyKind,
        key: String,
        #[serde(default)]
        code: String,
        #[serde(default)]
        modifiers: u8,
    },
    /// Text inserted as typed, such as a paste.
    Text {
        text: String,
    },
    Navigate {
        url: String,
    },
    Back,
    Reload,
}

/// The longest DOM key or code name owner input carries, in bytes.
const MAX_KEY_BYTES: usize = 32;
const ALL_MODIFIERS: u8 = MODIFIER_ALT | MODIFIER_CTRL | MODIFIER_META | MODIFIER_SHIFT;

/// Check owner input against the view it acts on and its budgets. Owner
/// navigation follows the agent's URL rules.
pub fn validate_input(input: &ComputerInput, viewport: Viewport) -> Result<(), &'static str> {
    match input {
        ComputerInput::Mouse {
            x, y, modifiers, ..
        } => {
            if !in_view(*x, *y, viewport) {
                return Err("Point inside the page view.");
            }
            valid_modifiers(*modifiers)
        }
        ComputerInput::Wheel { x, y, dx, dy } => {
            if !in_view(*x, *y, viewport) {
                return Err("Scroll inside the page view.");
            }
            if !within_scroll(*dx, *dy) {
                return Err(SCROLL_TOO_FAR);
            }
            Ok(())
        }
        ComputerInput::Key {
            key,
            code,
            modifiers,
            ..
        } => {
            if key.is_empty() || key.len() > MAX_KEY_BYTES || code.len() > MAX_KEY_BYTES {
                return Err("Send one key name of at most 32 bytes.");
            }
            valid_modifiers(*modifiers)
        }
        ComputerInput::Text { text } if !within_type_budget(text) => Err(TOO_MUCH_TEXT),
        ComputerInput::Navigate { url } => validate_navigation(url),
        ComputerInput::Text { .. } | ComputerInput::Back | ComputerInput::Reload => Ok(()),
    }
}

fn valid_modifiers(modifiers: u8) -> Result<(), &'static str> {
    if modifiers & !ALL_MODIFIERS == 0 {
        Ok(())
    } else {
        Err("Use only the Alt, Ctrl, Meta and Shift modifier bits.")
    }
}

/// What the server sends a live view as text frames. Frames themselves are
/// binary JPEG messages.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScreencastMessage {
    State(ComputerState),
    Error {
        error: String,
    },
    /// A newer service's message this app doesn't know; clients skip it.
    #[serde(other)]
    Other,
}

/// What a live view sends the server, besides [`FRAME_ACK`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScreencastClientMessage {
    Input { input: ComputerInput },
}

/// The bare text frame a live view sends after decoding each frame.
pub const FRAME_ACK: &str = "frame_received";

/// Unreserved path characters stay as they are; everything else is encoded.
const PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// The live view's WebSocket path for a browser session.
#[must_use]
pub fn screencast_path(session_id: &str) -> String {
    format!(
        "/api/local-tools/browser/{}/screencast",
        utf8_percent_encode(session_id, PATH_SEGMENT)
    )
}

/// The live view's WebSocket address on the API at `base`: `http` becomes
/// `ws` and `https` becomes `wss`, and a trailing slash is dropped. Both
/// apps build the address here so they never differ.
#[must_use]
pub fn screencast_url(base: &str, session_id: &str) -> String {
    let base = base.trim_end_matches('/');
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    };
    format!("{ws_base}{}", screencast_path(session_id))
}

/// CDP's modifier bits, as `Input.dispatchKeyEvent` and
/// `Input.dispatchMouseEvent` take them.
pub const MODIFIER_ALT: u8 = 1;
pub const MODIFIER_CTRL: u8 = 2;
pub const MODIFIER_META: u8 = 4;
pub const MODIFIER_SHIFT: u8 = 8;

/// The `MODIFIER_*` bits of the modifier keys held.
#[must_use]
pub fn modifier_bits(alt: bool, ctrl: bool, meta: bool, shift: bool) -> u8 {
    [
        (alt, MODIFIER_ALT),
        (ctrl, MODIFIER_CTRL),
        (meta, MODIFIER_META),
        (shift, MODIFIER_SHIFT),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .fold(0, |bits, (_, bit)| bits | bit)
}

/// The fields CDP's `Input.dispatchKeyEvent` needs for one key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdpKey {
    pub key: String,
    pub code: String,
    /// The Windows virtual key code.
    pub key_code: u32,
    /// The text a key down inserts, if any.
    pub text: Option<String>,
}

/// Map a DOM key name to CDP's key fields: the named keys in
/// [`super::AGENT_KEYS`] (and `" "` for Space), or one printable character.
#[must_use]
pub fn cdp_key(key: &str) -> Option<CdpKey> {
    let named = |key: &str, code: &str, key_code: u32, text: Option<&str>| CdpKey {
        key: key.into(),
        code: code.into(),
        key_code,
        text: text.map(Into::into),
    };
    let mapped = match key {
        "Enter" => named("Enter", "Enter", 13, Some("\r")),
        "Tab" => named("Tab", "Tab", 9, None),
        "Escape" => named("Escape", "Escape", 27, None),
        "Backspace" => named("Backspace", "Backspace", 8, None),
        "Delete" => named("Delete", "Delete", 46, None),
        "Space" | " " => named(" ", "Space", 32, Some(" ")),
        "ArrowLeft" => named("ArrowLeft", "ArrowLeft", 37, None),
        "ArrowUp" => named("ArrowUp", "ArrowUp", 38, None),
        "ArrowRight" => named("ArrowRight", "ArrowRight", 39, None),
        "ArrowDown" => named("ArrowDown", "ArrowDown", 40, None),
        "Home" => named("Home", "Home", 36, None),
        "End" => named("End", "End", 35, None),
        "PageUp" => named("PageUp", "PageUp", 33, None),
        "PageDown" => named("PageDown", "PageDown", 34, None),
        _ => return printable_key(key),
    };
    Some(mapped)
}

fn printable_key(key: &str) -> Option<CdpKey> {
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    if c.is_control() {
        return None;
    }
    let upper = c.to_ascii_uppercase();
    let (code, key_code) = if c.is_ascii_alphabetic() {
        (format!("Key{upper}"), u32::from(upper))
    } else if c.is_ascii_digit() {
        (format!("Digit{c}"), u32::from(c))
    } else {
        (String::new(), 0)
    };
    Some(CdpKey {
        key: key.into(),
        code,
        key_code,
        text: Some(key.into()),
    })
}

/// Map an owner key from the live view to CDP's key fields. Keys
/// [`cdp_key`] maps keep its fields, with the client's `code` where it has
/// none (punctuation). Any other key is forwarded as the client named it,
/// with a virtual key code for function keys, Insert and the modifiers (0
/// otherwise) and no text. Agent keys stay on [`super::AGENT_KEYS`].
#[must_use]
pub fn owner_cdp_key(key: &str, code: &str) -> CdpKey {
    if let Some(mut mapped) = cdp_key(key) {
        if mapped.code.is_empty() {
            mapped.code = code.into();
        }
        return mapped;
    }
    CdpKey {
        key: key.into(),
        code: code.into(),
        key_code: forwarded_key_code(key),
        text: None,
    }
}

/// Windows virtual key codes for owner keys [`cdp_key`] doesn't map.
fn forwarded_key_code(key: &str) -> u32 {
    if let Some(number) = key
        .strip_prefix('F')
        .and_then(|number| number.parse::<u32>().ok())
        .filter(|number| (1..=24).contains(number))
    {
        return 111 + number;
    }
    match key {
        "Insert" => 45,
        "Shift" => 16,
        "Control" => 17,
        "Alt" => 18,
        "Meta" => 91,
        "CapsLock" => 20,
        _ => 0,
    }
}

/// Where an owner key press in the live view goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRoute {
    /// Forward to the page.
    Page,
    /// Paste the clipboard into the page as text.
    Paste,
    /// Move focus out of the live view.
    Leave,
    /// Leave it to the app's own shortcuts.
    App,
}

/// F6 leaves the live view. ⌘ on a Mac, or Ctrl elsewhere, keeps a key
/// with the app, except V, which pastes. Every other key goes to the page.
#[must_use]
pub fn owner_key_route(key: &str, modifiers: u8, mac: bool) -> KeyRoute {
    if key == "F6" {
        return KeyRoute::Leave;
    }
    let app_modifier = if mac { MODIFIER_META } else { MODIFIER_CTRL };
    if modifiers & app_modifier == 0 {
        KeyRoute::Page
    } else if key.eq_ignore_ascii_case("v") {
        KeyRoute::Paste
    } else {
        KeyRoute::App
    }
}

/// Map a point in the live view element of size `shown` to the page view,
/// with the frame drawn `object-fit: contain`. Points on the letterbox bands
/// map to nothing.
#[must_use]
pub fn to_viewport(x: f64, y: f64, shown: (f64, f64), viewport: Viewport) -> Option<(f64, f64)> {
    let point = frame_point(x, y, shown, viewport)?;
    in_view(point.0, point.1, viewport).then_some(point)
}

/// Like [`to_viewport`], but a point outside the frame clamps to its
/// nearest edge, so a drag released outside the live view still ends, with
/// its mouse up, inside the page. Nothing maps while the view has no size.
#[must_use]
pub fn to_viewport_clamped(
    x: f64,
    y: f64,
    shown: (f64, f64),
    viewport: Viewport,
) -> Option<(f64, f64)> {
    let (px, py) = frame_point(x, y, shown, viewport)?;
    Some((
        px.clamp(0.0, f64::from(viewport.width)),
        py.clamp(0.0, f64::from(viewport.height)),
    ))
}

/// The page view point under (`x`, `y`) on an element of size `shown` that
/// draws the frame `object-fit: contain`, unbounded.
fn frame_point(x: f64, y: f64, shown: (f64, f64), viewport: Viewport) -> Option<(f64, f64)> {
    let (shown_width, shown_height) = shown;
    let (width, height) = (f64::from(viewport.width), f64::from(viewport.height));
    if !(shown_width > 0.0 && shown_height > 0.0 && width > 0.0 && height > 0.0)
        || !(x.is_finite() && y.is_finite())
    {
        return None;
    }
    let scale = (shown_width / width).min(shown_height / height);
    let left = (shown_width - width * scale) / 2.0;
    let top = (shown_height - height * scale) / 2.0;
    Some(((x - left) / scale, (y - top) / scale))
}

#[cfg(test)]
mod tests;
