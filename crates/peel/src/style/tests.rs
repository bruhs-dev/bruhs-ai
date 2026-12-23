use super::*;

const THEME: TextStyle = TextStyle {
    font: Font::Monospace,
    size: 13,
    foreground: Some(Rgb(1, 2, 3)),
    background: None,
    underline: false,
    strikethrough: false,
};

#[test]
fn a_style_without_text_keeps_the_theme_font() {
    let named = ControlStyle {
        accessibility_label: Some("3 of 9 checks".into()),
        wrap_label: true,
        ..Default::default()
    };
    let text = |style: &ControlStyle| ControlStyle::text_or(Some(style), Some(THEME));
    assert!(text(&named) == Some(THEME));
    assert!(ControlStyle::text_or(None, Some(THEME)) == Some(THEME));
    assert!(ControlStyle::text_or(Some(&named), None) == Some(TextStyle::default()));
    let own = TextStyle {
        size: 20,
        ..Default::default()
    };
    assert!(
        text(&ControlStyle {
            text: own,
            ..named.clone()
        }) == Some(own)
    );
}

#[test]
fn only_a_name_keeps_a_titled_buttons_frame() {
    let named = ControlStyle {
        accessibility_label: Some("Delete meeting note".into()),
        ..Default::default()
    };
    assert!(named.keeps_frame("Delete"));
    assert!(!named.keeps_frame(""), "a bare hit target stays invisible");
    for styled in [
        ControlStyle {
            text: THEME,
            ..named.clone()
        },
        ControlStyle {
            radius: 6,
            ..named.clone()
        },
        ControlStyle {
            leading: true,
            ..named
        },
    ] {
        assert!(!styled.keeps_frame("Delete"));
    }
}
