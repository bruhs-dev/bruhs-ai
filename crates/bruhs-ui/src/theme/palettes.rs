use super::ThemeMode;
use serde::{Deserialize, Serialize};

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
            Self::Grove => "Grove",
            Self::Ocean => "Ocean",
            Self::Ember => "Ember",
            Self::Iris => "Iris",
        }
    }
    pub const fn palette(self, mode: ThemeMode) -> &'static Palette {
        match (self, mode) {
            (Self::Bruhs, ThemeMode::Light) => &Palette {
                surface: [0xfaf6f1, 0xfffcf9, 0xe8dfd5, 0xdbcebf, 0xc7b6a5],
                text: [0x211b16, 0x302720, 0x44382e, 0x594a3e, 0x69594b, 0x806f60],
                accent: [0x5e2606, 0x773107, 0x893904, 0xa84209, 0xb94a0e, 0x83350b],
            },
            (Self::Bruhs, ThemeMode::Dark) => &Palette {
                surface: [0x141210, 0x1d1916, 0x2f2922, 0x443a2c, 0x594a36],
                text: [0xf5ede7, 0xede1d8, 0xdfcfc3, 0xc3afa1, 0xab998f, 0x8b7c74],
                accent: [0xfbe1cc, 0xf7c194, 0xf29e58, 0xec7f2c, 0xdf6815, 0xbd5310],
            },
            (Self::Grove, ThemeMode::Light) => &const { preset(0xfafbed, 0x122c23, 0x41650b) },
            (Self::Grove, ThemeMode::Dark) => &const { preset(0x0b1d19, 0xf6fbdc, 0xb4e45b) },
            (Self::Ocean, ThemeMode::Light) => &const { preset(0xf0faff, 0x102442, 0x00528b) },
            (Self::Ocean, ThemeMode::Dark) => &const { preset(0x061a30, 0xe2f8ff, 0x53d7fa) },
            (Self::Ember, ThemeMode::Light) => &const { preset(0xfff6ec, 0x36151a, 0xaa263a) },
            (Self::Ember, ThemeMode::Dark) => &const { preset(0x241013, 0xfff0dd, 0xff9f68) },
            (Self::Iris, ThemeMode::Light) => &const { preset(0xfaf5ff, 0x291347, 0x5d32aa) },
            (Self::Iris, ThemeMode::Dark) => &const { preset(0x14112b, 0xfbebff, 0xc5a2ff) },
        }
    }
}

const fn blend(base: u32, overlay: u32, percent: u32) -> u32 {
    let mut color = 0;
    let mut shift = 0;
    while shift < 24 {
        let from = (base >> shift) & 255;
        let to = (overlay >> shift) & 255;
        let channel = (from * (100 - percent) + to * percent + 50) / 100;
        color |= channel << shift;
        shift += 8;
    }
    color
}

const fn preset(canvas: u32, ink: u32, action: u32) -> Palette {
    Palette {
        surface: [
            canvas,
            blend(canvas, ink, 4),
            blend(canvas, ink, 8),
            blend(canvas, ink, 13),
            blend(canvas, ink, 19),
        ],
        text: [
            ink,
            blend(canvas, ink, 94),
            blend(canvas, ink, 87),
            blend(canvas, ink, 80),
            blend(canvas, ink, 72),
            blend(canvas, ink, 65),
        ],
        accent: [
            blend(action, ink, 80),
            blend(action, ink, 60),
            blend(action, ink, 43),
            blend(action, ink, 24),
            action,
            blend(action, canvas, 14),
        ],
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
mod tests {
    use super::{ThemeFamily, ThemeMode};

    fn luminance(rgb: u32) -> f64 {
        let [_, r, g, b] = rgb.to_be_bytes();
        let linear = |byte| {
            let channel = f64::from(byte) / 255.;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let a = luminance(a) + 0.05;
        let b = luminance(b) + 0.05;
        a.max(b) / a.min(b)
    }

    fn overlay(base: u32, color: u32, opacity: u32) -> u32 {
        let channel = |n: usize| {
            let a = u32::from(base.to_be_bytes()[n]);
            let b = u32::from(color.to_be_bytes()[n]);
            (a * (100 - opacity) + b * opacity + 50) / 100
        };
        channel(1) << 16 | channel(2) << 8 | channel(3)
    }

    #[test]
    fn theme_preset_contrast_covers_text_and_interaction_states() {
        for family in [
            ThemeFamily::Grove,
            ThemeFamily::Ocean,
            ThemeFamily::Ember,
            ThemeFamily::Iris,
        ] {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let palette = family.palette(mode);
                let [canvas, panel, card, ..] = palette.surface;
                let [_, soft, _, hover, primary, active] = palette.accent;
                let check = |ink, surface, minimum| {
                    let ratio = contrast(ink, surface);
                    assert!(
                        ratio >= minimum,
                        "{family:?} {mode:?} #{ink:06x} on #{surface:06x} ({ratio})"
                    );
                };
                for surface in [canvas, panel, card] {
                    for &ink in palette.text[..5].iter().chain(&palette.accent[..5]) {
                        check(ink, surface, 4.5);
                    }
                    check(palette.text[5], surface, 3.);
                }
                check(palette.text[5], canvas, 4.5);
                let pressed = overlay(primary, active, 50);
                assert_ne!(pressed, primary);
                assert_ne!(pressed, hover);
                check(canvas, pressed, 4.5);
                let (selection, soft_hover) = match mode {
                    ThemeMode::Light => (18, 22),
                    ThemeMode::Dark => (24, 25),
                };
                check(palette.text[3], overlay(panel, primary, selection), 4.5);
                check(soft, overlay(card, primary, soft_hover), 4.5);
            }
        }
    }

    #[test]
    fn theme_presets_have_distinct_choices_and_consistent_elevation() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let mut actions = std::collections::BTreeSet::new();
            for family in ThemeFamily::ALL {
                let p = family.palette(mode);
                assert!(actions.insert(p.accent[4]));
                if family != ThemeFamily::Bruhs {
                    let levels = p.surface.map(luminance);
                    assert!(
                        levels.windows(2).all(|pair| match mode {
                            ThemeMode::Dark => pair[1] > pair[0],
                            ThemeMode::Light => pair[1] < pair[0],
                        }),
                        "{family:?} {mode:?}"
                    );
                }
            }
        }
    }
}
