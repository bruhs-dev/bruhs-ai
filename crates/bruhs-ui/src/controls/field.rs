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

/// Theme colors for a composer's optional reasoning indicator.
#[derive(Clone, Copy, Debug)]
pub struct EffortIndicator {
    indicator: Rgb,
    track: Rgb,
}

impl EffortIndicator {
    pub fn new(palette: &Palette, fill: Rgb) -> Self {
        let indicator = readable(Rgb::from_hex(palette.text[2]), fill, 3.);
        let track = Rgb::from_hex(palette.surface[3]);
        let color = |Rgb(r, g, b): Rgb| Color::from_rgba8([r, g, b, 255]);
        let track = if color(track).contrast(color(indicator)) < 3. {
            overlay(fill, indicator, 20)
        } else {
            track
        };
        Self { indicator, track }
    }

    /// The compact reasoning indicator in the composer. Keep the text label
    /// for providers with more levels than can fit in a small control.
    pub fn bars(self, count: usize, filled: usize) -> Option<peel::LevelBars> {
        if !(1..=8).contains(&count) {
            return None;
        }
        Some(peel::LevelBars {
            count: u8::try_from(count).ok()?,
            filled: u8::try_from(filled.min(count)).ok()?,
            active: self.indicator,
            inactive: self.track,
            width: 2,
            gap: 1,
            first_height: 3,
            rise: 2,
            radius: 1,
        })
    }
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

/// Additional composer height in whole lines. Ask the native editor for
/// shaped lines on styled and Unicode drafts. Bound work on large pastes.
pub fn composer_growth<A>(
    input: &peel::View<A>,
    draft: &str,
    style: TextStyle,
    width: f64,
    available: f64,
) -> u16 {
    use crate::tokens::{
        CHAT_COMPOSER_INPUT_INSET, CHAT_COMPOSER_MAX_ROWS, CHAT_COMPOSER_MIN_ROWS,
    };
    const LINE: u16 = crate::tokens::CHAT_COMPOSER_LINE_HEIGHT;
    let room = width - 2. * f64::from(CHAT_COMPOSER_INPUT_INSET);
    if draft.is_empty() || available < f64::from(LINE) {
        return 0;
    }
    let mut limit = CHAT_COMPOSER_MIN_ROWS;
    let mut cap = 0;
    while limit < CHAT_COMPOSER_MAX_ROWS && f64::from(cap + LINE) <= available {
        limit += 1;
        cap += LINE;
    }
    let growth = |rows: usize| {
        u16::try_from(rows.saturating_sub(CHAT_COMPOSER_MIN_ROWS))
            .unwrap_or_default()
            .saturating_mul(LINE)
    };
    if let Some(lines) = input.presented_lines(room, limit) {
        return growth(lines);
    }
    if draft.len() <= 8192 && !draft.is_ascii() {
        if let Some(lines) = style.wrapped_lines(draft, room, limit) {
            return growth(lines);
        }
    }
    const NEON_ADVANCE_EM: f64 = 0.62;
    let columns = (room / (NEON_ADVANCE_EM * f64::from(style.size.max(1))))
        .floor()
        .max(1.);
    let mut used = 0.;
    let mut word = 0.;
    let mut rows = 1;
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
        if rows == limit {
            break;
        }
    }
    growth(rows)
}
