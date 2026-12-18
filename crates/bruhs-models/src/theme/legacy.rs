//! One-way migration from the earlier theme format.
//!
//! The earlier format was `{version: 1, id, name, appearance, colors,
//! variants}` with camelCase color names and `css`, `collection` and
//! `managed` beside them. This module is the only place those names appear:
//! [`migrate`] reads such a file into the current [`Theme`], and
//! [`css_aliases`] keeps stylesheets that use the earlier custom properties
//! working. Nothing here writes the earlier format.
//!
//! A migrated theme paints exactly as it did: each current role takes the
//! value the earlier name that painted it held, in the order the earlier
//! renderer looked them up, and the earlier contrast fallbacks are written
//! out as plain colors. Earlier names nothing painted are dropped.

use super::{color, document, Collection, Mode, Ramps, Role, Theme, Tokens};
use serde_json::Value;
use std::collections::BTreeMap;

/// For each current role, the earlier names that painted it, first match wins.
const TABLE: &[(Role, &[&str])] = &[
    (Role::Canvas, &["canvas"]),
    (Role::Surface, &["sidebar", "surface", "chrome"]),
    (Role::SurfaceCard, &["surfaceRaised", "surface"]),
    (Role::SurfaceRaised, &["border", "surfaceOverlay"]),
    (Role::SurfaceStrong, &["toolbarControlHover", "border"]),
    (Role::SurfaceFloating, &["surfaceOverlay"]),
    (Role::Text, &["text"]),
    (Role::TextBody, &["secondaryForeground", "text"]),
    (Role::TextSoft, &["codeForeground", "text"]),
    (Role::TextSecondary, &["textMuted", "mutedForeground"]),
    (Role::TextTertiary, &["secondaryLabel", "textMuted"]),
    (Role::TextFaint, &["iconMuted", "textMuted"]),
    (Role::AccentTextStrong, &["updateForeground", "accent"]),
    (Role::AccentSoftText, &["accentSurfaceForeground", "accent"]),
    (Role::AccentText, &["accentSurface", "accent"]),
    (Role::Accent, &["focus", "accent"]),
    (Role::AccentFill, &["accent"]),
    (Role::AccentFillActive, &["messageActionHover", "accent"]),
    (Role::Sidebar, &["sidebar"]),
    (Role::SidebarLabel, &["sidebarMutedForeground"]),
    (Role::SidebarSelection, &["sidebarRowSelected"]),
    (Role::Field, &["input"]),
    (Role::FieldPlaceholder, &["placeholder"]),
    (Role::ChatBubble, &["messageSurface"]),
    (Role::Code, &["codeBackground"]),
    (Role::CodeText, &["codeForeground"]),
    (Role::Terminal, &["terminalBackground"]),
    (Role::TerminalText, &["terminalForeground"]),
    (Role::TerminalCursor, &["terminalCursor"]),
    (Role::TerminalSelection, &["terminalSelection"]),
    (Role::TerminalScrollbar, &["terminalScrollbar"]),
    (Role::TerminalScrollbarHover, &["terminalScrollbarHover"]),
];

/// Earlier names nothing painted. A file may hold them; they are dropped.
const UNPAINTED: &[&str] = &[
    "toolbar",
    "toolbarControl",
    "toolbarBorder",
    "toolbarForeground",
    "toolbarControlForeground",
    "secondary",
    "muted",
    "sidebarBorder",
    "sidebarForeground",
    "sidebarControlSurface",
    "sidebarRowHover",
    "sidebarRowActive",
    "accentForeground",
    "messageForeground",
    "messageAction",
    "messageActionForeground",
    "searchMatchBackground",
    "searchMatchForeground",
    "searchMatchActiveBackground",
    "searchMatchActiveForeground",
    "error",
    "errorSurface",
    "errorForeground",
    "warning",
    "warningSurface",
    "warningForeground",
    "update",
    "updateSurface",
];

/// Ink steps the earlier renderer replaced with the primary text when a
/// surface name was set and the step did not read on the canvas.
const READABLE: &[(&str, Role)] = &[
    ("secondary", Role::TextBody),
    ("codeBackground", Role::TextSoft),
    ("updateSurface", Role::AccentTextStrong),
    ("accentSurface", Role::AccentSoftText),
];

fn known(name: &str) -> bool {
    UNPAINTED.contains(&name) || TABLE.iter().any(|(_, names)| names.contains(&name))
}

/// Every earlier color name, in no particular order.
pub fn names() -> impl Iterator<Item = &'static str> {
    let mut all: Vec<&'static str> = TABLE
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .chain(UNPAINTED.iter().copied())
        .collect();
    all.sort_unstable();
    all.dedup();
    all.into_iter()
}

