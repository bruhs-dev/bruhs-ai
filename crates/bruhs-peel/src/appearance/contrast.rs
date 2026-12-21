use bruhs_models::theme::color::Rgb;
use bruhs_ui::tokens::Palette;

pub(super) fn read(value: Option<&serde_json::Value>) -> u8 {
    if !cfg!(target_os = "macos") {
        return 100;
    }
    value
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u8::try_from(value).ok())
        .unwrap_or(100)
        .clamp(50, 200)
}

pub(super) fn palette(palette: Palette, percent: u8) -> Palette {
    if percent == 100 {
        return palette;
    }
    let tone = |value| {
        let color = Rgb::hex(value);
        let [r, g, b] = color.0;
        let lightness = (r.min(g).min(b) + r.max(g).max(b)) / 510.;
        if lightness == 0. || lightness == 1. {
            return value;
        }
        let distance = 2. * lightness.min(1. - lightness);
        let scale = distance.powf(f64::from(percent) / 100. - 1.);
        let pole = if lightness < 0.5 {
            Rgb::BLACK
        } else {
            Rgb::WHITE
        };
        pole.mix(color, scale).to_hex()
    };
    Palette {
        surface: palette.surface.map(tone),
        text: palette.text.map(tone),
        accent: palette.accent.map(tone),
    }
}
