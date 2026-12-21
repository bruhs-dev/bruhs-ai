use bruhs_models::num::ToIntSaturating;

#[derive(Clone, Copy)]
pub(super) struct Hsv {
    pub hue: f64,
    pub saturation: f64,
    pub brightness: f64,
}

impl Hsv {
    pub fn from_rgb([red, green, blue]: [u8; 3], prior_hue: f64) -> Self {
        let [r, g, b] = [red, green, blue].map(f64::from);
        let high = r.max(g).max(b);
        let span = high - r.min(g).min(b);
        let hue = if span == 0. {
            prior_hue
        } else if high == r {
            ((g - b) / span).rem_euclid(6.) / 6.
        } else if high == g {
            ((b - r) / span + 2.) / 6.
        } else {
            ((r - g) / span + 4.) / 6.
        };
        Self {
            hue,
            brightness: high / 255.,
            saturation: if high == 0. { 0. } else { span / high },
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        let h = self.hue * 6.;
        let c = self.brightness * self.saturation;
        let x = c * (1. - (h % 2. - 1.).abs());
        let channels = match h.to_u8_saturating() {
            0 | 6 => [c, x, 0.],
            1 => [x, c, 0.],
            2 => [0., c, x],
            3 => [0., x, c],
            4 => [x, 0., c],
            _ => [c, 0., x],
        };
        channels.map(|v| {
            ((self.brightness - c + v) * 255.)
                .round()
                .to_u8_saturating()
        })
    }
}

pub(super) fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let value = value.strip_prefix('#')?;
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(value, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

pub(super) fn parse_rgb(value: &str) -> Option<[u8; 3]> {
    let value = value.trim();
    let value = if value
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("rgb("))
    {
        value[4..].strip_suffix(')')?
    } else {
        value
    };
    let mut parts = value
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    let mut color = [0; 3];
    for component in &mut color {
        *component = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(color)
}
