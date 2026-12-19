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
    for (index, (&normal, &bright)) in LIGHT_ANSI_NORMAL.iter().zip(&LIGHT_ANSI_BRIGHT).enumerate()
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
