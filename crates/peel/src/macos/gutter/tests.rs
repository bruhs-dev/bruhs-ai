use super::*;
use crate::{TextBuffer, TextStyle};
use objc2_app_kit::NSLayoutManager;

#[test]
fn a_paired_line_number_moves_as_far_as_the_text_beside_it() {
    let style = TextStyle {
        font: crate::Font::Monospace,
        size: 12,
        ..TextStyle::default()
    };
    let mut body = TextBuffer::default();
    body.push_styled("-a\n+b\n", style);
    let pairs = [[Some(1), None], [None, Some(1)]];
    let text = body.snapshot().with_paired_lines(style, &pairs, &[], &[0]);
    let numbers = text.line_numbers().expect("numbers");
    let storage = NSTextStorage::new();
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(400., 0.));
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    crate::macos::apple_text::update(&storage, &text, None, None);
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setFirstLineHeadIndent(76.);
    paired_layout(&storage, numbers, &paragraph);
    layout.ensureLayoutForTextContainer(&container);
    let [left, right] = [0, 1].map(|line| {
        let glyph = layout.glyphIndexForCharacterAtIndex(numbers.lines[line].utf16);
        // SAFETY: The glyph is laid out and no range is requested.
        let row = unsafe {
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
        };
        row.origin.x + layout.locationForGlyphAtIndex(glyph).x
    });
    let moved = cell_offset(&container, 1) - cell_offset(&container, 0);
    assert!(
        (moved - (right - left)).abs() < 1.,
        "the number moved {moved} points and its text {}",
        right - left
    );
}
