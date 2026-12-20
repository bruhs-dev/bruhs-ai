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

fn spans<'a>(language: &str, source: &'a str) -> Vec<(&'a str, TokenKind)> {
    let mut tokens = Vec::new();
    let base = "🍊 ".len();
    highlight_code(language, source, base, &mut tokens);
    let mut end = base;
    tokens
        .into_iter()
        .map(|(r, k)| {
            assert!(
                r.start >= end && r.end > r.start,
                "{language} {source}: {r:?}"
            );
            end = r.end;
            (&source[r.start - base..r.end - base], k)
        })
        .collect()
}

#[test]
fn embedded_expressions_keep_their_own_highlights() {
    use TokenKind::{Name, String};
    for lang in ["js", "tsx", "typescript", "jsx"] {
        let source = r#"`/users/${id.toString()}/${format({name: "}"})}🍊`"#;
        let tokens = spans(lang, source);
        assert!(
            tokens.contains(&("toString", Name)),
            "template expression swallowed the method name"
        );
        assert!(tokens.contains(&("format", Name)));
        assert!(tokens.contains(&("\"}\"", String)));
        assert!(tokens.contains(&("🍊`", String)));
    }
    let tokens = spans(
        "py",
        r#"f"{item.name.upper()} costs ${item.price:.2f} today""#,
    );
    assert!(tokens.contains(&("upper", Name)));
    assert!(tokens.contains(&(" today\"", String)));
    let tokens = spans("sh", r#""https://${HOST}/$path""#);
    assert!(tokens.contains(&("${HOST}", Name)));
    assert!(tokens.contains(&("$path", Name)));
}

#[test]
fn javascript_regex_keeps_character_classes_and_escapes_in_the_pattern() {
    use TokenKind::{Constant, String};
    let regex = r#"/bug-[0-9/]+\/\w{2}/gi"#;
    for lang in ["js", "ts", "jsx", "tsx"] {
        let source = format!("const issue = {regex}.test(label); const rate = total / 12 / 2;");
        let tokens = spans(lang, &source);
        assert!(
            tokens.contains(&(regex, String)),
            "regex was split into code tokens"
        );
        let numbers: Vec<_> = tokens
            .iter()
            .filter(|t| t.1 == Constant)
            .map(|t| t.0)
            .collect();
        assert_eq!(numbers, ["12", "2"]);
        assert!(spans(lang, "return /x/.test(s)").contains(&("/x/", String)));
        assert!(spans(lang, "const t = `${/}/.test(x)} end`").contains(&(" end`", String)));
    }
}

#[test]
fn nested_and_streaming_expressions_respect_string_boundaries() {
    use TokenKind::{Name, String};
    for (lang, source, name, tail) in [
        (
            "ts",
            r#"`🍊${`inner ${render(/* } */ "}")}` + 1} end`"#,
            "render",
            " end`",
        ),
        (
            "py",
            r#"Fr"""🍊{{literal}} {format({"k": "}"})} end""""#,
            "format",
            " end\"\"\"",
        ),
        ("ts", r#"`🍊${render("🍊")"#, "render", ""),
        ("py", r#"f'🍊{render("🍊")"#, "render", ""),
    ] {
        for (end, _) in source.char_indices() {
            spans(lang, &source[..end]);
        }
        let tokens = spans(lang, source);
        assert!(tokens.contains(&(name, Name)), "{lang} {tokens:?}");
        if !tail.is_empty() {
            assert!(tokens.contains(&(tail, String)), "{lang} {tokens:?}");
        }
    }
    for (lang, source) in [
        ("js", r#"`escaped \${format(42)}`"#),
        ("py", r#""{format(42)}""#),
        ("sh", r#"'$value'"#),
        ("sh", r#""\$value""#),
        ("go", r#"`${format(42)}`"#),
    ] {
        assert_eq!(spans(lang, source), [(source, String)]);
    }
}

#[test]
fn format_specs_are_literal_and_nested_fields_are_scanned() {
    let source = r#"f"{{amount}} {row[1:3]} {item.price:.2f} {amount:{width()}.{digits()}f}""#;
    let tokens = spans("py", source);
    assert!(
        tokens.contains(&(":.2f", TokenKind::String)),
        "precision was painted as source code"
    );
    assert!(tokens.contains(&("3", TokenKind::Constant)));
    for name in ["width", "digits"] {
        assert!(tokens.contains(&(name, TokenKind::Name)));
    }
}

#[test]
fn incomplete_and_deep_literals_keep_valid_ranges() {
    for (language, fragment) in [("js", "`${"), ("py", "f'{"), ("bash", "\"$x\\🍊")] {
        let input = fragment.repeat(4096);
        let tokens = spans(language, &input);
        assert!(!tokens.is_empty());
        assert!(tokens.len() <= input.len());
    }
    for (language, input) in [
        ("ts", r#"const item = `🍊${(a++ / 42 / 2) + f(`${2}`)}`;"#),
        ("py", r#"f"🍊 {a['🍊']} \\{name.upper()} {item:.2f}""#),
        ("bash", r#""🍊 ${PATH}/${thing:-🍊}/$file""#),
        ("js", r#"const match = /[🍊/]+\/🍊/g.test(`🍊${3}`);"#),
    ] {
        for (i, _) in input.char_indices() {
            spans(language, &input[..i]);
        }
    }
}

#[test]
fn html_preserves_expression_boundaries_and_escapes_literal_markup() {
    let source = r#"`<li>${name.trim()}</li>` + /[0-9]/.test(id)"#;
    let html = highlight_to_hljs_html("ts", source).unwrap();
    assert!(
        html.contains(r#"<span class="hljs-title">trim</span>"#),
        "interpolation hid the call from syntax highlighting"
    );
    assert!(html.contains(r#"<span class="hljs-string">/[0-9]/</span>"#));
    assert!(html.contains("&lt;li&gt;"));
    assert!(html.contains("&lt;/li&gt;"));
    assert!(!html.contains("<li>"));
}
