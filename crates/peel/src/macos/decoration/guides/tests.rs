use super::super::*;
use super::{decode, encode, rect};
use crate::{Guide, TextBuffer, TextStyle};
use objc2::AllocAnyThread;

#[test]
fn guides_meet_between_rows_and_leave_the_text_alone() {
    let guide = |above, below| Guide {
        color: Rgb(39, 34, 29),
        inset: 12,
        above,
        below,
    };
    let row = |guides| Paragraph {
        inset: 40,
        line_height: 24,
        line_halves: 48,
        before: 3,
        after: 4,
        guides,
        ..Paragraph::default()
    };
    let first = row([Some(guide(3, 4)), Some(guide(0, 0))]);
    let last = row([Some(guide(3, 3)), None]);
    assert!(decode(&encode(&first).unwrap()).eq(first.guides.into_iter().flatten()));
    assert_eq!(encode(&row([None, None])), None);

    let style = TextStyle {
        size: 13,
        ..TextStyle::default()
    };
    let mut body = TextBuffer::default();
    body.set_paragraph(Some(row([None, None])));
    body.push_styled("Read 1 file\n", style);
    body.set_paragraph(Some(first));
    body.push_styled("Read src/fruit.rs\n", style);
    let middle = body.snapshot().utf16_len();
    body.set_paragraph(Some(last));
    body.push_styled("Ran cargo test", style);
    let storage = NSTextStorage::new();
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(400., 0.));
    container.setLineFragmentPadding(0.);
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);
    assert_eq!(
        storage.string().to_string(),
        "Read 1 file\nRead src/fruit.rs\nRan cargo test"
    );
    let geometry = Geometry {
        storage: &storage,
        layout: &layout,
        container: &container,
        origin: NSPoint::new(7., 11.),
    };
    let top = rect(&geometry, NSRange::new(12, middle - 12), guide(3, 4)).unwrap();
    let end = storage.length();
    let bottom = rect(&geometry, NSRange::new(middle, end - middle), guide(3, 3)).unwrap();
    assert_eq!((top.origin.x, top.size.width), (19., 1.));
    assert_eq!(top.size.height, 31.);
    assert_eq!(top.origin.y + top.size.height, bottom.origin.y);
    assert_eq!(bottom.size.height, 30.);
}
