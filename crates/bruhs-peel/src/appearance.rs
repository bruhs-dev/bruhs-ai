use bruhs_ui::{
    text::Prose,
    tokens::{ThemeFamily, ThemeMode},
};
use peel::{Font, Rgb, TextStyle, Theme};
use serde::Deserialize;
use std::cell::Cell;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Desktop {
    mode: ThemeMode,
    family: ThemeFamily,
}

thread_local! {
    static CURRENT: Cell<Desktop> = const { Cell::new(Desktop {
        mode: ThemeMode::Dark,
        family: ThemeFamily::Bruhs,
    }) };
}

impl Desktop {
    pub(crate) fn from_saved(value: &serde_json::Value) -> Self {
        let mode = match value.get("scheme") {
            Some(serde_json::Value::String(id)) if id == "light" => ThemeMode::Light,
            Some(serde_json::Value::String(id)) if id == "dark" => ThemeMode::Dark,
            Some(serde_json::Value::String(id)) if id == "system" => Self::system_mode(),
            None if value.is_object() => Self::system_mode(),
            _ => return Self::default(),
        };
        let key = match mode {
            ThemeMode::Light => "light_theme",
            ThemeMode::Dark => "dark_theme",
        };
        let family = value
            .get(key)
            .and_then(|value| ThemeFamily::deserialize(value).ok())
            .unwrap_or_default();
        Self { mode, family }
    }

    fn system_mode() -> ThemeMode {
        #[cfg(target_os = "macos")]
        if peel::system_dark() == Some(false) {
            return ThemeMode::Light;
        }
        ThemeMode::Dark
    }

    #[must_use]
    pub(crate) fn enter(self) -> impl Drop {
        struct Restore(Desktop, std::marker::PhantomData<*const ()>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.set(self.0);
            }
        }
        Restore(CURRENT.replace(self), std::marker::PhantomData)
    }
}

macro_rules! face {
    ($name:literal) => {
        Font::Embedded(include_bytes!(concat!(
            "../../bruhs-desktop/assets/fonts/Monaspace",
            $name
        )))
    };
}

pub fn prose() -> Prose {
    let desktop = CURRENT.get();
    themed_prose(desktop.family, desktop.mode)
}

pub fn prose_for(mode: ThemeMode) -> Prose {
    themed_prose(ThemeFamily::Bruhs, mode)
}

fn themed_prose(family: ThemeFamily, mode: ThemeMode) -> Prose {
    let palette = family.palette(mode);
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
    colors(CURRENT.get().mode, prose())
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
    colors(mode, prose_for(mode))
}

fn colors(mode: ThemeMode, style: Prose) -> Theme {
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
