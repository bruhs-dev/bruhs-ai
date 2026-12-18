use super::Projection;
#[test]
fn newline_continues_and_exits_the_parsed_block() {
    for (source, expected) in [
        ("- one", "- one\n- "),
        ("3. numbered", "3. numbered\n4. "),
        ("- [x] first", "- [x] first\n- [ ] "),
        ("- first\n- [ ] ", "- first\n"),
        ("- first\n  - sub\n  - ", "- first\n  - sub\n- "),
        ("> quote", "> quote\n> "),
        ("> quote\n> ", "> quote\n\n"),
        ("- 猫", "- 猫\n- "),
    ] {
        let end = source.len();
        let (range, value) = super::block_newline(source, end..end).expect(source);
        let mut result = source.to_owned();
        result.replace_range(range, &value);
        assert_eq!(result, expected);
    }
    for source in ["plain", "# heading", "```md\n- code", "    - code"] {
        let end = source.len();
        assert!(super::block_newline(source, end..end).is_none(), "{source}");
    }
}

#[test]
fn rich_source_reappears_at_selection_and_utf8_positions_round_trip() {
    let source = "**猫** and *italic* and ~~strike~~ and `code` end";
    let plain = Projection::new(source, None);
    assert_eq!(plain.text, "猫 and italic and strike and code end");
    assert!(plain
        .parts
        .iter()
        .any(|r| r.face.bold && &plain.text[r.drawn.clone()] == "猫"));
    for (at, _) in plain.text.char_indices() {
        assert_eq!(plain.to_display(plain.to_value(at)), at);
    }
    let editing = Projection::new(source, Some(2..2));
    assert_eq!(editing.text, "**猫** and italic and strike and code end");
    assert_eq!(Projection::new("**unfinished", None).text, "**unfinished");
    assert_eq!(Projection::new(r"\*literal\*", None).text, r"\*literal\*");
}
#[test]
fn block_structure_and_fenced_literal_text() {
    let p = Projection::new(
        "# Heading\n\n- item\n- [x] done\n\n> quote\n\n```rust\n**literal**\n```",
        None,
    );
    assert!(p.text.starts_with("Heading\n\n• item\n☑ done\n\n│ quote"));
    assert!(p.text.contains("**literal**"));
    assert!(p
        .parts
        .iter()
        .any(|r| r.face.code && p.text[r.drawn.clone()].contains("**literal**")));
}
