use super::{Mode, ParagraphProgress};
#[test]
fn chunked_unicode_paragraphs_and_fences_only_reveal_complete_blocks() {
    let mut p = ParagraphProgress::default();
    let mut source = String::new();
    let para = "Café 🍊\n\n";
    let code = "~~~rust\nlet a = 0;\n\n~~~\n";
    for (chunk, shown) in [
        ("Café", ""),
        (" 🍊\n", ""),
        ("\n", para),
        ("~~~rust\nlet a", para),
        (" = 0;\n\n~~", para),
    ] {
        source.push_str(chunk);
        p.advance(&source);
        assert_eq!(p.visible(&source, Mode::Paragraph, true), shown);
    }
    source.push_str("~\npartial");
    p.advance(&source);
    assert_eq!(
        p.visible(&source, Mode::Paragraph, true),
        format!("{para}{code}")
    );
    assert_eq!(p.visible(&source, Mode::Turn, true), "");
    assert_eq!(p.visible(&source, Mode::Turn, false), source);
}
