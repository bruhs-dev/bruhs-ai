use super::library::{reference, Colors};
use bruhs_models::theme::{self, Role};
use bruhs_ui::ThemeMode;

pub(super) const GUIDED: [Role; 2] = [Role::Canvas, Role::AccentFill];

pub(super) fn label(role: Role, advanced: bool) -> &'static str {
    match role {
        Role::Canvas if !advanced => "Background",
        Role::AccentFill if !advanced => "Accent",
        _ => role.label(),
    }
}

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

pub(super) fn guided(colors: &Colors, mode: ThemeMode) -> Colors {
    let given = colors
        .iter()
        .filter(|(role, _)| GUIDED.contains(role))
        .map(|(role, value)| (*role, value.clone()))
        .collect();
    theme::derive(mode.into(), &given, &reference(mode.into()))
}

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
        let rederived_from_the_guided_colors = guided(colors, mode);
        *colors = rederived_from_the_guided_colors;
        return;
    }
    keep_typed_color_and_move_other_set_colors_to_the_derivation_floors(colors, mode, role);
}

fn keep_typed_color_and_move_other_set_colors_to_the_derivation_floors(
    colors: &mut Colors,
    mode: ThemeMode,
    typed: Role,
) {
    let floored = theme::derive(mode.into(), colors, &reference(mode.into()));
    for (other, value) in colors.iter_mut() {
        if *other != typed {
            if let Some(readable) = floored.get(other) {
                value.clone_from(readable);
            }
        }
    }
}
