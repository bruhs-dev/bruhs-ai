use super::*;

fn rgba(s: &str) -> [u8; 4] {
    parse(s).unwrap_or_else(|e| panic!("{s:?}: {e}")).to_rgba8()
}

#[test]
fn keywords_and_hex() {
    assert_eq!(rgba("transparent"), [0, 0, 0, 0]);
    assert_eq!(rgba("  RebeccaPurple\n"), [102, 51, 153, 255]);
    assert_eq!(rgba("lightgoldenrodyellow"), [250, 250, 210, 255]);
    assert_eq!(rgba("#ff0"), [255, 255, 0, 255]);
    assert_eq!(rgba("#F0E8"), [255, 0, 238, 136]);
    assert_eq!(rgba("#12345678"), [0x12, 0x34, 0x56, 0x78]);
    assert_eq!(rgba("add"), [0xaa, 0xdd, 0xdd, 255]);
    assert_eq!(rgba("bada55"), [0xba, 0xda, 0x55, 255]);
    assert_eq!(parse("#12345"), Err(ParseColorError::InvalidHex));
    assert_eq!(parse("#"), Err(ParseColorError::InvalidHex));
    assert_eq!(parse("#red"), Err(ParseColorError::InvalidHex));
    assert_eq!(parse(""), Err(ParseColorError::Unrecognized));
    assert_eq!(parse("redd"), Err(ParseColorError::Unrecognized));
    assert_eq!(NAMED_COLORS.len(), 148);
}

#[test]
fn functional_rgb_and_hues() {
    assert_eq!(rgba("rgb(255, 0, 0)"), [255, 0, 0, 255]);
    assert_eq!(rgba("RGBA (0 128 255 / 50%)"), [0, 128, 255, 128]);
    assert_eq!(rgba("rgb(300 -5 1e2 2)"), [255, 0, 100, 255]);
    assert_eq!(rgba("rgb(100%,50%,0%,.25)"), [255, 128, 0, 64]);
    assert_eq!(rgba("rgb(none none none / none)"), [0, 0, 0, 0]);
    assert_eq!(rgba("hsl(360deg,100%,50%)"), [255, 0, 0, 255]);
    assert_eq!(rgba("hsl(120 100 25)"), [0, 128, 0, 255]);
    assert_eq!(rgba("hsl(0.5turn 100% 50%)"), [0, 255, 255, 255]);
    assert_eq!(rgba("hsl(-400grad 100% 50%)"), [255, 0, 0, 255]);
    assert_eq!(rgba("hwb(0 0% 0%)"), [255, 0, 0, 255]);
    assert_eq!(rgba("hwb(0 60% 60%)"), [128, 128, 128, 255]);
    assert_eq!(rgba("hsv(240 100% 100%)"), [0, 0, 255, 255]);
    for bad in [
        "rgb(1 2)",
        "rgb(1,,2,3)",
        "rgb(1 2 3 4 5)",
        "rgb(inf 0 0)",
        "rgb(1x 0 0)",
    ] {
        assert_eq!(parse(bad), Err(ParseColorError::InvalidArguments), "{bad}");
    }
    assert_eq!(parse("rgbx(1 2 3)"), Err(ParseColorError::UnknownFunction));
}

#[test]
fn lab_family_and_color_spaces() {
    assert_eq!(rgba("lab(50 0 0)"), [119, 119, 119, 255]);
    assert_eq!(rgba("lab(100% 0 0)"), [255, 255, 255, 255]);
    assert_eq!(rgba("lch(0 0 0)"), [0, 0, 0, 255]);
    assert_eq!(rgba("oklab(1 0 0)"), [255, 255, 255, 255]);
    assert_eq!(rgba("oklch(62.8% 0.2577 29.23)"), [255, 0, 0, 255]);
    assert_eq!(rgba("color(srgb 1 0.5 0)"), [255, 128, 0, 255]);
    assert_eq!(rgba("color(srgb-linear 1 0 0)"), [255, 0, 0, 255]);
    for space in [
        "srgb",
        "srgb-linear",
        "a98-rgb",
        "display-p3",
        "display-p3-linear",
        "prophoto-rgb",
        "rec2020",
    ] {
        assert_eq!(
            rgba(&format!("color({space} 1 1 1)")),
            [255, 255, 255, 255],
            "{space}"
        );
        assert_eq!(
            rgba(&format!("color({space} 0 0 0 / 0.5)")),
            [0, 0, 0, 128],
            "{space}"
        );
    }
    assert_eq!(rgba("color(xyz 0.9505 1 1.089)"), [255, 255, 255, 255]);
    assert_eq!(rgba("color(xyz-d50 0.9642 1 0.8252)"), [255, 255, 255, 255]);
    assert_eq!(
        parse("color(lab 1 2 3)"),
        Err(ParseColorError::InvalidArguments)
    );
}

#[test]
fn relative_colors_and_calc() {
    assert_eq!(rgba("rgb(from red r g b)"), [255, 0, 0, 255]);
    assert_eq!(rgba("rgb(from red b r g / 50%)"), [0, 255, 0, 128]);
    assert_eq!(
        rgba("rgb(from #102030 calc(r * 2) calc((g + 2) / 2 - -1) none)"),
        [32, 18, 0, 255]
    );
    assert_eq!(rgba("hsl(from red calc(h + 120) s l)"), [0, 255, 0, 255]);
    assert_eq!(
        rgba("color(from red srgb calc(1 / 1e50) g b / alpha)"),
        [0, 0, 0, 255]
    );
    assert_eq!(
        rgba("rgb(from rgb(from blue b g r) r g b / calc(alpha / 4))"),
        [255, 0, 0, 64]
    );
    assert_eq!(rgba("rgb(from red calc(-2 * -3e1) 0 0)"), [60, 0, 0, 255]);
    for bad in [
        "rgb(from red r g)",
        "rgb(from red r,g,b)",
        "rgb(from red x g b)",
        "rgb(from red calc(1 +) g b)",
        "rgb(from red calc(1e39 - 1e39) g b)",
        "rgb(form red r g b)",
        "rgb(from nope r g b)",
    ] {
        assert_eq!(parse(bad), Err(ParseColorError::InvalidArguments), "{bad}");
    }
}

#[test]
fn nesting_limits() {
    let nest = |levels: usize| {
        let mut s = String::from("red");
        for _ in 0..levels {
            s = format!("rgb(from {s} r g b)");
        }
        s
    };
    assert!(parse(&nest(32)).is_ok());
    assert!(parse(&nest(33)).is_err());

    let parens = |levels: usize| {
        format!(
            "rgb(from red calc({}1{}) g b)",
            "(".repeat(levels),
            ")".repeat(levels)
        )
    };
    assert!(parse(&parens(65)).is_ok());
    assert!(parse(&parens(66)).is_err());
}

#[test]
fn to_rgba8_saturates() {
    let c = Color {
        r: -3.0,
        g: 7.0,
        b: f32::NAN,
        a: 0.5,
    };
    assert_eq!(c.to_rgba8(), [0, 255, 0, 128]);
}
