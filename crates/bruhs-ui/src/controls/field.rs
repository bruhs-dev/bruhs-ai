use super::overlay;
use crate::tokens::{Palette, ThemeMode, APP_INPUT_TEXT_SIZE};
use bruhs_models::theme::color::Rgb as Color;
use peel::{ControlStyle, Rgb, TextStyle};

/// Resolved once per surface so editing does not repeat contrast calculations.
#[derive(Clone, Copy, Debug)]
pub struct FieldColors {
    pub fill: Rgb,
    pub border: Rgb,
    pub value: Rgb,
    pub action: Rgb,
    pub placeholder: Rgb,
    pub caret: Rgb,
    /// Selected text: persimmon-500 over the fill, as the desktop's
    /// `selection` token (24% dark, 18% light).
    pub selection: Rgb,
}

impl FieldColors {
    /// A transparent composer action with a rounded hover target and
    /// drop feedback matching the surrounding editor.
    pub fn composer_action<A>(
        self,
        button: peel::View<A>,
        radius: u16,
        drop_fill: Rgb,
    ) -> peel::View<A> {
        button
            .background(self.fill)
            .corner_radius(radius)
            .hover_background(overlay(self.fill, self.value, 10))
            .drop_background(drop_fill)
    }

    pub fn surface(background: Rgb, mode: ThemeMode) -> Rgb {
        overlay(background, Self::ink(mode), 5)
    }

    fn ink(mode: ThemeMode) -> Rgb {
        match mode {
            ThemeMode::Dark => Rgb(255, 255, 255),
            ThemeMode::Light => Rgb(0, 0, 0),
        }
    }

    pub fn resolve(
        palette: &Palette,
        mode: ThemeMode,
        fill: Rgb,
        value: Rgb,
        placeholder: Option<Rgb>,
        border: Option<Rgb>,
    ) -> Self {
        let readable = |ink, minimum| readable(ink, fill, minimum);
        Self {
            fill,
            border: border.unwrap_or_else(|| overlay(fill, Self::ink(mode), 10)),
            value: readable(value, 4.5),
            action: readable(Rgb::from_hex(palette.text[3]), 4.5),
            placeholder: readable(
                placeholder.unwrap_or_else(|| Rgb::from_hex(palette.text[4])),
                4.5,
            ),
            caret: readable(Rgb::from_hex(palette.accent[3]), 3.),
            selection: overlay(
                fill,
                Rgb::from_hex(palette.accent[4]),
                match mode {
                    ThemeMode::Dark => 24,
                    ThemeMode::Light => 18,
                },
            ),
        }
    }

    pub fn style(self, text: TextStyle, multiline: bool) -> ControlStyle {
        ControlStyle {
            text: TextStyle {
                foreground: Some(self.value),
                size: APP_INPUT_TEXT_SIZE,
                ..text
            },
            placeholder: Some(self.placeholder),
            caret: Some(self.caret),
            selection: Some(self.selection),
            fill: Some(self.fill),
            border: Some(self.border),
            radius: 8,
            text_padding: Some((10, if multiline { 8 } else { 4 })),
            ..Default::default()
        }
    }
}

pub(super) fn readable(ink: Rgb, fill: Rgb, minimum: f64) -> Rgb {
    let color = |Rgb(r, g, b)| Color::from_rgba8([r, g, b, 255]);
    let background = color(fill);
    if color(ink).contrast(background) >= minimum {
        ink
    } else {
        Rgb::from_hex(background.readable_ink().to_hex())
    }
}

/// Additional composer height in whole lines, estimated from the prompt
/// font's monospace advance. Stop scanning at the viewport's row limit.
pub fn composer_growth(draft: &str, width: f64, available: f64) -> u16 {
    use crate::tokens::{
        CHAT_COMPOSER_INPUT_INSET, CHAT_COMPOSER_MAX_ROWS, CHAT_COMPOSER_MIN_ROWS,
    };
    const LINE: u16 = crate::tokens::CHAT_COMPOSER_LINE_HEIGHT;
    let room = width - 2. * f64::from(CHAT_COMPOSER_INPUT_INSET);
    const NEON_ADVANCE_EM: f64 = 0.62;
    let columns = (room / (NEON_ADVANCE_EM * f64::from(APP_INPUT_TEXT_SIZE)))
        .floor()
        .max(1.);
    let mut used = 0.;
    let mut word = 0.;
    let mut rows = 1;
    let mut extra = 0;
    let mut chars = draft.chars().peekable();
    while let Some(ch) = chars.next() {
        if matches!(ch, '\r' | '\n') {
            if ch == '\r' {
                chars.next_if_eq(&'\n');
            }
            used = 0.;
            word = 0.;
        } else if ch.is_whitespace() {
            used += if ch == '\t' { 4. - used % 4. } else { 1. };
            word = 0.;
            if used <= columns {
                continue;
            }
            used = 1.;
        } else {
            used += 1.;
            word += 1.;
            if used <= columns {
                continue;
            }
            if word > columns {
                word = 1.;
            }
            used = word;
        }
        rows += 1;
        if rows > CHAT_COMPOSER_MIN_ROWS {
            if f64::from(extra + LINE) > available {
                break;
            }
            extra += LINE;
        }
        if rows == CHAT_COMPOSER_MAX_ROWS {
            break;
        }
    }
    extra
}
