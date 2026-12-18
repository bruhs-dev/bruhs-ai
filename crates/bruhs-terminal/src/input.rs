//! Terminal dimensions, default colors and keyboard protocol shared by both clients.
use alacritty_terminal::{grid::Dimensions, term::TermMode};

pub const ANSI_NORMAL: [u32; 8] = [
    0x2a241d, 0xe57373, 0x8fcf8f, 0xe9c46a, 0x7fa7ff, 0xc99be0, 0x7fd1d1, 0xd9cdb9,
];
pub const ANSI_BRIGHT: [u32; 8] = [
    0x8a7b68, 0xff9a9a, 0xa8e6a8, 0xf5d78a, 0xa7cbff, 0xdbb9ec, 0xa0e6e6, 0xf6efe3,
];
pub const ANSI_DIM: [u32; 8] = [
    0x1f1a15, 0x9e5050, 0x628f62, 0xa08748, 0x5773b0, 0x8a6b9b, 0x579090, 0x968d80,
];
/// The normal ANSI colors on a light theme: each dark hue kept in OKLCH and
/// darkened until it reads on the light canvas, about 6:1.
pub const LIGHT_ANSI_NORMAL: [u32; 8] = [
    0x2a241d, 0xae2e38, 0x216c27, 0x765a07, 0x3258b7, 0x7b4993, 0x06696a, 0x988d7a,
];
/// The bright ANSI colors on a light theme: each dark hue kept in OKLCH and
/// darkened until it reads on the light canvas, about 4.6:1.
pub const LIGHT_ANSI_BRIGHT: [u32; 8] = [
    0x7c6e5b, 0xbe484f, 0x327f37, 0x8a6c09, 0x4871ac, 0x88619b, 0x127c7d, 0xd9cdb9,
];
pub const DEFAULT_FOREGROUND: u32 = 0xd9cdb9;
pub const CUBE_STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// Grid size handed to alacritty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// Bytes to send for a keystroke, or `None` when the terminal has no use for
/// it (⌘-chords, bare modifiers) and the workspace should see it instead.
pub fn key_bytes(
    key: &str,
    text: Option<&str>,
    shift: bool,
    alt: bool,
    control: bool,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let modifier = 1 + u8::from(shift) + (u8::from(alt) << 1) + (u8::from(control) << 2);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let plain = !shift && !alt && !control;
    let csi = |suffix: &str| {
        if plain {
            format!("\x1b[{suffix}").into_bytes()
        } else {
            let (num, letter) = suffix.split_at(suffix.len() - 1);
            let num = if num.is_empty() { "1" } else { num };
            format!("\x1b[{num};{}{letter}", modifier).into_bytes()
        }
    };
    let tilde = |code: u8| {
        if plain {
            format!("\x1b[{code}~").into_bytes()
        } else {
            format!("\x1b[{code};{}~", modifier).into_bytes()
        }
    };
    let arrow = |letter: &str| {
        if plain && app_cursor {
            format!("\x1bO{letter}").into_bytes()
        } else {
            csi(letter)
        }
    };
    let bytes = match key {
        "enter" => b"\r".to_vec(),
        "backspace" => {
            if alt {
                b"\x1b\x7f".to_vec()
            } else {
                b"\x7f".to_vec()
            }
        }
        "tab" => {
            if shift {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        "escape" => b"\x1b".to_vec(),
        "space" => {
            if control {
                vec![0]
            } else {
                b" ".to_vec()
            }
        }
        "up" => arrow("A"),
        "down" => arrow("B"),
        "right" => arrow("C"),
        "left" => arrow("D"),
        "home" => arrow("H"),
        "end" => arrow("F"),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => b"\x1bOP".to_vec(),
        "f2" => b"\x1bOQ".to_vec(),
        "f3" => b"\x1bOR".to_vec(),
        "f4" => b"\x1bOS".to_vec(),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        _ => {
            let mut chars = key.chars();
            let single = match (chars.next(), chars.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            };
            if control {
                let c = single?;
                let byte = match c.to_ascii_lowercase() {
                    c @ 'a'..='z' => c as u8 - b'a' + 1,
                    '[' | '3' => 0x1b,
                    '\\' | '4' => 0x1c,
                    ']' | '5' => 0x1d,
                    '^' | '6' => 0x1e,
                    '_' | '7' | '/' => 0x1f,
                    '@' | '2' => 0x00,
                    '?' | '8' => 0x7f,
                    _ => return None,
                };
                if alt {
                    vec![0x1b, byte]
                } else {
                    vec![byte]
                }
            } else if alt {
                let c = single?;
                let mut out = vec![0x1b];
                let typed = if shift { c.to_ascii_uppercase() } else { c };
                let mut buf = [0u8; 4];
                out.extend_from_slice(typed.encode_utf8(&mut buf).as_bytes());
                out
            } else if let Some(text) = text.filter(|t| !t.is_empty()) {
                text.as_bytes().to_vec()
            } else {
                let c = single?;
                let typed = if shift { c.to_ascii_uppercase() } else { c };
                let mut buf = [0u8; 4];
                typed.encode_utf8(&mut buf).as_bytes().to_vec()
            }
        }
    };
    Some(bytes)
}

/// Pasted text as the shell expects it: CR line endings, bracketed when the
/// program asked for it.
pub fn paste_bytes(text: &str, mode: TermMode) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if mode.contains(TermMode::BRACKETED_PASTE) {
        format!("\x1b[200~{normalized}\x1b[201~").into_bytes()
    } else {
        normalized.into_bytes()
    }
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    const DEFAULT_BRUHS_PALETTE_LIGHT_CANVAS_AND_PANEL: [u32; 2] = [0xfaf6f1, 0xfffcf9];

    const WCAG_2_2_TEXT_CONTRAST: f64 = 4.5;

    fn channels(color: u32) -> [f64; 3] {
        let [_, r, g, b] = color.to_be_bytes();
        [r, g, b].map(|c| f64::from(c) / 255.)
    }

    fn luminance(color: u32) -> f64 {
        let [r, g, b] = channels(color).map(|c| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(ink: u32) -> f64 {
        DEFAULT_BRUHS_PALETTE_LIGHT_CANVAS_AND_PANEL
            .iter()
            .map(|&canvas| {
                let (a, b) = (luminance(ink), luminance(canvas));
                (a.max(b) + 0.05) / (a.min(b) + 0.05)
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn hue(color: u32) -> f64 {
        let [r, g, b] = channels(color);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let delta = max - min;
        let sector = if max == r {
            ((g - b) / delta).rem_euclid(6.)
        } else if max == g {
            (b - r) / delta + 2.
        } else {
            (r - g) / delta + 4.
        };
        sector * 60.
    }

    #[test]
    fn light_ansi_colors_are_readable_distinct_and_follow_the_dark_hues() {
        for (index, (&normal, &bright)) in
            LIGHT_ANSI_NORMAL.iter().zip(&LIGHT_ANSI_BRIGHT).enumerate()
        {
            assert_ne!(normal, bright, "index {index}");
            if (1..=6).contains(&index) {
                assert!(
                    contrast(normal) >= WCAG_2_2_TEXT_CONTRAST,
                    "normal {index}: #{normal:06x}"
                );
                assert!(
                    contrast(bright) >= WCAG_2_2_TEXT_CONTRAST,
                    "bright {index}: #{bright:06x}"
                );
                assert!(
                    contrast(normal) > contrast(bright),
                    "bright {index} is the lighter step"
                );
                for (light, dark) in [(normal, ANSI_NORMAL[index]), (bright, ANSI_BRIGHT[index])] {
                    let drift = (hue(light) - hue(dark)).abs();
                    assert!(
                        drift.min(360. - drift) <= 10.,
                        "hue {index}: #{light:06x} vs #{dark:06x}"
                    );
                }
            }
        }
    }

    #[test]
    fn light_black_is_ink_and_bright_black_a_readable_gray() {
        assert!(contrast(LIGHT_ANSI_NORMAL[0]) >= 7.);
        assert!(contrast(LIGHT_ANSI_BRIGHT[0]) >= WCAG_2_2_TEXT_CONTRAST);
    }

    #[test]
    fn light_white_is_a_low_emphasis_gray_and_bright_white_stays_near_the_canvas() {
        assert!(contrast(LIGHT_ANSI_NORMAL[7]) >= 3.);
        assert!(contrast(LIGHT_ANSI_BRIGHT[0]) > contrast(LIGHT_ANSI_NORMAL[7]));
        assert!(contrast(LIGHT_ANSI_BRIGHT[7]) < 3.);
    }
}
