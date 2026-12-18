//! One-way migration from the earlier theme format.
//!
//! The earlier format was `{version: 1, id, name, appearance, colors,
//! variants}` with camelCase color names and `css`, `collection` and
//! `managed` beside them. This module is the only place those names appear:
//! [`migrate`] reads such a file into the current [`Theme`], and
//! [`css_aliases`] keeps stylesheets that use the earlier custom properties
//! working. Nothing here writes the earlier format.
//!
//! A migrated theme paints as it did: each current role takes the value the
//! earlier name that painted it held, in the order the earlier renderer
//! looked them up, and the earlier contrast fallbacks are written out as
//! plain colors. Earlier names nothing painted have no role and are dropped
//! from the colors.
//!
//! A stylesheet written for the earlier format can still read any earlier
//! name through its custom property. Where the current roles would give such
//! a property a different value (a dropped name such as `error`, a name with
//! no role of its own such as `secondary`, a name whose role another name
//! painted, or a name the file left undefined), migration records the
//! earlier value in the theme's `earlier-css-variables`, so `var()` reads
//! what it read before. When a stylesheet sets one of the surface names
//! behind the contrast fallbacks, the desktop applies that fallback again
//! ([`CssAlias::keeps_readable`]).
//!
//! The migration tables:
//!
//! - `EARLIER_NAMES_PER_ROLE`: for each current role, the earlier names that
//!   painted it, first match wins.
//! - `EARLIER_NAMES_NOTHING_PAINTED`: names a file may hold; they are dropped.
//! - `INK_STEPS_REPLACED_BY_PRIMARY_TEXT`: ink steps the earlier renderer
//!   replaced with the primary text when a surface name was set and the
//!   step did not read on the canvas.
//! - `SHORT_ALIASES_OF_ANOTHER_ALIAS`: short aliases that only pointed at
//!   another alias.
//! - `NEAREST_ROLE_OF_ROLELESS_NAME`: for earlier names that no longer have
//!   a role, the role a `var()` of them reads: the design system role with
//!   the same job.
//! - `EARLIER_NAME_SET_BY_DESIGN_ROLE`: the earlier name each design system
//!   role set when a stylesheet chose `--bruhs-palette: roles`.
//!
//! Each earlier color name had a custom property of the app's own
//! (`--app-theme-` and the name in kebab case) and a short alias beside it,
//! such as `--background` for `canvas`.
//!
//! Two rendered differences remain. The earlier settings page read
//! `mutedForeground` for descriptions while the ramps read `textMuted`;
//! Bruhs has one secondary text role, so a file that gave the two different
//! values now shows the ramp's value in descriptions too. Imported themes
//! always gave both the same value. And a contrast fallback the file's own
//! colors switched on is decided with those colors at migration, so a
//! stylesheet that changes the canvas or the primary text of such a file
//! can leave that ink step as the fallback chose before the stylesheet.
//!
//! The desktop checks the migration against themes the earlier editor wrote
//! (every built-in family as a saved theme, three VS Code imports, a
//! hand-written file that uses most of the earlier names, and stylesheets
//! that style the app with earlier custom properties, read dropped and
//! roleless names, and set the surfaces behind the contrast fallbacks) and
//! what the earlier loader produced for each: the three ramps and the colors
//! views read directly. A view paints a ramp slot when its color is unset,
//! so an unset color and that slot's color render the same.
//!
//! Those expected colors are the earlier loader's own output, on purpose: a
//! stated exception to never taking a suspect program's output as a test's
//! oracle. The requirement is that users' saved themes keep looking as they
//! did, so the earlier behavior is the specification, odd parts included.
//! `scripts/capture_earlier_theme_rendering.py` builds the desktop at the
//! last commit with the earlier loader and records what it rendered; with
//! `--check` it renders every fixture again and compares.

use super::{color, document, Collection, Mode, Ramps, Role, Theme, Tokens};
use serde_json::Value;
use std::collections::BTreeMap;

const EARLIER_NAMES_PER_ROLE: &[(Role, &[&str])] = &[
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

const EARLIER_NAMES_NOTHING_PAINTED: &[&str] = &[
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

const INK_STEPS_REPLACED_BY_PRIMARY_TEXT: &[(&str, Role)] = &[
    ("secondary", Role::TextBody),
    ("codeBackground", Role::TextSoft),
    ("updateSurface", Role::AccentTextStrong),
    ("accentSurface", Role::AccentSoftText),
];

fn known(name: &str) -> bool {
    EARLIER_NAMES_NOTHING_PAINTED.contains(&name)
        || EARLIER_NAMES_PER_ROLE
            .iter()
            .any(|(_, names)| names.contains(&name))
}

/// Every earlier color name, in no particular order.
pub fn names() -> impl Iterator<Item = &'static str> {
    let mut all: Vec<&'static str> = EARLIER_NAMES_PER_ROLE
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .chain(EARLIER_NAMES_NOTHING_PAINTED.iter().copied())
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
/// A file with only unpainted names painted the family's own canvas, so it
/// gets that canvas. The earlier contrast fallbacks are baked into plain
/// colors.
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
    for (role, names) in EARLIER_NAMES_PER_ROLE {
        if let Some(literal) = names.iter().find_map(|name| colors.get(*name)) {
            tokens.insert(*role, literal.clone());
        }
    }
    if tokens.is_empty() {
        tokens.insert(Role::Canvas, color::Rgb::hex(reference.surface[0]).css());
    }
    let rendered = document::resolve(&document::parse_tokens(&tokens), reference);
    let canvas = color::Rgb::hex(rendered.surface[0]);
    let primary = color::Rgb::hex(rendered.text[0]);
    for (surface, role) in INK_STEPS_REPLACED_BY_PRIMARY_TEXT {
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
    let css = match earlier.css {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(css)) => css,
        Some(_) => return Err("The theme’s CSS must be text.".into()),
    };
    let mut modes = BTreeMap::new();
    let mut earlier_css_variables = BTreeMap::new();
    let variants = earlier
        .variants
        .iter()
        .map(|(mode, colors)| (*mode, colors));
    for (mode, colors) in std::iter::once((earlier.appearance, &earlier.colors)).chain(variants) {
        if modes.contains_key(&mode) {
            return Err("The second palette must use the other mode.".into());
        }
        let tokens = migrate_colors(colors, &reference(mode))?;
        if !css.trim().is_empty() {
            let variables = custom_properties_a_stylesheet_read_differently(colors, &tokens);
            if !variables.is_empty() {
                earlier_css_variables.insert(mode, variables);
            }
        }
        modes.insert(mode, tokens);
    }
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
        earlier_css_variables,
        collection,
        managed: earlier.managed == Some(Value::Bool(true)),
        ..Theme::new(earlier.name, modes)
    })
}

