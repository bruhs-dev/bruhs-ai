use super::*;
use bruhs_models::syntax::TokenKind;

#[test]
fn cached_blocks_use_relative_ranges_and_current_colors() {
    let mut panel = CodePanel {
        wrap: false,
        fill: peel::Rgb(0, 0, 0),
        border: None,
        radius: 0,
        padding_x: 0,
        padding_y: 0,
        size: 14,
        line_height: 20,
        line_halves: 0,
        syntax: [peel::Rgb(0, 0, 0); 6],
    };
    BLOCKS.set(Blocks::default());
    for (prefix, tag, value) in [("", "rust", 120), ("🍊\n", "rs", 240)] {
        panel.syntax[2] = peel::Rgb(value, 0, 0);
        let source = format!("{prefix}~~~{tag}\nfn hello() {{}}\n~~~");
        let fences: Vec<_> = crate::input::code_fence::blocks(&source).collect();
        let mut spans = Vec::new();
        append(&mut spans, &source, &fences, TextStyle::default(), panel);
        assert_eq!(&source[spans[0].range.clone()], "fn");
        assert_eq!(spans[0].style.foreground, Some(peel::Rgb(value, 0, 0)));
    }
    BLOCKS.with_borrow(|blocks| assert_eq!(blocks.recent.len(), 1));
}

#[test]
fn changes_in_language_or_multiline_state_cannot_reuse_stale_colors() {
    let mut blocks = Blocks::default();
    blocks.scan("rust", "fn", |t| {
        assert_eq!(t, &[(0..2, TokenKind::Keyword)])
    });
    blocks.scan("python", "fn", |t| assert!(t.is_empty()));
    blocks.scan("rust", "/*\nfn", |t| {
        assert!(t.iter().all(|(_, k)| *k == TokenKind::Comment))
    });
    blocks.scan("rust", "fn", |t| {
        assert_eq!(t, &[(0..2, TokenKind::Keyword)])
    });
    assert_eq!(blocks.recent.len(), 3);
    for i in 0..=MAX_INLINE_HEADERS {
        blocks.scan("rust", &format!("let a = {i};"), |_| {});
    }
    assert_eq!(blocks.recent.len(), MAX_INLINE_HEADERS);
    let long = "fn ".repeat(Blocks::MAX_TOKENS + 1);
    blocks.scan("rust", &long, |t| {
        assert_eq!(t.len(), Blocks::MAX_TOKENS + 1)
    });
    assert!(blocks.count <= Blocks::MAX_TOKENS);
}
