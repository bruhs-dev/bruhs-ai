use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSFont, NSFontAttributeName, NSView};
use objc2_foundation::{ns_string, NSAttributedString, NSDictionary, NSSize};

/// Device pixels per point of `view`, including the zoom of its parents.
pub fn scale(view: &NSView) -> f64 {
    view.window().map_or(2., |_| {
        view.convertSizeToBacking(NSSize::new(1., 1.)).height.abs()
    })
}

/// Natural height of one line of `font` in a label.
pub fn line(font: &NSFont) -> f64 {
    let font: &AnyObject = font;
    // SAFETY: The font matches its attribute key.
    unsafe {
        let attributes = NSDictionary::from_slices(&[NSFontAttributeName], &[font]);
        NSAttributedString::new_with_attributes(ns_string!("x"), &attributes)
    }
    .size()
    .height
}

/// Points from the top of a box `height` tall to the baseline of a line centered
/// in it by its exact metrics, on the nearest device pixel.
pub fn centered_baseline(font: &NSFont, height: f64, scale: f64) -> f64 {
    let exact = (height + font.ascender() + font.descender()) / 2.;
    (exact * scale - 0.5).ceil() / scale
}

pub(super) fn raise(font: &NSFont, height: f64, scale: f64) -> f64 {
    let baseline = centered_baseline(font, height, scale);
    let descent = line(font) - font.ascender().round();
    height - descent - baseline + 0.25 / scale
}
