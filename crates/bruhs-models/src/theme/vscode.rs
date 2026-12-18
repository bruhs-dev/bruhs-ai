//! Reading a VS Code color theme as a Bruhs theme.
//!
//! Each pairing below takes a workbench color whose documented meaning
//! (VS Code's Theme Color reference) matches a Bruhs role, and says why.
//! A color with alpha is painted over the surface it is drawn on, as VS Code
//! does. Roles VS Code has no color for are derived ([`super::derive()`]).
//! Syntax colors (`tokenColors`) are not read.

use super::color::{over, Rgb};
use super::{derive, document, Mode, Ramps, Role, Theme, Tokens};
use std::collections::BTreeMap;

/// One workbench color, or several in order, for a role.
#[derive(Clone, Copy, Debug)]
pub struct Pairing {
    pub role: Role,
    /// VS Code keys, first set wins.
    pub keys: &'static [&'static str],
    /// The surface the color is drawn on, for transparency.
    pub over: Role,
    /// Why the documented meaning fits the role.
    pub reason: &'static str,
}

const fn pair(
    role: Role,
    keys: &'static [&'static str],
    over: Role,
    reason: &'static str,
) -> Pairing {
    Pairing {
        role,
        keys,
        over,
        reason,
    }
}

/// The canvas: “Editor background color.” The editor is where VS Code's
/// content sits, as Bruhs content sits on its canvas. Required.
pub const CANVAS_KEY: &str = "editor.background";

/// Every pairing after the canvas, parents before what is drawn on them.
pub const PAIRINGS: &[Pairing] = &[
    pair(
        Role::Surface,
        &["panel.background"],
        Role::Canvas,
        "“Panel background color.” VS Code's panel holds views beside the editor, as a Bruhs panel sits beside the content.",
    ),
    pair(
        Role::Sidebar,
        &["sideBar.background"],
        Role::Canvas,
        "“Side Bar background color.” The same surface in both apps.",
    ),
    pair(
        Role::SurfaceCard,
        &["editorWidget.background"],
        Role::Canvas,
        "“Background color of editor widgets, such as Find/Replace.” A widget raised over the editor, as a card is raised over the canvas.",
    ),
    pair(
        Role::SurfaceRaised,
        &["button.secondaryBackground"],
        Role::Canvas,
        "“Secondary button background color.” The raised fill of a quiet control.",
    ),
    pair(
        Role::SurfaceStrong,
        &["button.secondaryHoverBackground"],
        Role::Canvas,
        "“Secondary button background color when hovering.” The strong hover step above it.",
    ),
    pair(
        Role::SurfaceFloating,
        &["menu.background", "quickInput.background"],
        Role::Canvas,
        "“Background color of menu items” and the quick input, “the container for views like the color theme picker”: panels that float over the window.",
    ),
    pair(
        Role::Ring,
        &["contrastBorder"],
        Role::Canvas,
        "“An extra border around elements to separate them from others for greater contrast.” The ink Bruhs outlines surfaces with.",
    ),
    pair(
        Role::Text,
        &["foreground", "editor.foreground"],
        Role::Canvas,
        "“Overall foreground color”, else “Editor default foreground color”: Bruhs's primary text is app wide.",
    ),
    pair(
        Role::TextSecondary,
        &["descriptionForeground"],
        Role::Canvas,
        "“Foreground color for description text providing additional information, for example for a label.” Secondary text in Bruhs.",
    ),
    pair(
        Role::TextFaint,
        &["disabledForeground"],
        Role::Canvas,
        "“Overall foreground for disabled elements.” Faint ink is for marks that are not read.",
    ),
    pair(
        Role::Accent,
        &["focusBorder", "textLink.foreground"],
        Role::Canvas,
        "“Overall border color for focused elements”, else “Foreground color for links in text”: Bruhs's accent draws focus rings and links.",
    ),
    pair(
        Role::AccentFill,
        &["button.background"],
        Role::Canvas,
        "“Button background color.” The fill of primary controls.",
    ),
    pair(
        Role::SidebarLabel,
        &["sideBarSectionHeader.foreground"],
        Role::Sidebar,
        "“Side Bar section header foreground color.” Section labels in the sidebar.",
    ),
    pair(
        Role::SidebarSelection,
        &["list.activeSelectionBackground"],
        Role::Sidebar,
        "“List/Tree background color for the selected item when the list/tree is active.” The chosen sidebar row.",
    ),
    pair(
        Role::Field,
        &["input.background"],
        Role::Canvas,
        "“Input box background.” Text field fill.",
    ),
    pair(
        Role::FieldPlaceholder,
        &["input.placeholderForeground"],
        Role::Field,
        "“Input box foreground color for placeholder text.”",
    ),
    pair(
        Role::ChatBubble,
        &["chat.requestBubbleBackground", "chat.requestBackground"],
        Role::Canvas,
        "“Background color of the chat request bubble”, else “The background color of a chat request”: your own messages.",
    ),
    pair(
        Role::Code,
        &["textCodeBlock.background"],
        Role::Canvas,
        "“Background color for code blocks in text.”",
    ),
    pair(
        Role::CodeText,
        &["editor.foreground"],
        Role::Code,
        "“Editor default foreground color.” Code is editor text.",
    ),
    pair(
        Role::Terminal,
        &["terminal.background"],
        Role::Canvas,
        "“The background of the Integrated Terminal's viewport.”",
    ),
    pair(
        Role::TerminalText,
        &["terminal.foreground"],
        Role::Terminal,
        "“The default foreground color of the Integrated Terminal.”",
    ),
    pair(
        Role::TerminalCursor,
        &["terminalCursor.foreground"],
        Role::Terminal,
        "“The foreground color of the terminal cursor.”",
    ),
    pair(
        Role::TerminalSelection,
        &["terminal.selectionBackground"],
        Role::Terminal,
        "“The selection background color of the terminal.”",
    ),
    pair(
        Role::TerminalScrollbar,
        &["scrollbarSlider.background"],
        Role::Terminal,
        "“Scrollbar slider background color.”",
    ),
    pair(
        Role::TerminalScrollbarHover,
        &["scrollbarSlider.hoverBackground"],
        Role::Terminal,
        "“Scrollbar slider background color when hovering.”",
    ),
];

