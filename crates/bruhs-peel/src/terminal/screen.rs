use super::*;
use bruhs_models::theme::Role;
use bruhs_ui::tokens::{Palette, ThemeMode};
use peel::Rgb;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Colors {
    pub(super) dark: bool,
    pub(super) background: Rgb,
    pub(super) foreground: Rgb,
    pub(super) cursor: Rgb,
    selection: Rgb,
    track: Rgb,
    hovered: Rgb,
}

impl Colors {
    pub(crate) fn resolve(
        mode: ThemeMode,
        palette: Palette,
        roles: &BTreeMap<Role, [u8; 4]>,
    ) -> Self {
        let dark = mode == ThemeMode::Dark;
        let opaque = |role, default| {
            roles
                .get(&role)
                .filter(|[_, _, _, a]| *a > 0)
                .map_or_else(|| Rgb::from_hex(default), |&[r, g, b, _]| Rgb(r, g, b))
        };
        let background = opaque(Role::Terminal, palette.surface[0]);
        let overlay = |role, default| {
            let Rgb(r, g, b) = background;
            let base = u32::from_be_bytes([0, r, g, b]);
            Rgb::from_hex(
                roles
                    .get(&role)
                    .filter(|[_, _, _, a]| *a > 0)
                    .map_or(default, |rgba| {
                        bruhs_models::theme::color::composite(*rgba, base)
                    }),
            )
        };
        Self {
            dark,
            background,
            foreground: opaque(Role::TerminalText, opaque_text(roles, dark, palette)),
            cursor: opaque(Role::TerminalCursor, palette.accent[3]),
            selection: overlay(Role::TerminalSelection, palette.surface[2]),
            track: overlay(Role::TerminalScrollbar, palette.text[4]),
            hovered: overlay(Role::TerminalScrollbarHover, palette.text[3]),
        }
    }
}

fn opaque_text(roles: &BTreeMap<Role, [u8; 4]>, dark: bool, palette: Palette) -> u32 {
    if roles.contains_key(&Role::Text) {
        palette.text[0]
    } else if dark {
        0xd9cdb9
    } else {
        palette.text[1]
    }
}

impl Drawer {
    pub(super) fn screen_view(&self, shell: &dyn Shell, height: u16) -> View<Action> {
        let colors = appearance::Desktop::current().terminal;
        let fill = shell.background().unwrap_or(colors.background);
        let document = document("terminal", "Terminal", shell.screen())
            .on_document_key(|key| match key {
                DocumentKey::Key { name, .. } if name == "scrolltop" => {
                    workspace::action(workspace::Change::Jump(0.))
                }
                DocumentKey::Key { name, .. } if name == "scrollbottom" => {
                    workspace::action(workspace::Change::Jump(f64::MAX))
                }
                key => Action::Terminal(Event::Input(key)),
            })
            .on_document_scroll(17, |lines| Action::Terminal(Event::Scroll(lines)))
            .control_style(ControlStyle {
                fill: Some(fill),
                text: peel::TextStyle {
                    foreground: Some(colors.foreground),
                    size: 12,
                    ..Default::default()
                },
                selection: Some(colors.selection),
                ..Default::default()
            });
        let Some((history, offset)) = shell.scrollback().filter(|(n, _)| *n > 0) else {
            return document;
        };
        let scrollbar = peel::vertical_viewport(
            f64::from(height) + 17. * f64::from(history),
            17. * f64::from(history.saturating_sub(offset)),
            |position| workspace::action(workspace::Change::Jump(position)),
            |_| Vec::new(),
        )
        .vertical_scrollbar(
            "terminal-scrollback",
            "Terminal scrollback",
            &self.scroll_binding,
            colors.track,
            colors.hovered,
        )
        .width(18);
        row([document, scrollbar]).gap(0).background(fill)
    }
}
