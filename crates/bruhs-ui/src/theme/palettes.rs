use super::ThemeMode;
use serde::{Deserialize, Serialize};

#[path = "presets.rs"]
mod presets;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeFamily {
    Grove,
    Ocean,
    Ember,
    Iris,
    #[default]
    #[serde(other)]
    Bruhs,
}

/// Native surface, foreground and action ramps, ordered as the bruhs design tokens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette {
    pub surface: [u32; 5],
    pub text: [u32; 6],
    pub accent: [u32; 6],
}

impl ThemeFamily {
    pub const ALL: [Self; 5] = [
        Self::Bruhs,
        Self::Grove,
        Self::Ocean,
        Self::Ember,
        Self::Iris,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Bruhs => "Bruhs",
            Self::Grove => "Pandan",
            Self::Ocean => "Blueberry",
            Self::Ember => "Persimmon",
            Self::Iris => "Mangosteen",
        }
    }
    pub fn picker_key(self) -> &'static str {
        match self {
            Self::Bruhs => "Bruhs",
            Self::Grove => "Grove",
            Self::Ocean => "Ocean",
            Self::Ember => "Ember",
            Self::Iris => "Iris",
        }
    }
    pub const fn palette(self, mode: ThemeMode) -> &'static Palette {
        match (self, mode) {
            (Self::Bruhs, ThemeMode::Light) => &super::BRUHS_LIGHT,
            (Self::Bruhs, ThemeMode::Dark) => &Palette {
                surface: [0x141210, 0x1d1916, 0x2f2922, 0x443a2c, 0x594a36],
                text: [0xf5ede7, 0xede1d8, 0xdfcfc3, 0xc3afa1, 0xab998f, 0x8b7c74],
                accent: [0xfbe1cc, 0xf7c194, 0xf29e58, 0xec7f2c, 0xdf6815, 0xbd5310],
            },
            (Self::Grove, ThemeMode::Light) => &presets::PANDAN_LIGHT,
            (Self::Grove, ThemeMode::Dark) => &presets::PANDAN_DARK,
            (Self::Ocean, ThemeMode::Light) => &presets::BLUEBERRY_LIGHT,
            (Self::Ocean, ThemeMode::Dark) => &presets::BLUEBERRY_DARK,
            (Self::Ember, ThemeMode::Light) => &presets::PERSIMMON_LIGHT,
            (Self::Ember, ThemeMode::Dark) => &presets::PERSIMMON_DARK,
            (Self::Iris, ThemeMode::Light) => &presets::MANGOSTEEN_LIGHT,
            (Self::Iris, ThemeMode::Dark) => &presets::MANGOSTEEN_DARK,
        }
    }
}

#[test]
fn theme_preset_primary_hover_changes_the_fill() {
    for family in ThemeFamily::ALL {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let palette = family.palette(mode);
            assert_ne!(
                palette.accent[3], palette.accent[4],
                "primary hover has no color change for {family:?} {mode:?}"
            );
        }
    }
}

#[cfg(test)]
#[path = "palettes/tests.rs"]
mod tests;