fn earlier_custom_property(name: &str) -> String {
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

fn earlier_short_alias(name: &str) -> String {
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
        "accent" | "accentForeground" => earlier_custom_property(name),
        _ => earlier_custom_property(name).replacen("--app-theme-", "--", 1),
    }
}

const SHORT_ALIASES_OF_ANOTHER_ALIAS: &[(&str, &str)] = &[
    ("--primary", "--message-action"),
    ("--primary-foreground", "--message-action-foreground"),
    ("--card-foreground", "--foreground"),
    ("--popover-foreground", "--foreground"),
];

const NEAREST_ROLE_OF_ROLELESS_NAME: &[(&str, Role)] = &[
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

const EARLIER_NAME_SET_BY_DESIGN_ROLE: &[(&str, &str)] = &[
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
    EARLIER_NAME_SET_BY_DESIGN_ROLE
        .iter()
        .map(|(variable, name)| (*variable, roles_fed_with_rank(name)))
        .collect()
}

fn role_a_var_reads(name: &str) -> Option<Role> {
    let sets = roles_fed_with_rank(name);
    sets.iter()
        .find(|(_, rank)| *rank == 0)
        .or_else(|| sets.first())
        .map(|(role, _)| *role)
        .or_else(|| {
            NEAREST_ROLE_OF_ROLELESS_NAME
                .iter()
                .find(|(earlier, _)| *earlier == name)
                .map(|(_, role)| *role)
        })
}

fn custom_properties_a_stylesheet_read_differently(
    colors: &BTreeMap<String, String>,
    tokens: &Tokens,
) -> BTreeMap<String, String> {
    let rgba = |literal: &str| crate::css_color::parse(literal).ok().map(|c| c.to_rgba8());
    names()
        .filter_map(|name| {
            let through_the_role = role_a_var_reads(name).and_then(|role| tokens.get(&role));
            let value = match (colors.get(name), through_the_role) {
                (Some(own), Some(now)) if rgba(own) == rgba(now) => return None,
                (Some(own), _) => own.clone(),
                (None, Some(_)) => UNDEFINED.to_owned(),
                (None, None) => return None,
            };
            Some((earlier_custom_property(name), value))
        })
        .collect()
}

/// The value that leaves an earlier custom property undefined, as CSS's
/// guaranteed-invalid `initial` does, so a `var()` of it takes its fallback.
pub const UNDEFINED: &str = "initial";

/// Whether `variable` is one of the app's own earlier custom properties,
/// such as `--app-theme-error`.
#[must_use]
pub fn is_earlier_custom_property(variable: &str) -> bool {
    names().any(|name| earlier_custom_property(name) == variable)
}

fn roles_fed_with_rank(name: &str) -> Vec<(Role, usize)> {
    EARLIER_NAMES_PER_ROLE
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
    /// Rank 0 is the property's own role. A higher rank was only a fallback,
    /// so it sets a role the theme leaves out, or one the theme paints the
    /// same color as the property's own role, as a migrated file records a
    /// fallback; a color the theme gives the role apart from that wins, as
    /// it did in the earlier format.
    pub sets: Vec<(Role, usize)>,
    /// The ink role the earlier renderer replaced with the primary text when
    /// a stylesheet set this property and that ink did not read on the
    /// canvas at 4.5:1 while the primary text did.
    pub keeps_readable: Option<Role>,
}

/// The earlier custom properties, aliased to current roles when a
/// stylesheet loads.
#[must_use]
pub fn css_aliases() -> Vec<CssAlias> {
    let mut aliases = Vec::new();
    for name in names() {
        let internal = earlier_custom_property(name);
        let role = role_a_var_reads(name);
        let keeps_readable = INK_STEPS_REPLACED_BY_PRIMARY_TEXT
            .iter()
            .find(|(surface, _)| *surface == name)
            .map(|(_, role)| *role);
        aliases.push(CssAlias {
            variable: internal.clone(),
            points_to: role.map(Role::css_variable),
            reads: role,
            internal: true,
            sets: roles_fed_with_rank(name),
            keeps_readable,
        });
        let short = earlier_short_alias(name);
        if short != internal {
            aliases.push(CssAlias {
                variable: short,
                points_to: Some(internal),
                reads: role,
                internal: false,
                sets: roles_fed_with_rank(name),
                keeps_readable,
            });
        }
    }
    for (variable, source) in SHORT_ALIASES_OF_ANOTHER_ALIAS {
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
            keeps_readable: None,
        });
    }
    aliases
}
