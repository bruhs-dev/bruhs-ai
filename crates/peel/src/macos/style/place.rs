use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSFontAttributeName};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

fn whole_point_width(drawn: f64) -> f64 {
    drawn.ceil()
}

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

pub fn before(end: f64, width: f64) -> f64 {
    end - whole_point_width(width)
}

pub fn centered(room: f64, width: f64) -> f64 {
    (room - whole_point_width(width)) / 2.
}
