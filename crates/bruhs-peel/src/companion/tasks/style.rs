use super::Action;
use crate::{
    appearance::{overlay, prose_for, small_action_width, theme_for},
    companion::phone::display,
};
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::tokens::ThemeMode;
use peel::{ControlStyle, Rect, Rgb, TextStyle, Theme, View};
pub(super) struct Style {
    pub(super) theme: Theme,
    pub(super) body: TextStyle,
    pub(super) muted: TextStyle,
    pub(super) strong: TextStyle,
    pub(super) accent: Rgb,
    pub(super) divider: Rgb,
    pub(super) width: u16,
    pub(super) compact: bool,
}

impl Style {
    pub(super) fn new(bounds: Rect, mode: ThemeMode) -> Self {
        let p = prose_for(mode);
        let body = TextStyle {
            size: display(14),
            foreground: Some(Rgb::from_hex(p.palette.text[0])),
            ..p.body
        };
        Self {
            theme: theme_for(mode),
            body,
            muted: TextStyle {
                size: display(13),
                foreground: Some(Rgb::from_hex(p.palette.text[3])),
                ..body
            },
            strong: TextStyle {
                font: p.strong,
                ..body
            },
            accent: Rgb::from_hex(p.palette.accent[4]),
            divider: Rgb::from_hex(p.palette.surface[2]),
            width: (bounds.width.min(792.) - 32.).max(1.).to_u16_saturating(),
            compact: bounds.height < 320.,
        }
    }

    pub(super) fn command(&self, primary: bool, enabled: bool) -> ControlStyle {
        ControlStyle {
            text: TextStyle {
                foreground: if primary {
                    Some(self.theme.window)
                } else if !enabled {
                    self.muted
                        .foreground
                        .map(|ink| overlay(self.theme.window, ink, 74))
                } else {
                    self.body.foreground
                },
                ..self.body
            },
            fill: primary.then_some(if enabled {
                self.accent
            } else {
                overlay(self.theme.window, self.accent, 58)
            }),
            border: (!primary).then_some(self.divider),
            radius: display(8),
            ..Default::default()
        }
    }

    pub(super) fn field(&self) -> ControlStyle {
        let ink = self.body.foreground.unwrap_or(self.divider);
        ControlStyle {
            text: self.body,
            text_padding: Some((10, 10)),
            placeholder: self.muted.foreground,
            fill: Some(overlay(self.theme.window, ink, 6)),
            border: Some(overlay(self.theme.window, ink, 15)),
            radius: display(8),
            ..Default::default()
        }
    }

    pub(super) fn action(
        &self,
        view: View<Action>,
        title: &str,
        primary: bool,
        enabled: bool,
        width: u16,
    ) -> View<Action> {
        let mut style = self.command(primary, enabled);
        while style.text.size > 14
            && small_action_width(title, style.text.size) > width.saturating_sub(16)
        {
            style.text.size -= 1;
        }
        view.control_style(style).height(display(32).max(44))
    }
}
