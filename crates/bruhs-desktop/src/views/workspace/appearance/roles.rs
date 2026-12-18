//! Theme roles in the editor: which ones the guided view shows, how a
//! filter matches them, and what an edit changes.
use super::library::{reference, Colors};
use bruhs_models::theme::{self, Role};
use bruhs_ui::ThemeMode;

/// The roles the guided editor asks for. Every other role is derived.
pub(super) const GUIDED: [Role; 2] = [Role::Canvas, Role::AccentFill];

/// The editor's label for `role`: a shorter one for the two guided colors.
pub(super) fn label(role: Role, advanced: bool) -> &'static str {
    match role {
        Role::Canvas if !advanced => "Background",
        Role::AccentFill if !advanced => "Accent",
        _ => role.label(),
    }
}

/// Whether a lowercase filter matches the role's label, group or ID.
pub(super) fn matches(role: Role, query: &str) -> bool {
    query.is_empty()
        || [
            role.label().to_ascii_lowercase(),
            role.group().label().to_ascii_lowercase(),
            role.id().replace('-', " "),
            role.id().to_owned(),
        ]
        .iter()
        .any(|text| text.contains(query))
}

/// Every role, derived from the guided colors the map holds.
pub(super) fn guided(colors: &Colors, mode: ThemeMode) -> Colors {
    let given = colors
        .iter()
        .filter(|(role, _)| GUIDED.contains(role))
        .map(|(role, value)| (*role, value.clone()))
        .collect();
    theme::derive(mode.into(), &given, &reference(mode.into()))
}

/// Set `role` to `literal`, or clear it when empty. With `advanced` off, the
/// rest of the theme is derived again from the guided colors. With it on,
/// the color is kept as typed and only the other colors the theme sets move,
/// when they must to stay readable on it (the derivation's floors).
pub(super) fn edit(
    colors: &mut Colors,
    mode: ThemeMode,
    role: Role,
    literal: &str,
    advanced: bool,
) {
    if literal.is_empty() {
        colors.remove(&role);
        return;
    }
    colors.insert(role, literal.into());
    if bruhs_models::css_color::parse(literal).is_err() {
        return;
    }
    if !advanced {
        *colors = guided(colors, mode);
        return;
    }
    let floored = theme::derive(mode.into(), colors, &reference(mode.into()));
    for (other, value) in colors.iter_mut() {
        if *other != role {
            if let Some(readable) = floored.get(other) {
                value.clone_from(readable);
            }
        }
    }
}
