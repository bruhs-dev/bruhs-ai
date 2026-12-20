use super::*;

fn snippets(snapshot: &TextSnapshot, from: usize) -> Vec<(Range<usize>, &'static str)> {
    let mut out = Vec::new();
    snapshot.visit_snippets(from..snapshot.utf16_len(), |_, item| {
        out.push((item.utf16, item.label))
    });
    out
}

#[test]
fn reply_snippet_follows_a_frozen_fragment_without_flattening() {
    let mut source = TextBuffer::default();
    source.push_snippet("Rust", "x🍊", TextStyle::default(), []);
    let mut doc = TextBuffer::default();
    doc.push("🪴\n");
    doc.push_snapshot(&source.snapshot());
    let frozen = doc.snapshot();
    source.push("\n");
    source.push_snippet("Python", "tab\t", TextStyle::default(), []);
    assert!(doc.extend_snapshot(&source.snapshot()));
    let full = doc.snapshot();
    assert_eq!(snippets(&full, 6), [(7..11, "Python")]);
    assert_eq!(snippets(&frozen, 0), [(3..6, "Rust")]);
    assert!(doc.0.borrow().pending.is_some());
    doc.push("\nDone");
    assert_eq!(snippets(&full, 0), [(3..6, "Rust"), (7..11, "Python")]);
    assert_eq!(snippets(&frozen, 0), [(3..6, "Rust")]);
    assert_eq!(frozen.text(), "🪴\nx🍊");
}

#[test]
fn reply_snippet_keeps_unstyled_bytes_tabs_and_blank_lines() {
    let mut doc = TextBuffer::default();
    let style = TextStyle::default();
    doc.push_snippet("Code", "", style, []);
    let source = "🍊\t\na\n\n";
    doc.push_snippet(
        "Code",
        source,
        style,
        [
            (0..2, style),
            (1..4, style),
            (4..8, style),
            (6..9, style),
            (8..999, style),
        ],
    );
    let snap = doc.snapshot();
    assert_eq!(snap.text(), source);
    assert_eq!(
        snippets(&snap, 0),
        [(0..source.encode_utf16().count(), "Code")]
    );
    let runs = snap.runs();
    assert_eq!(
        runs.iter()
            .map(|run| &source[run.bytes.clone()])
            .collect::<String>(),
        source
    );
}

#[test]
fn reply_snippet_visits_only_visible_starts_without_renumbering() {
    let mut history = TextBuffer::default();
    assert!(!history.snapshot().has_snippets());
    history.push_snippet("Rust", "first", TextStyle::default(), []);
    history.push("\n");
    let mut live = TextBuffer::default();
    live.push("🍊\n");
    live.push_snippet("SQL", "SELECT\n  data", TextStyle::default(), []);
    live.push("\n");
    live.push_snippet("C", "main()", TextStyle::default(), []);
    history.push_snapshot(&live.snapshot());
    let snap = history.snapshot();
    assert!(snap.has_snippets());
    let mut visible = Vec::new();
    snap.visit_snippets(9..10, |index, block| {
        visible.push((index, block.label, block.utf16))
    });
    assert_eq!(visible, [(1, "SQL", 9..22)]);
    snap.visit_snippets(10..23, |_, _| panic!("offscreen header"));
    assert!(history.0.borrow().pending.is_some());
}

#[test]
fn reply_wrap_lookup_tracks_unicode_and_a_growing_tail() {
    let mut text = TextBuffer::default();
    text.push("🍊\n");
    text.push_snippet_with_wrap(false, "SQL", "select\n1", TextStyle::default(), []);
    text.push("\n");
    let mut tail = TextBuffer::default();
    tail.push_snippet("Code", "🍏", TextStyle::default(), []);
    text.push_snapshot(&tail.snapshot());
    let before = text.snapshot();
    tail.push("\n");
    tail.push_snippet_with_wrap(false, "Rust", "let", TextStyle::default(), []);
    assert!(text.extend_snapshot(&tail.snapshot()));
    let after = text.snapshot();
    for at in [0, 2, 11, 14, 18] {
        assert!(after.snippet_at(at).is_none());
    }
    assert_eq!(after.snippet_at(10).unwrap().utf16, 3..11);
    assert!(!after.snippet_at(3).unwrap().wrap);
    assert!(after.snippet_at(13).unwrap().wrap);
    assert!(before.snippet_at(15).is_none());
    assert_eq!(after.snippet_at(16).unwrap().utf16, 15..18);
    assert!(!after.snippet_at(16).unwrap().wrap);
}
