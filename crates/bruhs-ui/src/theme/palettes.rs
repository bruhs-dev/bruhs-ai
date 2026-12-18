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
                let [canvas, panel, card, floating, ..] = palette.surface;
                let [_, soft, _, hover, primary, active] = palette.accent;
                let check = |ink, surface, minimum| {
                    let ratio = contrast(ink, surface);
                    assert!(
                        ratio >= minimum,
                        "{family:?} {mode:?} #{ink:06x} on #{surface:06x} ({ratio})"
                    );
                };
                for surface in [canvas, panel, card, floating] {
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
                for surface in [canvas, panel, card, floating] {
                    check(soft, overlay(surface, primary, soft_hover), 4.5);
                }
            }
        }
    }

    #[test]
    fn theme_preset_accent_text_reads_on_card_and_canvas_given_or_derived() {
        use bruhs_models::theme::{color, derive, Role, Tokens};
        let mut measured = Vec::new();
        for family in ThemeFamily::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let palette = family.palette(mode);
                let [canvas, _, card, ..] = palette.surface;
                let [strong, _, text, _, fill, _] = palette.accent;
                let mut measure = |what: &str, ink: u32, surface: u32| {
                    let ratio = contrast(ink, surface);
                    measured.push((
                        ratio,
                        format!(
                            "{family:?} {mode:?} {what} #{ink:06x} on #{surface:06x} {ratio:.2}"
                        ),
                    ));
                };
                for (on, surface) in [("canvas", canvas), ("card", card)] {
                    measure(
                        &format!("palette accent-text-strong on {on}"),
                        strong,
                        surface,
                    );
                    measure(&format!("palette accent-text on {on}"), text, surface);
                }
                let css = |rgb: u32| format!("#{rgb:06x}");
                let default_accent_as_text = Tokens::from([
                    (Role::Canvas, css(canvas)),
                    (Role::AccentFill, css(fill)),
                    (Role::AccentTextStrong, css(fill)),
                    (Role::AccentText, css(fill)),
                ]);
                let derived = derive(mode.into(), &default_accent_as_text, &(*palette).into());
                let painted = |role: Role| {
                    color::over(color::Rgb::hex(canvas), &derived[&role])
                        .map(color::Rgb::to_hex)
                        .unwrap()
                };
                for (on, surface) in [("canvas", Role::Canvas), ("card", Role::SurfaceCard)] {
                    for role in [Role::AccentTextStrong, Role::AccentText] {
                        measure(
                            &format!("derived {} on {on}", role.id()),
                            painted(role),
                            painted(surface),
                        );
                    }
                }
            }
        }
        let unreadable: Vec<_> = measured
            .iter()
            .filter(|(ratio, _)| *ratio < 4.5)
            .map(|(_, line)| line.as_str())
            .collect();
        assert!(
            unreadable.is_empty(),
            "below 4.5:1:\n{}",
            unreadable.join("\n")
        );
    }

    #[test]
    fn theme_presets_share_bruhs_surfaces_and_text_with_distinct_actions() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let base = ThemeFamily::Grove.palette(mode);
            let mut actions = std::collections::BTreeSet::new();
            for family in ThemeFamily::ALL {
                let p = family.palette(mode);
                assert!(actions.insert(p.accent[4]));
                if family != ThemeFamily::Bruhs {
                    assert_eq!(p.surface, base.surface, "{family:?} {mode:?}");
                    assert_eq!(p.text, base.text, "{family:?} {mode:?}");
                }
            }
            let [canvas, panel, card, floating, hover] = base.surface.map(luminance);
            match mode {
                ThemeMode::Light => {
                    assert!(panel < canvas && canvas < card);
                    assert_eq!(card, floating);
                    assert!(hover < card);
                }
                ThemeMode::Dark => {
                    assert!(canvas < panel && panel < card && card < floating && floating < hover);
                }
            }
        }
    }
}
