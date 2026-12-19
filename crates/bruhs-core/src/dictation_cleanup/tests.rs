use super::*;
#[test]
fn context_excludes_replaced_words_and_bounds_unicode_on_both_sides() {
    let before = "é".repeat(600);
    let after = "🍊".repeat(600);
    let text = format!("{before}PRIVATE{after}");
    let c = DraftContext::around(&text, before.len()..before.len() + 7);
    assert_eq!(c.before, "é".repeat(512));
    assert_eq!(c.after, "🍊".repeat(512));
}
#[test]
fn clean_accepts_multiline_and_requires_a_nonempty_structured_transcript() {
    assert_eq!(parse(r#"{"text":"One.\nTwo."}"#).unwrap(), "One.\nTwo.");
    assert!(parse("plain prose").is_err());
    assert!(parse(r#"{"text":" "}"#).is_err());
}
