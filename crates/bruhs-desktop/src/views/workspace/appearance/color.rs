use bruhs_models::num::ToIntSaturating;

fn linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(v: f64) -> f64 {
    let v = v.clamp(0., 1.);
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Rgb(pub [f64; 3]);

impl Rgb {
    pub(super) const fn hex(value: u32) -> Self {
        Self([
            ((value >> 16) & 255) as f64,
            ((value >> 8) & 255) as f64,
            (value & 255) as f64,
        ])
    }

    pub(super) fn css(self) -> String {
        let [r, g, b] = self.0.map(|v| v.round().to_u8_saturating());
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    pub(super) fn mix(self, other: Self, amount: f64) -> Self {
        Self(std::array::from_fn(|i| {
            self.0[i] + (other.0[i] - self.0[i]) * amount
        }))
    }

    pub(super) fn rounded(self) -> Self {
        Self(self.0.map(|v| v.round().clamp(0., 255.)))
    }

    fn luminance(self) -> f64 {
        let [r, g, b] = self.0.map(|channel| linear(channel / 255.));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub(super) fn contrast(self, other: Self) -> f64 {
        let a = self.luminance() + 0.05;
        let b = other.luminance() + 0.05;
        a.max(b) / a.min(b)
    }

    pub(super) fn dark(self) -> bool {
        let level = self.luminance() + 0.05;
        1.05 / level >= level / 0.05
    }

    pub(super) fn readable_ink(self) -> Self {
        Self::hex(if self.dark() { 0xffffff } else { 0 })
    }

    pub(super) fn contrasting(self, background: Self, minimum: f64) -> Self {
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

pub(super) fn source_color(value: &str) -> Option<(Rgb, f64)> {
    let value = value.trim();
    let hex = value.strip_prefix('#').unwrap_or(value);
    if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let size = if hex.len() <= 4 { 1 } else { 2 };
        let mut bytes = [255u8; 4];
        for (i, chunk) in hex.as_bytes().chunks(size).enumerate() {
            let v = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
            bytes[i] = if size == 1 { v * 17 } else { v };
        }
        return Some((
            Rgb([bytes[0], bytes[1], bytes[2]].map(f64::from)),
            f64::from(bytes[3]) / 255.,
        ));
    }
    let body = value.strip_prefix("color(")?.strip_suffix(')')?.trim();
    let (space, components) = body.split_once(char::is_whitespace)?;
    let (channels, alpha) = components.split_once('/').unwrap_or((components, "1"));
    let number = |s: &str| {
        let s = s.trim();
        let v = if let Some(p) = s.strip_suffix('%') {
            p.parse::<f64>().ok()? / 100.
        } else {
            s.parse().ok()?
        };
        v.is_finite().then_some(v)
    };
    let mut channels = channels.split_whitespace();
    let rgb = [
        number(channels.next()?)?,
        number(channels.next()?)?,
        number(channels.next()?)?,
    ];
    if channels.next().is_some() {
        return None;
    }
    let rgb = if space.eq_ignore_ascii_case("srgb") {
        rgb
    } else if space.eq_ignore_ascii_case("display-p3") {
        let [r, g, b] = rgb.map(linear);
        [
            1.2249401762805 * r - 0.2249401762805 * g,
            -0.042056961239 * r + 1.042056961239 * g,
            -0.0196375547643 * r - 0.0786360655012 * g + 1.0982736202656 * b,
        ]
        .map(encoded)
    } else {
        return None;
    };
    Some((Rgb(rgb.map(|v| v * 255.)), number(alpha)?.clamp(0., 1.)))
}
