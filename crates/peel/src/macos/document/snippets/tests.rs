use super::*;

#[test]
fn reply_snippet_distinguishes_adjacent_headers() {
    let mut text = crate::TextBuffer::default();
    for _ in 0..2 {
        text.push_snippet("Code", "foo", TextStyle::default(), []);
    }
    let mut blocks = Vec::new();
    text.snapshot()
        .visit_snippets(0..usize::MAX, |_, block| blocks.push(block));
    assert!(same_header(&blocks[0], &blocks[0]));
    assert!(!same_header(&blocks[0], &blocks[1]));
}

#[test]
fn reply_snippet_reuses_controls_while_the_fence_grows_and_closes() {
    let snippet = |body, partial| {
        let mut text = crate::TextBuffer::default();
        text.push_snippet_with_status(false, partial, "Rust", body, TextStyle::default(), []);
        text.snapshot().snippet_at(0).unwrap()
    };
    let prefix = snippet("let fruit", true);
    let longer = snippet("let fruit = '🍊';", true);
    let closed = snippet("let fruit = '🍊';", false);
    assert!(same_header(&prefix, &longer), "streaming replaced Copy");
    assert!(
        same_header(&longer, &closed),
        "closing the fence replaced Copy"
    );
    assert!(!same_header(
        &closed,
        &Snippet {
            label: "Code",
            ..closed.clone()
        }
    ));
}
