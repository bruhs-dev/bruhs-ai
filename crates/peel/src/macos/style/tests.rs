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
