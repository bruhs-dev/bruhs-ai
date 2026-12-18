use bruhs_ui::{
    text::Prose,
    tokens::{Palette, ThemeFamily, ThemeMode},
};
use peel::{Font, Rgb, TextStyle, Theme};
use serde::Deserialize;
use std::cell::Cell;

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod fixture;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Desktop {
    mode: ThemeMode,
    palette: Palette,
    sidebar: Option<Rgb>,
    field: Option<Rgb>,
    ring: Option<Rgb>,
}

thread_local! {
    static CURRENT: Cell<Desktop> = const { Cell::new(Desktop::builtin(ThemeMode::Dark, ThemeFamily::Bruhs)) };
}

impl Default for Desktop {
    fn default() -> Self {
        Self::builtin(ThemeMode::Dark, ThemeFamily::Bruhs)
    }
}

impl Desktop {
    const fn builtin(mode: ThemeMode, family: ThemeFamily) -> Self {
        Self {
            mode,
            palette: *family.palette(mode),
            sidebar: None,
            field: None,
            ring: None,
        }
    }

    pub(crate) fn with_custom_themes(mut self, library: Option<serde_json::Value>) -> Self {
        use bruhs_models::theme::{self, Mode, Role};
        let Some(serde_json::Value::Object(mut library)) = library else {
            return self;
        };
        let mode = Mode::from(self.mode);
        let key = match mode {
            Mode::Dark => "dark",
            Mode::Light => "light",
        };
        let (Some(serde_json::Value::String(id)), Some(serde_json::Value::Array(entries))) =
            (library.remove(key), library.remove("themes"))
        else {
            return self;
        };
        let reference = |mode: Mode| (*ThemeFamily::Bruhs.palette(mode.into())).into();
        let Some(file) = entries
            .into_iter()
            .filter_map(|entry| theme::Theme::read_value(entry, reference).ok())
            .map(|loaded| loaded.theme)
            .find(|file| file.id == id)
        else {
            return self;
        };
        let Some(tokens) = file.modes.get(&mode) else {
            return self;
        };
        let roles = theme::parse_tokens(tokens);
        self.palette = theme::resolve(&roles, &reference(mode)).into();
        let color = |role, background| {
            roles
                .get(&role)
                .map(|&rgba| Rgb::from_hex(theme::color::composite(rgba, background)))
        };
        self.sidebar = color(Role::Sidebar, self.palette.surface[0]);
        self.field = color(Role::Field, self.palette.surface[1]);
        self.ring = color(Role::Ring, self.palette.surface[1]);
        self
    }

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
        Self::builtin(mode, family)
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
    themed_prose(CURRENT.get().palette)
}

pub fn prose_for(mode: ThemeMode) -> Prose {
    themed_prose(*ThemeFamily::Bruhs.palette(mode))
}

pub(crate) fn sidebar() -> Rgb {
    let colors = CURRENT.get();
    colors
        .sidebar
        .unwrap_or_else(|| Rgb::from_hex(colors.palette.surface[1]))
}

pub(crate) fn composer() -> (Rgb, Rgb) {
    let colors = CURRENT.get();
    let surface = colors
        .field
        .unwrap_or_else(|| Rgb::from_hex(colors.palette.surface[1]));
    let ring = colors.ring.unwrap_or_else(|| {
        overlay(
            surface,
            Rgb(255, 255, 255),
            bruhs_ui::tokens::CHAT_COMPOSER_RING_PERCENT,
        )
    });
    (surface, ring)
}

fn themed_prose(palette: Palette) -> Prose {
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

pub use bruhs_ui::controls::overlay;

pub(crate) fn controls() -> bruhs_ui::controls::Controls {
    bruhs_ui::controls::Controls {
        prose: prose(),
        theme: theme(),
        small: small_action(),
    }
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
