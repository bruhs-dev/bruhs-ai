use super::*;

#[test]
fn dots_are_computed_once_per_size_gaze_and_eyes() {
    let style = FaceStyle {
        look_x: 0.3,
        ..FaceStyle::default()
    };
    let first = cached_dots(20.0, &style);
    // A colour change reuses the layout.
    let recoloured = FaceStyle {
        face_rgb: 0x12_34_56,
        ..style
    };
    assert!(Rc::ptr_eq(&first, &cached_dots(20.0, &recoloured)));
    assert_eq!(*first, bruh_dots_styled(20.0, &style));
    let turned = FaceStyle {
        look_x: -0.3,
        ..style
    };
    assert!(!Rc::ptr_eq(&first, &cached_dots(20.0, &turned)));
    assert!(!Rc::ptr_eq(&first, &cached_dots(48.0, &style)));
}