/// Whether `value` is a file in the earlier format.
#[must_use]
pub fn recognizes(value: &Value) -> bool {
    value.get(document::FORMAT_KEY).is_none()
        && value["version"] == 1
        && value.get("colors").is_some_and(Value::is_object)
}

/// One mode's earlier colors as current tokens.
///
/// # Errors
///
/// When a name was never part of the earlier format.
pub fn migrate_colors(
    colors: &BTreeMap<String, String>,
    reference: &Ramps,
) -> Result<Tokens, String> {
    if let Some(unknown) = colors.keys().find(|name| !known(name)) {
        return Err(format!("Bruhs themes have no “{unknown}” color."));
    }
    let mut tokens = Tokens::new();
    for (role, names) in TABLE {
        if let Some(literal) = names.iter().find_map(|name| colors.get(*name)) {
            tokens.insert(*role, literal.clone());
        }
    }
    if tokens.is_empty() {
        // Only unpainted names: the theme painted the family's own canvas.
        tokens.insert(Role::Canvas, color::Rgb::hex(reference.surface[0]).css());
    }
    // Bake the earlier contrast fallbacks into plain colors.
    let rendered = document::resolve(&document::parse_tokens(&tokens), reference);
    let canvas = color::Rgb::hex(rendered.surface[0]);
    let primary = color::Rgb::hex(rendered.text[0]);
    for (surface, role) in READABLE {
        let step = match role.slot() {
            Some(super::Slot::Text(i)) => rendered.text[i],
            Some(super::Slot::Accent(i)) => rendered.accent[i],
            _ => continue,
        };
        if colors.contains_key(*surface)
            && color::Rgb::hex(step).contrast(canvas) < 4.5
            && primary.contrast(canvas) >= 4.5
        {
            tokens.insert(*role, primary.css());
        }
    }
    Ok(tokens)
}

/// A file in the earlier format as a current theme, unvalidated.
///
/// # Errors
///
/// When the file is malformed or names an unknown color.
pub fn migrate(value: Value, reference: impl Fn(Mode) -> Ramps) -> Result<Theme, String> {
    #[derive(serde::Deserialize)]
    struct Earlier {
        version: u8,
        #[serde(default)]
        id: String,
        name: String,
        appearance: Mode,
        colors: BTreeMap<String, String>,
        #[serde(default)]
        variants: BTreeMap<Mode, BTreeMap<String, String>>,
        #[serde(default)]
        css: Option<Value>,
        #[serde(default)]
        collection: Option<Value>,
        #[serde(default)]
        managed: Option<Value>,
    }
    let earlier: Earlier =
        serde_json::from_value(value).map_err(|e| format!("This theme’s JSON is invalid. {e}"))?;
    if earlier.version != 1 {
        return Err("Bruhs reads earlier themes of version 1 only.".into());
    }
    let mut modes = BTreeMap::new();
    modes.insert(
        earlier.appearance,
        migrate_colors(&earlier.colors, &reference(earlier.appearance))?,
    );
    for (mode, colors) in &earlier.variants {
        if *mode == earlier.appearance {
            return Err("The second palette must use the other mode.".into());
        }
        modes.insert(*mode, migrate_colors(colors, &reference(*mode))?);
    }
    let css = match earlier.css {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(css)) => css,
        Some(_) => return Err("The theme’s CSS must be text.".into()),
    };
    let collection = match earlier.collection {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            serde_json::from_value::<Collection>(value)
                .map_err(|_| "The theme’s collection needs an ID and a short label.")?,
        ),
    };
    Ok(Theme {
        id: earlier.id,
        css,
        collection,
        managed: earlier.managed == Some(Value::Bool(true)),
        ..Theme::new(earlier.name, modes)
    })
}

/// The custom property the earlier format gave a color name.
fn variable(name: &str) -> String {
    if name == "terminalSelection" {
        return "--app-theme-terminal-selection-background".into();
    }
    let mut key = String::from("--app-theme-");
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            key.push('-');
        }
        key.push(ch.to_ascii_lowercase());
    }
    key
}

/// The short alias the earlier format also gave each color name.
fn short_alias(name: &str) -> String {
    match name {
        "canvas" => "--background".into(),
        "chrome" => "--app-chrome-background".into(),
        "toolbar" => "--toolbar-background".into(),
        "surface" => "--card".into(),
        "surfaceOverlay" => "--popover".into(),
        "text" => "--foreground".into(),
        "focus" => "--ring".into(),
        "error" => "--destructive".into(),
        "errorForeground" => "--destructive-foreground".into(),
        "accentSurface" => "--accent".into(),
        "accentSurfaceForeground" => "--accent-foreground".into(),
        "accent" | "accentForeground" => variable(name),
        _ => variable(name).replacen("--app-theme-", "--", 1),
    }
}

