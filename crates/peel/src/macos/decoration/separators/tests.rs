use super::super::*;
use super::{decode, encode, rect};
use crate::{Separator, TextBuffer, TextStyle};
use objc2::AllocAnyThread;

#[test]
fn a_card_keeps_equal_padding_and_its_lines_when_text_follows() {
    let line = |inset, offset| Separator {
        color: Rgb(39, 34, 29),
        inset,
        end_inset: 6,
        offset,
    };
    let part = Paragraph {
        inset: 30,
        end_inset: 20,
        line_height: 18,
        line_halves: 36,
        decoration: Some(TextDecoration::Background {
            color: Rgb(20, 18, 16),
            radius: 8,
            padding_x: 13,
            padding_y: 9,
            border: None,
        }),
        ..Paragraph::default()
    };
    let title = Paragraph {
        before: 22,
        separator: Some(line(5, -22)),
        ..part
    };
    let gap = Paragraph {
        line_height: 13,
        line_halves: 26,
        separator: Some(line(17, 4)),
        ..part
    };
    assert_eq!(decode(&encode(&title).unwrap()), title.separator);
    assert_eq!(encode(&part), None);

    let style = TextStyle {
        size: 12,
        ..TextStyle::default()
    };
    let mut body = TextBuffer::default();
    body.push_styled("Ran cargo\n", style);
    let start = body.snapshot().utf16_len();
    for (text, layout) in [
        ("$ cargo test\n", title),
        ("\n", gap),
        ("one\n", part),
        ("two", Paragraph { after: 24, ..part }),
    ] {
        body.set_paragraph(Some(layout));
        body.push_styled(text, style);
    }
    let end = body.snapshot().utf16_len();
    body.push_styled("\n", style);
    body.set_paragraph(None);
    body.push_styled("Next", style);
    let storage = NSTextStorage::new();
    let layout = NSLayoutManager::new();
    let lines = crate::macos::document::lines::Lines::attach(&layout);
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(400., 0.));
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);
    let geometry = Geometry {
        storage: &storage,
        layout: &layout,
        container: &container,
        origin: NSPoint::new(7., 11.),
    };
    let found = runs(&storage, NSRange::new(0, storage.length()));
    let [(range, shape)] = found[..] else {
        panic!("one card, found {found:?}")
    };
    assert_eq!(
        (range.location, content(&storage, range).length),
        (start, end - start)
    );
    let (card, _) = geometry.rect(shape, content(&storage, range)).unwrap();
    let above = rect(&geometry, start, line(5, -22));
    let inside = rect(&geometry, start + 13, line(17, 4));
    assert_eq!(card.size.height, 9. + 18. + 13. + 36. + 9.);
    assert_eq!(card.origin.y - above.origin.y, 13.);
    assert_eq!(inside.origin.y - card.origin.y, 31.);
    let padding = container.lineFragmentPadding();
    assert_eq!(above.origin.x, 7. + padding + 5.);
    assert_eq!(above.size, NSSize::new(400. - 2. * padding - 11., 1.));
    drop(lines);
}
