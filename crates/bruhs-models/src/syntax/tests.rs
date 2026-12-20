use super::*;

#[test]
fn canonical_aliases_and_hljs_html_escaping() {
    assert_eq!(canonical_language("rs"), Some("rust"));
    assert_eq!(canonical_language("TSX"), Some("tsx"));
    assert_eq!(canonical_language("yml"), Some("yaml"));
    assert_eq!(canonical_language("ini"), Some("toml"));
    assert_eq!(canonical_language("unknown"), None);

    let html = highlight_to_hljs_html("rs", "/* hi */\nlet s = \"<a>&'b'\";\nlet n = 42;").unwrap();
    assert!(html.contains("<span class=\"hljs-comment\">/* hi */</span>"));
    assert!(html.contains("<span class=\"hljs-keyword\">let</span>"));
    assert!(html.contains("&lt;a&gt;&amp;&#x27;b&#x27;"));
    assert!(!html.contains("<a>"));
    assert!(html.contains("<span class=\"hljs-number\">42</span>"));
}

#[test]
fn range_operators_stay_out_of_numeric_highlights() {
    for (lang, source, expected) in [
        ("rs", "1..10", &["1", "10"][..]),
        ("rust", "..42", &["42"]),
        ("rust", "1.25..3.5", &["1.25", "3.5"]),
        ("kotlin", "1..20", &["1", "20"]),
        ("swift", "1...4", &["1", "4"]),
        ("python", ".25 + 1.5", &[".25", "1.5"]),
        ("js", ".5e-2", &[".5e-2"]),
        ("js", "[....5]", &[".5"]),
    ] {
        let mut tokens = Vec::new();
        highlight_code(lang, source, 7, &mut tokens);
        let numbers: Vec<_> = tokens
            .iter()
            .filter(|(_, kind)| *kind == TokenKind::Constant)
            .map(|(r, _)| &source[r.start - 7..r.end - 7])
            .collect();
        assert_eq!(
            numbers, expected,
            "range punctuation entered a number in {lang} {source}"
        );
    }
}
