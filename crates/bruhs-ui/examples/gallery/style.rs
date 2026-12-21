use bruhs_ui::{
    controls::Controls,
    text::Prose,
    tokens::{self, Palette},
};
use peel::{Font, Rgb, TextStyle, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Style {
    pub palette: Palette,
    pub gap: u16,
    pub inset: u16,
    pub radius: u16,
    pub height: u16,
    pub size: u16,
    pub title: u16,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            palette: tokens::BRUHS_LIGHT,
            gap: tokens::EMPTY_STATE_GAP,
            inset: tokens::CHAT_COMPOSER_INPUT_INSET,
            radius: tokens::CHAT_COMPOSER_RADIUS,
            height: tokens::CONTROL_HEIGHT,
            size: tokens::APP_INPUT_TEXT_SIZE,
            title: tokens::CHAT_HERO_SIZE,
        }
    }
}

impl Style {
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.strip_prefix("style ")?.split_ascii_whitespace();
        let mut s = Self::default();
        for color in s
            .palette
            .surface
            .iter_mut()
            .chain(&mut s.palette.text)
            .chain(&mut s.palette.accent)
        {
            *color = u32::from_str_radix(fields.next()?, 16)
                .ok()
                .filter(|n| *n <= 0xffffff)?;
        }
        for (value, valid) in [
            (&mut s.gap, 0..=24),
            (&mut s.inset, 0..=28),
            (&mut s.radius, 0..=32),
            (&mut s.height, 24..=54),
            (&mut s.size, 10..=20),
            (&mut s.title, 12..=28),
        ] {
            *value = fields.next()?.parse().ok().filter(|n| valid.contains(n))?;
        }
        fields.next().is_none().then_some(s)
    }

    pub fn controls(self) -> Controls {
        let font = Font::Embedded(include_bytes!(
            "../../../bruhs-desktop/assets/fonts/MonaspaceArgon-Regular.otf"
        ));
        let strong = Font::Embedded(include_bytes!(
            "../../../bruhs-desktop/assets/fonts/MonaspaceArgon-SemiBold.otf"
        ));
        let p = self.palette;
        let body = TextStyle {
            font,
            size: self.size,
            foreground: Some(Rgb::from_hex(p.text[0])),
            ..Default::default()
        };
        let small = TextStyle {
            size: self.size.saturating_sub(2),
            ..body
        };
        Controls {
            prose: Prose {
                palette: p,
                body,
                heading: strong,
                strong,
                emphasis: font,
                strong_emphasis: strong,
                code: font,
                layout: None,
            },
            theme: Theme {
                dark: false,
                window: Rgb::from_hex(p.surface[0]),
                surface: Rgb::from_hex(p.surface[1]),
                selection: Rgb::from_hex(p.surface[3]),
                checks: None,
                body,
                secondary: TextStyle {
                    foreground: Some(Rgb::from_hex(p.text[3])),
                    ..small
                },
                heading: TextStyle {
                    font: strong,
                    size: self.title,
                    ..body
                },
            },
            small,
        }
    }
}
