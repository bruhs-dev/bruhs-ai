use super::*;

fn kinds(doc: &Document) -> Vec<&'static str> {
    doc.blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(_) => "p",
            Block::Heading(..) => "h",
            Block::CodeBlock { .. } => "code",
            Block::List { .. } => "list",
            Block::Quote(_) => "quote",
            Block::Table { .. } => "table",
            Block::Rule => "hr",
        })
        .collect()
}

#[test]
fn markdown_blocks_and_inline_styles() {
    let doc = parse_markdown(
            "# Title\n\nSome **bold** and *it* with `code` and [a link](https://x.dev).\n\n```rust\nfn main() {}\n```\n\n- one\n- [x] two\n\n> quoted\n\n---\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n",
        );
    assert_eq!(
        kinds(&doc),
        ["h", "p", "code", "list", "quote", "hr", "table"]
    );
    let Block::Paragraph(p) = &doc.blocks[1] else {
        panic!()
    };
    assert_eq!(
        p.text,
        "Some bold and it with \u{2009}code\u{2009} and a link."
    );
    assert_eq!(p.pads.len(), 2);
    let bold = p.spans.iter().find(|(_, s)| s.strong).unwrap();
    assert_eq!(&p.text[bold.0.clone()], "bold");
    assert_eq!(
        p.link_at(p.text.find("a link").unwrap())
            .unwrap()
            .url
            .as_ref(),
        "https://x.dev"
    );
    let Block::CodeBlock { language, code, .. } = &doc.blocks[2] else {
        panic!()
    };
    assert_eq!(language.as_deref(), Some("rust"));
    assert_eq!(code.text, "fn main() {}");
    let Block::List { items, .. } = &doc.blocks[3] else {
        panic!()
    };
    assert_eq!(items[1].task, Some(true));
    let Block::Table { aligns, head, rows } = &doc.blocks[6] else {
        panic!()
    };
    assert_eq!(aligns, &[ColumnAlign::Start, ColumnAlign::Center]);
    assert_eq!((head.len(), rows.len()), (2, 1));
}

#[test]
fn segments_are_numbered_in_document_order() {
    let doc = parse_markdown("a\n\n- b\n- c\n\n```\nd\n```\n");
    assert_eq!(doc.segments, ["a", "b", "c", "d"]);
}

#[test]
fn an_unfinished_stream_still_closes_its_blocks() {
    let doc = parse_markdown("- one\n- two\n\n```rust\nlet x");
    assert_eq!(kinds(&doc), ["list", "code"]);
}

#[test]
fn html_edge_cases() {
    // A stray closing tag cannot drop the list it doesn't belong to.
    let doc = parse_html("<blockquote><ul><li>a</blockquote>");
    assert_eq!(doc.segments, ["a"]);
    // An unclosed pre still shows; quoted `>` stays inside its tag;
    // comments, scripts and a bare `<` behave as in a page.
    let doc = parse_html(
        "<p><a href=\"?a>b\">x</a> 1 < 2<!-- hidden > --></p><script>alert(1)</script><pre>code",
    );
    assert_eq!(doc.segments, ["x 1 < 2", "code"]);
    let Block::Paragraph(p) = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(p.link_at(0).unwrap().url.as_ref(), "?a>b");
    assert_eq!(
        decode_entities("&hellip; &#8217; &#x2014; &bogus;"),
        "… ’ — &bogus;"
    );
    assert_eq!(collapse_whitespace("a \n  b"), "a b");
    let doc = parse_html("<ol start=\"3\"><li>c</li></ol><a data-href=\"/no\" href=\"/yes\">l</a>");
    let Block::List { start, .. } = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(*start, Some(3));
    let Block::Paragraph(link) = &doc.blocks[1] else {
        panic!()
    };
    assert_eq!(link.link_at(0).unwrap().url.as_ref(), "/yes");
}

#[test]
fn html_blocks_in_markdown_end_their_paragraph() {
    let doc = parse_markdown("<div>one</div>\n\n<div>two</div>\n");
    assert_eq!(doc.segments, ["<div>one</div>", "<div>two</div>"]);
}

#[test]
fn html_subset() {
    let doc = parse_html(
            "<p>First <strong>bold</strong> &amp; <a href=\"/x\">link</a></p><ul><li>one</li></ul><pre>a &lt; b</pre>",
        );
    assert_eq!(kinds(&doc), ["p", "list", "code"]);
    let Block::Paragraph(p) = &doc.blocks[0] else {
        panic!()
    };
    assert_eq!(p.text, "First bold & link");
    let Block::CodeBlock { code, .. } = &doc.blocks[2] else {
        panic!()
    };
    assert_eq!(code.text, "a < b");
}

#[test]
fn partial_code_uses_the_markdown_body_boundary() {
    for (source, expected) in [
        ("```\nfoo", true),
        ("```js\r\nlet x = '🍊';\r\n", true),
        ("~~~~rs\nx\n~~~", true),
        ("```js\nx\n~~~", true),
        ("```\nx\n``` trailing text", true),
        ("```\nx\n    ```", true),
        ("~~~~rs\nx\n~~~~~", false),
        ("```\nx\n ```   \n", false),
        ("    indented code", false),
        ("```\nx\n```\n\nMore", false),
    ] {
        let doc = parse_markdown(source);
        let Block::CodeBlock { partial, .. } = doc.blocks[0] else {
            panic!("expected code in {source:?}")
        };
        assert_eq!(partial, expected, "{source:?}");
    }
}
