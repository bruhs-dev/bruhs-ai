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
