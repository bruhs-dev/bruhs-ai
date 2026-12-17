use super::{color, palette};

use super::library::{identifier, reserved, ThemeFile};
use bruhs_ui::theme::ThemeMode;
use color::{source_color, Rgb};
use serde_json::Value;

pub(super) fn recognizes(value: &Value) -> bool {
    value["version"] != 1
        && (value["tokenColors"].is_array()
            || value["colors"]
                .as_object()
                .is_some_and(|colors| colors.keys().any(|key| key.contains('.'))))
}

pub(super) fn display_name(raw: &str) -> String {
    let raw = raw.trim();
    let name = if raw.contains(char::is_whitespace) {
        raw.to_owned()
    } else {
        raw.split(['-', '_', '.'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                if part == raw {
                    return part.to_owned();
                }
                let mut chars = part.chars();
                let Some(first) = chars.next() else {
                    return String::new();
                };
                format!("{}{}", first.to_uppercase(), chars.as_str())
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut len = 0;
    name.chars()
        .take_while(|ch| {
            len += ch.len_utf16();
            len <= 48
        })
        .collect()
}

pub(super) fn convert(value: &Value) -> Result<ThemeFile, String> {
    let name = ["displayName", "name"]
        .iter()
        .filter_map(|key| value[*key].as_str())
        .map(display_name)
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    from_workbench(name, value["type"].as_str().unwrap_or_default(), |key| {
        value["colors"][key].as_str()
    })
}

pub(super) fn from_workbench<'a>(
    name: String,
    kind: &str,
    color: impl Fn(&str) -> Option<&'a str>,
) -> Result<ThemeFile, String> {
    let source = |keys: &[&str]| keys.iter().find_map(|key| source_color(color(key)?));
    let over = |bg: Rgb, keys: &[&str]| source(keys).map(|(fg, alpha)| bg.mix(fg, alpha).rounded());
    let (canvas, _) = source(&["editor.background", "editorPane.background"])
        .ok_or("The VS Code theme needs an editor.background color.")?;
    let canvas = canvas.rounded();
    let mode = match kind.to_ascii_lowercase().as_str() {
        "light" | "hc-light" => ThemeMode::Light,
        "dark" | "hc-black" => ThemeMode::Dark,
        _ if canvas.dark() => ThemeMode::Dark,
        _ => ThemeMode::Light,
    };
    let accent = over(
        canvas,
        &["textLink.foreground", "focusBorder", "button.background"],
    )
    .unwrap_or_else(|| Rgb::hex(super::ThemeFamily::Bruhs.palette(mode).accent[4]));
    let roles = palette::generate(canvas, accent, |role, parent| {
        let keys: &[&str] = match role {
            "text" => &["editor.foreground", "foreground"],
            "textMuted" => &["descriptionForeground"],
            "focus" => &["focusBorder"],
            "border" => &["contrastBorder", "editorGroup.border", "panel.border"],
            "surface" => &["editorWidget.background"],
            "surfaceRaised" => &["editorWidget.background", "dropdown.background"],
            "surfaceOverlay" => &[
                "menu.background",
                "quickInput.background",
                "dropdown.background",
            ],
            "input" => &["input.background"],
            "placeholder" => &["input.placeholderForeground"],
            "codeBackground" => &["textCodeBlock.background"],
            "messageAction" => &["button.background"],
            "messageActionForeground" => &["button.foreground"],
            "messageActionHover" => &["button.hoverBackground"],
            "accentSurface" | "sidebarRowSelected" => &["list.activeSelectionBackground"],
            "accentSurfaceForeground" => &["list.activeSelectionForeground"],
            "sidebar" => &["sideBar.background", "activityBar.background"],
            "sidebarBorder" => &["sideBar.border"],
            "sidebarForeground" => &["sideBar.foreground"],
            "sidebarRowHover" => &["list.hoverBackground"],
            "sidebarRowActive" => &["list.inactiveSelectionBackground"],
            "terminalBackground" => &["terminal.background", "panel.background"],
            "terminalForeground" => &["terminal.foreground"],
            "terminalCursor" => &["terminalCursor.foreground", "editorCursor.foreground"],
            "terminalSelection" => &["terminal.selectionBackground", "editor.selectionBackground"],
            "terminalScrollbar" => &["scrollbarSlider.background"],
            "terminalScrollbarHover" => &["scrollbarSlider.hoverBackground"],
            "searchMatchBackground" => &["editor.findMatchHighlightBackground"],
            "searchMatchForeground" => &["editor.findMatchHighlightForeground"],
            "searchMatchActiveBackground" => &["editor.findMatchBackground"],
            "searchMatchActiveForeground" => &["editor.findMatchForeground"],
            "error" => &["errorForeground", "editorError.foreground"],
            "warning" => &["editorWarning.foreground"],
            _ => return None,
        };
        over(parent, keys)
    });
    let name = if name.is_empty() {
        "VS Code theme".into()
    } else {
        name
    };
    let mut id = identifier(&name);
    if reserved(&id) {
        id.push_str("-vscode");
    }
    Ok(ThemeFile::single(
        id,
        name,
        mode,
        roles
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.css()))
            .collect(),
    ))
}

#[cfg(test)]
mod tests;
