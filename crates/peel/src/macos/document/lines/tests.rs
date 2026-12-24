use super::*;
use crate::{Paragraph, TextBuffer, TextStyle};
use objc2_foundation::NSSize;

#[test]
fn half_point_lines_keep_their_height_and_center_text_beside_emoji_and_gaps() {
    let style = TextStyle {
        size: 12,
        ..TextStyle::default()
    };
    let lines = ["let a = 1;", "let b = \"🍊\";", "", "日本", "let c = 3;"];
    let mut body = TextBuffer::default();
    let mut starts = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        body.set_paragraph(Some(Paragraph {
            line_height: 19,
            line_halves: 37,
            before: if i == 4 { 6 } else { 0 },
            after: if i == 4 { 9 } else { 0 },
            ..Paragraph::default()
        }));
        starts.push(body.snapshot().utf16_len());
        body.push_styled(&format!("{line}\n"), style);
    }
    body.set_paragraph(None);
    let end = body.snapshot().utf16_len();
    body.push_styled("Plain", style);

    let storage = NSTextStorage::new();
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(400., 0.));
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    let _lines = Lines::attach(&layout);
    crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);

    let place = |at| {
        let glyph = layout.glyphIndexForCharacterAtIndex(at);
        // SAFETY: Every index is inside the laid-out storage. No effective range is requested.
        let line = unsafe {
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
        };
        (line.origin.y, layout.locationForGlyphAtIndex(glyph).y)
    };
    let placed: Vec<_> = starts.iter().map(|at| place(*at)).collect();
    let tops: Vec<_> = placed.iter().map(|(y, _)| *y).collect();
    assert_eq!(tops, [0., 18.5, 37., 55.5, 74.]);
    assert_eq!(place(end).0, 74. + 6. + 18.5 + 9.);
    let font = crate::macos::style::font(style);
    let exact = (18.5 + font.ascender() + font.descender()) * 0.5;
    let center = placed[0].1;
    assert!((center - exact).abs() <= 0.25, "{center} is not {exact}");
    for (at, (_, baseline)) in placed.iter().enumerate() {
        let before = if at == 4 { 6. } else { 0. };
        assert_eq!(*baseline, center + before, "line {at}");
    }
}

#[test]
fn lifted_text_moves_up_by_half_points_without_changing_its_line() {
    let style = TextStyle {
        size: 13,
        ..TextStyle::default()
    };
    let mut body = TextBuffer::default();
    for lift_halves in 0..3 {
        body.set_paragraph(Some(Paragraph {
            line_halves: 48,
            lift_halves,
            ..Paragraph::default()
        }));
        body.push_styled("Row\n", style);
    }
    let storage = NSTextStorage::new();
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(400., 0.));
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    let _lines = Lines::attach(&layout);
    crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);
    let rows = [0, 4, 8].map(|at| {
        let glyph = layout.glyphIndexForCharacterAtIndex(at);
        // SAFETY: Every index is inside the laid-out storage. No effective range is requested.
        let line = unsafe {
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
        };
        (line.origin.y, layout.locationForGlyphAtIndex(glyph).y)
    });
    assert_eq!(rows.map(|row| row.0), [0., 24., 48.]);
    assert_eq!(rows[0].1 - rows[1].1, 0.5);
    assert_eq!(rows[0].1 - rows[2].1, 1.);
}

#[test]
fn document_space_splits_into_whole_points_around_the_text() {
    let layout = |top, bottom| crate::DocumentLayout {
        top,
        bottom,
        ..Default::default()
    };
    assert_eq!(space(layout(0, 0)), (0., 0.));
    for (top, bottom, extra) in [(12, 22, 0.), (22, 12, 0.), (12, 0, 0.), (12, 21, 1.)] {
        let (inset, offset) = space(layout(top, bottom));
        assert_eq!(inset.fract(), 0.);
        assert_eq!(inset + offset, f64::from(top));
        assert_eq!(inset - offset, f64::from(bottom) + extra);
    }
}