/// A VS Code color, in one of the four forms VS Code's Theme Color reference
/// accepts (“Color formats”): `#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA`.
/// VS Code reads nothing else, so neither does the importer.
#[must_use]
pub fn source_color(value: &str) -> Option<(Rgb, f64)> {
    let hex = value.trim().strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let size = if hex.len() <= 4 { 1 } else { 2 };
    let mut bytes = [255u8; 4];
    for (i, chunk) in hex.as_bytes().chunks(size).enumerate() {
        let v = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
        bytes[i] = if size == 1 { v * 17 } else { v };
    }
    Some((Rgb::from_rgba8(bytes), f64::from(bytes[3]) / 255.))
}

/// A theme name for the picker, cut to the name limit.
///
/// A name written as a slug (no spaces, words joined by `-`, `_` or `.`, as
/// in file names like `one-dark-pro`) reads as its words, each capitalized.
/// Any other name is the author's own spelling and is kept as written.
#[must_use]
pub fn display_name(raw: &str) -> String {
    let raw = raw.trim();
    let separators = ['-', '_', '.'];
    let name = if raw.contains(char::is_whitespace) || !raw.contains(separators) {
        raw.to_owned()
    } else {
        raw.split(separators)
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                chars.next().map_or_else(String::new, |first| {
                    format!("{}{}", first.to_uppercase(), chars.as_str())
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut len = 0;
    name.chars()
        .take_while(|ch| {
            len += ch.len_utf16();
            len <= document::MAX_NAME
        })
        .collect()
}

/// The mode a VS Code theme's `type` names, or the canvas's own.
#[must_use]
pub fn mode(kind: &str, canvas: Rgb) -> Mode {
    match kind.to_ascii_lowercase().as_str() {
        "light" | "hc-light" => Mode::Light,
        "dark" | "hc-black" => Mode::Dark,
        _ if canvas.dark() => Mode::Dark,
        _ => Mode::Light,
    }
}

/// One mode's tokens from workbench colors.
///
/// # Errors
///
/// When the theme has no usable `editor.background`.
pub fn tokens<'a>(
    kind: &str,
    color: impl Fn(&str) -> Option<&'a str>,
    reference: impl Fn(Mode) -> Ramps,
) -> Result<(Mode, Tokens), String> {
    let source = |keys: &[&str]| keys.iter().find_map(|key| source_color(color(key)?));
    let (canvas, _) =
        source(&[CANVAS_KEY]).ok_or("A VS Code theme needs an editor.background color.")?;
    let canvas = canvas.rounded();
    let mode = mode(kind, canvas);
    let reference = reference(mode);
    let mut given = Tokens::from([(Role::Canvas, canvas.css())]);
    let mut painted: BTreeMap<Role, Rgb> = BTreeMap::from([(Role::Canvas, canvas)]);
    for pairing in PAIRINGS {
        let Some((rgb, alpha)) = source(pairing.keys) else {
            continue;
        };
        let under = match painted.get(&pairing.over) {
            Some(under) => *under,
            None => derive::derive(mode, &given, &reference)
                .get(&pairing.over)
                .and_then(|literal| over(canvas, literal))
                .unwrap_or(canvas),
        };
        let shown = under.mix(rgb, alpha).rounded();
        painted.insert(pairing.role, shown);
        given.insert(pairing.role, shown.css());
    }
    Ok((mode, derive::derive(mode, &given, &reference)))
}

/// A VS Code color theme file as a Bruhs theme, unvalidated.
///
/// # Errors
///
/// When the theme has no usable `editor.background`.
pub fn convert(
    value: &serde_json::Value,
    reference: impl Fn(Mode) -> Ramps,
) -> Result<Theme, String> {
    let name = ["displayName", "name"]
        .iter()
        .filter_map(|key| value[*key].as_str())
        .map(display_name)
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    from_workbench(
        name,
        value["type"].as_str().unwrap_or_default(),
        |key| value["colors"][key].as_str(),
        reference,
    )
}

/// The name of a theme whose file names none. A theme needs a name to show
/// in the picker, and this one says where it came from; the importer renames
/// it after its file when it would collide with one already there.
pub const UNNAMED: &str = "VS Code theme";

/// Added to the ID of a theme whose name slug is a built-in ID
/// ([`document::reserved`]), so a VS Code theme named “Dark” gets a valid ID
/// apart from the appearance choice. The ID stays the same each time the
/// same theme is imported, and selections save it, so the suffix must not
/// change.
pub const RESERVED_ID_SUFFIX: &str = "-vscode";

/// A Bruhs theme from a name, a VS Code `type` and its workbench colors.
///
/// # Errors
///
/// When the theme has no usable `editor.background`.
pub fn from_workbench<'a>(
    name: String,
    kind: &str,
    color: impl Fn(&str) -> Option<&'a str>,
    reference: impl Fn(Mode) -> Ramps,
) -> Result<Theme, String> {
    let (mode, tokens) = tokens(kind, color, reference)?;
    let name = if name.is_empty() {
        UNNAMED.into()
    } else {
        name
    };
    let mut id = document::identifier(&name);
    if document::reserved(&id) {
        id.push_str(RESERVED_ID_SUFFIX);
    }
    Ok(Theme {
        id,
        ..Theme::new(name, BTreeMap::from([(mode, tokens)]))
    })
}

/// Whether `value` looks like a VS Code color theme rather than a Bruhs one.
#[must_use]
pub fn recognizes(value: &serde_json::Value) -> bool {
    value.get(document::FORMAT_KEY).is_none()
        && !super::legacy::recognizes(value)
        && (value["tokenColors"].is_array()
            || value["colors"]
                .as_object()
                .is_some_and(|colors| colors.keys().any(|key| key.contains('.'))))
}
