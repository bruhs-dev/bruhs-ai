use super::button_insets;
use crate::ControlStyle;

#[test]
fn image_padding_and_trailing_accessories_share_the_requested_inset() {
    assert_eq!(button_insets(None), (0, 0));
    let style = ControlStyle {
        svg: Some(b"icon"),
        text_padding: Some((6, 0)),
        ..Default::default()
    };
    assert_eq!(button_insets(Some(&style)), (6, 6));
}

#[test]
fn leading_text_keeps_its_padding_when_the_icon_is_absent() {
    let style = ControlStyle {
        leading: true,
        text_padding: Some((6, 0)),
        accessory: Some((b"chevron", 12)),
        ..Default::default()
    };
    assert_eq!(
        button_insets(Some(&style)),
        (6, 6),
        "the leading button label touched the edge of its badge"
    );
}
