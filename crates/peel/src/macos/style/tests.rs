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
    use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(60., height.into()));
    view.setFrame(frame);
    let (wide, tall) = (120, height * 2);
    // SAFETY: AppKit allocates the planes for this 8-bit RGBA bitmap.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            <NSBitmapImageRep as objc2::AnyThread>::alloc(), std::ptr::null_mut(),
            wide, usize::from(tall).cast_signed(), 8, 4, true, false, NSDeviceRGBColorSpace, wide * 4, 32,
        )
    }
    .expect("bitmap");
    bitmap.setSize(frame.size);
    view.cacheDisplayInRect_toBitmapImageRep(frame, &bitmap);
    // SAFETY: The bitmap owns 480 initialized bytes for each row.
    let pixels =
        unsafe { std::slice::from_raw_parts(bitmap.bitmapData(), 480 * usize::from(tall)) };
    let ink = |row: u16| {
        pixels[usize::from(row) * 480..][..480]
            .iter()
            .skip(3)
            .step_by(4)
            .any(|a| *a > 100)
    };
    f64::from((0..tall).rev().find(|row| ink(*row)).expect("drawn text") + 1)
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