/// Short aliases that only pointed at another alias.
const READ_ALIASES: &[(&str, &str)] = &[
    ("--primary", "--message-action"),
    ("--primary-foreground", "--message-action-foreground"),
    ("--card-foreground", "--foreground"),
    ("--popover-foreground", "--foreground"),
];

/// For earlier names that no longer have a role, the role a `var()` of
/// them reads: the design system role with the same job.
const NEAREST: &[(&str, Role)] = &[
    ("toolbar", Role::Canvas),
    ("muted", Role::Surface),
    ("secondary", Role::SurfaceRaised),
    ("toolbarControl", Role::SurfaceRaised),
    ("sidebarControlSurface", Role::SurfaceRaised),
    ("toolbarBorder", Role::SurfaceRaised),
    ("sidebarBorder", Role::SurfaceRaised),
    ("toolbarForeground", Role::Text),
    ("toolbarControlForeground", Role::Text),
    ("sidebarForeground", Role::Text),
    ("messageForeground", Role::Text),
    ("sidebarRowHover", Role::SidebarSelection),
    ("sidebarRowActive", Role::SidebarSelection),
    ("messageAction", Role::AccentFill),
];

/// The earlier name each design system role set when a stylesheet chose
/// `--bruhs-palette: roles`.
const DESIGN: &[(&str, &str)] = &[
    ("--role-canvas", "canvas"),
    ("--role-surface", "sidebar"),
    ("--role-surface-card", "surfaceRaised"),
    ("--role-text", "text"),
    ("--role-text-secondary", "textMuted"),
    ("--role-text-tertiary", "secondaryLabel"),
    ("--role-accent", "focus"),
    ("--role-accent-fill", "accent"),
    ("--role-accent-soft-text", "accentSurfaceForeground"),
];

/// In the design roles mode (`--bruhs-palette: roles`), the current roles
/// each design system property sets, with ranks as in [`CssAlias::sets`].
/// The earlier loader gave a design property to one earlier name, and the
/// ramp steps that fell back to that name followed it; these are those
/// steps, so a stylesheet in this mode renders as it did.
#[must_use]
pub fn design_feeds() -> Vec<(&'static str, Vec<(Role, usize)>)> {
    DESIGN
        .iter()
        .map(|(variable, name)| (*variable, feeds(name)))
        .collect()
}

/// The current roles an earlier name fed, with its rank in each chain.
fn feeds(name: &str) -> Vec<(Role, usize)> {
    TABLE
        .iter()
        .filter_map(|(role, names)| Some((*role, names.iter().position(|n| *n == name)?)))
        .collect()
}

/// An earlier custom property a stylesheet may still use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CssAlias {
    /// The earlier property, such as `--app-theme-text-muted`.
    pub variable: String,
    /// What it is defined as when a stylesheet loads: `var()` of the current
    /// role's property for the app's own earlier properties, and `var()` of
    /// another earlier property for the short aliases, as before.
    pub points_to: Option<String>,
    /// The current role behind it, for a `var()` that reads it.
    pub reads: Option<Role>,
    /// Whether the app defined it from the theme's own colors, so a
    /// stylesheet overrode it only with `!important`, and only while the
    /// theme set the color.
    pub internal: bool,
    /// The current roles a stylesheet sets by declaring it in `:root`, each
    /// with its rank: a lower rank wins over a higher one declared beside it.
    pub sets: Vec<(Role, usize)>,
}

/// The earlier custom properties, aliased to current roles when a
/// stylesheet loads.
#[must_use]
pub fn css_aliases() -> Vec<CssAlias> {
    let reads = |name: &str| {
        let sets = feeds(name);
        sets.iter()
            .find(|(_, rank)| *rank == 0)
            .or_else(|| sets.first())
            .map(|(role, _)| *role)
            .or_else(|| {
                NEAREST
                    .iter()
                    .find(|(earlier, _)| *earlier == name)
                    .map(|(_, role)| *role)
            })
    };
    let mut aliases = Vec::new();
    for name in names() {
        let internal = variable(name);
        let role = reads(name);
        aliases.push(CssAlias {
            variable: internal.clone(),
            points_to: role.map(Role::css_variable),
            reads: role,
            internal: true,
            sets: feeds(name),
        });
        let short = short_alias(name);
        if short != internal {
            aliases.push(CssAlias {
                variable: short,
                points_to: Some(internal),
                reads: role,
                internal: false,
                sets: feeds(name),
            });
        }
    }
    for (variable, source) in READ_ALIASES {
        let reads = aliases
            .iter()
            .find(|alias| alias.variable == *source)
            .and_then(|alias| alias.reads);
        aliases.push(CssAlias {
            variable: (*variable).into(),
            points_to: Some((*source).into()),
            reads,
            internal: false,
            sets: Vec::new(),
        });
    }
    aliases
}
