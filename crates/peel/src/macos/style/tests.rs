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

fn text_bottom(view: &objc2_app_kit::NSView, height: u16) -> f64 {
    use crate::macos::ink;
    let drawn = ink::row_bands(&ink::draw_at_2x(view, 60, height));
    f64::from(drawn.last().expect("drawn text").1)
}

fn centered_baseline(font: &objc2_app_kit::NSFont, height: u16) -> f64 {
    (f64::from(height) + font.ascender() + font.descender() - 0.5).ceil()
}

#[test]
fn a_line_with_a_set_height_centers_its_exact_metrics_on_a_device_pixel() {
    use objc2_app_kit::{NSFont, NSTextField};
    use objc2_foundation::{MainThreadMarker, NSString};
    // SAFETY: This test creates, draws and drops unmounted labels on one thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let mut wrong = Vec::new();
    for size in [11., 12., 13., 14., 15., 16.] {
        let font = NSFont::monospacedSystemFontOfSize_weight(size, 0.);
        for height in [20, 21, 22, 24] {
            let text = NSString::from_str("HHH");
            let label = NSTextField::labelWithString(&text, mtm);
            label.setAttributedStringValue(&super::spaced(
                &text,
                &font,
                None,
                height.into(),
                &label,
            ));
            let bottom = text_bottom(&label, height);
            let expected = centered_baseline(&font, height);
            if bottom != expected {
                wrong.push((size, height, bottom, expected));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "baselines off their device pixel: {wrong:?}"
    );
}

#[test]
fn a_button_title_with_a_set_line_height_centers_its_exact_metrics() {
    use objc2_app_kit::{NSButton, NSFont, NSLineBreakMode, NSTextAlignment};
    use objc2_foundation::{MainThreadMarker, NSString};
    // SAFETY: This test creates, draws and drops unmounted buttons on one thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let mut wrong = Vec::new();
    for size in [12., 13., 14.] {
        let font = NSFont::monospacedSystemFontOfSize_weight(size, 0.);
        for height in [28, 32, 40] {
            let button = NSButton::new(mtm);
            button.setBordered(false);
            button.setTitle(&NSString::from_str("HHH"));
            button.setFont(Some(&font));
            button.setAlignment(NSTextAlignment::Left);
            button.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            super::center_title(&button, 20.);
            assert_eq!(button.title().to_string(), "HHH");
            let bottom = text_bottom(&button, height);
            let expected = centered_baseline(&font, height);
            if bottom != expected {
                wrong.push((size, height, bottom, expected));
            }
        }
    }
    assert!(wrong.is_empty(), "titles off their device pixel: {wrong:?}");
}

#[test]
fn spacing_moves_a_button_image_away_from_the_title_below_it() {
    use crate::macos::ink;
    use objc2_app_kit::{NSButton, NSCellImagePosition, NSFont};
    use objc2_foundation::{MainThreadMarker, NSString};
    // SAFETY: This test creates, draws and drops unmounted buttons on one thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let drawn = [0, 4, 9].map(|spacing| {
        let button = NSButton::new(mtm);
        button.setBordered(false);
        button.setTitle(&NSString::from_str("HHH"));
        button.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(14., 0.)));
        let image = super::svg_above(ink::SQUARE, true, 18, spacing);
        button.setImage(image.as_deref());
        button.setImageHugsTitle(true);
        button.setImagePosition(NSCellImagePosition::ImageAbove);
        ink::draw_at_2x(&button, 120, 100)
    });
    let gaps = drawn.each_ref().map(|image| {
        let rows = ink::row_bands(image);
        assert_eq!(rows.len(), 2, "expected an icon above a title: {rows:?}");
        assert_eq!(rows[0].1 - rows[0].0, 36, "the icon changed size");
        rows[1].0 - rows[0].1
    });
    assert_eq!(gaps[1] - gaps[0], 8, "gaps in pixels: {gaps:?}");
    assert_eq!(gaps[2] - gaps[0], 18, "gaps in pixels: {gaps:?}");
    for image in &drawn {
        let icon = ink::row_bands(image)[0];
        assert_eq!(
            ink::column_range(image, icon),
            (102, 138),
            "the icon is off center"
        );
    }
}

#[test]
fn short_labels_start_where_a_box_of_whole_points_does() {
    let left = super::before(100., 7.25);
    assert!((left - 92.).abs() < 0.001, "a count starts at {left}");
    let left = super::centered(14., 9.6);
    assert!((left - 2.).abs() < 0.001, "a monogram starts at {left}");
}
