//! sRGB color math for themes: mixing, compositing and WCAG contrast.

use crate::num::ToIntSaturating;

fn linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn encoded(v: f64) -> f64 {
    let v = v.clamp(0., 1.);
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}

pub(super) fn to_linear(v: f64) -> f64 {
    linear(v)
}

/// An opaque sRGB color with channels in `0..=255`, kept as floats so mixes
/// round once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub [f64; 3]);

impl Rgb {
    pub const WHITE: Self = Self([255.; 3]);
    pub const BLACK: Self = Self([0.; 3]);

    /// `0xRRGGBB`.
    #[must_use]
    pub fn hex(value: u32) -> Self {
        Self([16, 8, 0].map(|shift| f64::from((value >> shift) & 255)))
    }

    #[must_use]
    pub fn from_rgba8([r, g, b, _]: [u8; 4]) -> Self {
        Self([r, g, b].map(f64::from))
    }

    /// `0xRRGGBB`, rounded.
    #[must_use]
    pub fn to_hex(self) -> u32 {
        let [r, g, b] = self.0.map(|v| u32::from(v.round().to_u8_saturating()));
        r << 16 | g << 8 | b
    }

    /// `#rrggbb`.
    #[must_use]
    pub fn css(self) -> String {
        format!("#{:06x}", self.to_hex())
    }

    /// `#rrggbbaa`, or `#rrggbb` when `alpha` is opaque.
    #[must_use]
    pub fn css_alpha(self, alpha: f64) -> String {
        let a = (alpha.clamp(0., 1.) * 255.).round().to_u8_saturating();
        if a == 255 {
            self.css()
        } else {
            format!("{}{a:02x}", self.css())
        }
    }

    /// `self` moved toward `other`: `amount` 0 is `self`, 1 is `other`.
    #[must_use]
    pub fn mix(self, other: Self, amount: f64) -> Self {
        Self(std::array::from_fn(|i| {
            self.0[i] + (other.0[i] - self.0[i]) * amount
        }))
    }

    #[must_use]
    pub fn rounded(self) -> Self {
        Self(self.0.map(|v| v.round().clamp(0., 255.)))
    }

    /// WCAG relative luminance.
    #[must_use]
    pub fn luminance(self) -> f64 {
        let [r, g, b] = self.0.map(|channel| linear(channel / 255.));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// WCAG contrast ratio, from 1 to 21.
    #[must_use]
    pub fn contrast(self, other: Self) -> f64 {
        let a = self.luminance() + 0.05;
        let b = other.luminance() + 0.05;
        a.max(b) / a.min(b)
    }

    /// Whether white text reads better on this color than black text.
    #[must_use]
    pub fn dark(self) -> bool {
        let level = self.luminance() + 0.05;
        1.05 / level >= level / 0.05
    }

    /// White on a dark color, black on a light one.
    #[must_use]
    pub fn readable_ink(self) -> Self {
        if self.dark() {
            Self::WHITE
        } else {
            Self::BLACK
        }
    }

    /// This color, or the nearest color on the way to the background's
    /// readable ink that reaches `minimum` contrast against `background`.
    #[must_use]
    pub fn contrasting(self, background: Self, minimum: f64) -> Self {
        let background = background.rounded();
        let requested = self.rounded();
        if requested.contrast(background) >= minimum {
            return requested;
        }
        let endpoint = background.readable_ink();
        let shade = |step: u8| requested.mix(endpoint, f64::from(step) / 255.).rounded();
        let (mut fail, mut pass) = (0u8, 255u8);
        while pass - fail > 1 {
            let mid = fail.midpoint(pass);
            if shade(mid).contrast(background) >= minimum {
                pass = mid;
            } else {
                fail = mid;
            }
        }
        shade(pass)
    }
}

/// A parsed CSS color literal: its color and straight alpha in `0..=1`.
#[must_use]
pub fn parse(literal: &str) -> Option<(Rgb, f64)> {
    let [r, g, b, a] = crate::css_color::parse(literal).ok()?.to_rgba8();
    Some((Rgb::from_rgba8([r, g, b, a]), f64::from(a) / 255.))
}

/// `literal` painted over `background`, as the eye sees it.
#[must_use]
pub fn over(background: Rgb, literal: &str) -> Option<Rgb> {
    parse(literal).map(|(rgb, alpha)| background.mix(rgb, alpha).rounded())
}

/// Bytes `[r, g, b, a]` painted over the opaque `background`, rounding as
/// the native palette always has.
#[must_use]
pub fn composite([r, g, b, a]: [u8; 4], background: u32) -> u32 {
    let channel = |value: u8, shift: u32| {
        (u32::from(value) * u32::from(a) + ((background >> shift) & 255) * u32::from(255 - a) + 127)
            / 255
    };
    channel(r, 16) << 16 | channel(g, 8) << 8 | channel(b, 0)
}
