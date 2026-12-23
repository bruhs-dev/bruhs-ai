use super::*;
use bruhs_models::theme::{self, Mode, Role, Slot, Theme};
use std::collections::BTreeMap;

impl Desktop {
    pub(super) fn custom(mode: Mode, file: &Theme, contrast: u8) -> Self {
        let mut roles = file
            .modes
            .get(&mode)
            .map(theme::parse_tokens)
            .unwrap_or_default();
        let reference = (*ThemeFamily::Bruhs.palette(mode.into())).into();
        if !cfg!(target_os = "macos") || file.css.trim().is_empty() {
            return Self::resolve(
                mode.into(),
                theme::resolve(&roles, &reference).into(),
                &roles,
                contrast,
            );
        }
        let mut colors = roles
            .iter()
            .map(|(role, rgba)| (role.id().to_string(), *rgba))
            .collect();
        let readable = bruhs_ui::stylesheet::apply(
            &file.css,
            mode.into(),
            file.earlier_css_variables
                .get(&mode)
                .unwrap_or(&BTreeMap::new()),
            &mut colors,
        );
        for role in Role::ALL {
            if let Some(&rgba) = colors.get(role.id()) {
                roles.insert(role, rgba);
            }
        }
        for (name, role) in [
            ("cssSidebarBackground", Role::Sidebar),
            ("cssSidebarInnerBackground", Role::Sidebar),
            ("cssSidebarForeground", Role::SidebarLabel),
            ("cssSidebarInnerForeground", Role::SidebarLabel),
            ("cssUserBubbleBackground", Role::ChatBubble),
            ("cssConversationBackground", Role::Canvas),
        ] {
            if let Some(&rgba) = colors.get(name) {
                roles.insert(role, rgba);
            }
        }
        let mut palette: Palette = theme::resolve(&roles, &reference).into();
        let canvas = theme::color::Rgb::hex(palette.surface[0]);
        let primary = palette.text[0];
        let reads = |ink| theme::color::Rgb::hex(ink).contrast(canvas) >= 4.5;
        for role in readable {
            let ink = match role.slot() {
                Some(Slot::Text(i)) => &mut palette.text[i],
                Some(Slot::Accent(i)) => &mut palette.accent[i],
                _ => continue,
            };
            if !reads(*ink) && reads(primary) {
                *ink = primary;
            }
        }
        Self::resolve(mode.into(), palette, &roles, contrast)
    }
}
