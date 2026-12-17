use bruhs_ui::{
    text::Prose,
    tokens::{ThemeFamily, ThemeMode},
};
use peel::{Font, Rgb, TextStyle, Theme};

macro_rules! face {
    ($name:literal) => {
        Font::Embedded(include_bytes!(concat!(
            "../../bruhs-desktop/assets/fonts/Monaspace",
            $name
        )))
    };
}

pub fn prose() -> Prose {
    prose_for(ThemeMode::Dark)
}

pub fn prose_for(mode: ThemeMode) -> Prose {
    let palette = ThemeFamily::Bruhs.palette(mode);
    Prose {
        palette,
        body: TextStyle {
            font: face!("Argon-Regular.otf"),
            foreground: Some(Rgb::from_hex(palette.text[1])),
            size: 13,
            ..TextStyle::default()
        },
        heading: face!("Xenon-Medium.otf"),
        strong: face!("Argon-SemiBold.otf"),
        emphasis: face!("Argon-Italic.ttf"),
        strong_emphasis: face!("Argon-MediumItalic.ttf"),
        code: face!("Neon-Regular.otf"),
    }
}

pub fn theme() -> Theme {
    theme_for(ThemeMode::Dark)
}

pub fn small_label() -> TextStyle {
    TextStyle {
        font: face!("ArgonTracked-Regular.ttf"),
        ..theme().secondary
    }
}

pub fn small_action() -> TextStyle {
    TextStyle {
        font: face!("ArgonTracked-Medium.ttf"),
        ..theme().secondary
    }
}

pub fn theme_for(mode: ThemeMode) -> Theme {
    let style = prose_for(mode);
    Theme {
        dark: mode == ThemeMode::Dark,
        window: Rgb::from_hex(style.palette.surface[0]),
        surface: Rgb::from_hex(style.palette.surface[1]),
        body: style.body,
        checks: Some(peel::CheckStyle {
            background: Rgb::from_hex(style.palette.surface[2]),
            border: Rgb::from_hex(style.palette.text[5]),
            selected: Rgb::from_hex(style.palette.accent[4]),
            mark: Rgb::from_hex(style.palette.surface[0]),
        }),
        selection: overlay(
            Rgb::from_hex(style.palette.surface[1]),
            Rgb::from_hex(style.palette.accent[4]),
            24,
        ),
        secondary: TextStyle {
            foreground: Some(Rgb::from_hex(style.palette.text[4])),
            size: 12,
            ..style.body
        },
        heading: TextStyle {
            font: style.heading,
            size: 16,
            foreground: Some(Rgb::from_hex(style.palette.text[0])),
            ..style.body
        },
    }
}

pub(crate) fn outline(theme: &Theme, background: Rgb) -> peel::ControlStyle {
    let ink = theme.heading.foreground.unwrap_or(background);
    peel::ControlStyle {
        text: TextStyle {
            size: 14,
            foreground: Some(ink),
            ..theme.body
        },
        radius: 8,
        border: Some(overlay(background, ink, 15)),
        ..Default::default()
    }
}

pub fn icon(path: &str, alt: &'static str) -> peel::SvgIcon {
    peel::SvgIcon {
        bytes: bruhs_ui::icons::load(path).expect("embedded Bruhs icon"),
        alt,
    }
}

/// Composite a translucent theme color over an opaque native surface.
pub fn overlay(Rgb(r, g, b): Rgb, Rgb(x, y, z): Rgb, percent: u8) -> Rgb {
    let alpha = u16::from(percent.min(100));
    let blend = |a, b| {
        u8::try_from((u16::from(a) * (100 - alpha) + u16::from(b) * alpha + 50) / 100)
            .expect("a weighted average of two channels fits u8")
    };
    Rgb(blend(r, x), blend(g, y), blend(b, z))
}

pub(crate) fn destructive<A>(key: peel::Key, label: &str, action: A) -> peel::View<A> {
    peel::button(key, label, action)
        .background(Rgb::from_hex(0xbf2a23))
        .corner_radius(6)
        .control_style(peel::ControlStyle {
            text: TextStyle {
                foreground: Some(Rgb::from_hex(0xfef2f2)),
                ..small_action()
            },
            ..Default::default()
        })
}
