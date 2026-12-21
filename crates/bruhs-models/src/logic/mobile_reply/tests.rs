use super::*;

#[test]
fn mobile_reply_preserves_unicode_offsets_and_visible_link_destinations() {
    let blocks = formatted("東京 **ready**").unwrap();
    let Block::Paragraph(line) = &blocks[0] else {
        panic!("paragraph")
    };
    assert_eq!(&line.text[line.marks[0].0.clone()], "ready");
    assert!(line.marks[0].1.strong);
    assert!(formatted("See [details](https://example.org)").is_none());
    assert!(formatted("**Title**\n\n- nested\n  - unsupported").is_none());
}

#[test]
fn mobile_reply_handles_ordered_lists_code_and_nested_marks() {
    let blocks = formatted("## Title\n\n7. ***café***\n8. text\n\n```rs\na()\n```").unwrap();
    assert!(matches!(&blocks[0], Block::Heading(line) if line.text == "Title"));
    let Block::List(items) = &blocks[1] else {
        panic!("list")
    };
    assert_eq!(items[0].0, "7.");
    assert_eq!(items[1].0, "8.");
    let style = items[0].1.marks[0].1;
    assert!(style.strong && style.emphasis);
    assert!(
        matches!(&blocks[2], Block::Code {language, text} if language.as_deref() == Some("rs") && text == "a()")
    );
}
