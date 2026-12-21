use super::*;

#[test]
fn decorated_spans_merge_touching_runs_of_one_paragraph() {
    let panel = Paragraph {
        decoration: Some(TextDecoration::Background {
            color: crate::Rgb(1, 2, 3),
            radius: 8,
            padding_x: 12,
            padding_y: 8,
            border: None,
        }),
        ..Paragraph::default()
    };
    let bubble = Paragraph {
        right_aligned: true,
        ..panel
    };
    let run = |utf16: Range<usize>, paragraph| TextRun {
        bytes: utf16.clone(),
        utf16,
        style: TextStyle::default(),
        paragraph,
    };
    let runs = [
        run(0..4, Some(panel)),
        run(4..9, Some(panel)),
        run(9..12, None),
        run(12..15, Some(panel)),
        run(15..20, Some(bubble)),
        run(20..22, Some(Paragraph::default())),
    ];
    let spans: Vec<_> = decorated_spans(&runs)
        .into_iter()
        .map(|(range, p)| (range, p.right_aligned))
        .collect();
    assert_eq!(spans, [(0..9, false), (12..15, false), (15..20, true)]);
}

#[test]
fn frozen_links_keep_their_utf16_ranges_across_pending_and_materialized_fragments() {
    let target = std::sync::Arc::from("https://example.org");
    let mut child = TextBuffer::default();
    let style = TextStyle::default();
    child.push_link("🍊", style, &target);
    let first = child.snapshot();
    child.push_link(
        " here",
        TextStyle {
            underline: true,
            ..style
        },
        &target,
    );
    let mut parent = TextBuffer::default();
    parent.push("🍏 ");
    parent.push_snapshot(&first);
    let frozen = parent.snapshot();
    assert_eq!(frozen.links()[0].utf16, 3..5);
    assert!(parent.extend_snapshot(&child.snapshot()));
    assert_eq!(parent.snapshot().links()[0].utf16, 3..10);
    assert_eq!(frozen.links()[0].utf16, 3..5);
    assert!(parent.0.borrow().pending.is_some());
    parent.snapshot().text();
    child.push(" ");
    child.push_link("more", style, &target);
    assert!(parent.extend_snapshot(&child.snapshot()));
    let links = parent.snapshot().links();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].utf16, 3..10);
    assert_eq!(links[1].utf16, 11..15);
    assert_eq!(first.links()[0].utf16, 0..2);
    assert_eq!(frozen.links()[0].utf16, 3..5);
}

#[test]
fn explicit_prepend_maps_repeated_unicode_to_the_retained_suffix() {
    let id = DocumentId::default();
    let snapshot = |value: &str| {
        let mut buffer = TextBuffer::for_document(&id);
        buffer.push(value);
        buffer.snapshot()
    };
    let value = "🍊 café 東京 👩🏽‍💻";
    let original = snapshot(value);
    let combined = snapshot(&format!("{value}\n{value}"));
    assert_eq!(combined.remap_utf16(&original, 0..2), Some(0..2));
    let earlier = combined.start_at_top(true);
    let start = original.utf16_len() + 1;
    assert_eq!(
        earlier.remap_utf16(&original, 0..2),
        Some(start..start + 2),
        "repeated Unicode mapped to the newly inserted copy"
    );
    let end = original.utf16_len();
    assert_eq!(
        earlier.remap_utf16(&original, end - 7..end),
        Some(start + end - 7..start + end)
    );
    let changed = snapshot("🍊 different").start_at_top(true);
    assert_eq!(changed.remap_utf16(&original, 0..2), Some(0..2));
    assert_eq!(changed.remap_utf16(&original, 0..end), None);
}
