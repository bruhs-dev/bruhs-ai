use super::*;
use crate::macos::ink;
use crate::Font;

// The sidebar's own face leaves space between lines; the system's does not.
const ARGON: Font = Font::Embedded(include_bytes!(
    "../../../../bruhs-desktop/assets/fonts/MonaspaceArgonTracked-Regular.ttf"
));

#[test]
fn a_section_header_centers_its_label_on_a_device_pixel() {
    // SAFETY: This test creates, draws and drops unmounted labels on its thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let looks = [ARGON, Font::Monospace].map(|face| [11, 12, 13].map(|size| (face, size)));
    for (face, size) in looks.concat() {
        let font = style::font(crate::TextStyle {
            font: face,
            size,
            ..Default::default()
        });
        let label = header_label(mtm);
        label.setFont(Some(&font));
        label.setStringValue(ns_string!("HHH"));
        let drawn = ink::row_bands(&ink::draw_at_2x(&label, 60, 20));
        let baseline = f64::from(drawn.last().expect("drawn label").1) / 2.;
        let frame = NSRect::new(NSPoint::new(0., 4.), NSSize::new(60., 32.));
        let above = frame.origin.y + frame.size.height - label_top(&font, frame, 2.);
        let rests = above + baseline;
        let centered = style::centered_baseline(&font, 32., 2.);
        assert!(
            (rests - centered).abs() < 0.01,
            "a {size} point label rests at {rests}, its center is {centered}"
        );
    }
}
