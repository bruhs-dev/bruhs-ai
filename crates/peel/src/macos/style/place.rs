use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSFontAttributeName};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

/// Whole points that hold a line drawn `drawn` points wide. Text starts at the
/// left edge of this box, so a centered or right-aligned label starts there too.
fn text_box(drawn: f64) -> f64 {
    drawn.ceil()
}

/// Exact width of one line of `text` in the font of `style`.
pub fn text_width(text: &str, style: crate::TextStyle) -> f64 {
    let font = super::font(style);
    let font: &AnyObject = &font;
    // SAFETY: The font matches its attribute key.
    unsafe {
        let attributes = NSDictionary::from_slices(&[NSFontAttributeName], &[font]);
        NSAttributedString::new_with_attributes(&NSString::from_str(text), &attributes)
    }
    .size()
    .width
}

/// Left edge of a line drawn `width` wide that ends at `end`.
pub fn before(end: f64, width: f64) -> f64 {
    end - text_box(width)
}

/// Left edge of a line drawn `width` wide in the middle of `room`.
pub fn centered(room: f64, width: f64) -> f64 {
    (room - text_box(width)) / 2.
}
