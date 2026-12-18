use super::*;

const BASE: &str = "http://127.0.0.1:3001";

fn message(text: &str) -> String {
    serde_json::json!({ "type": DICTATION_DRAFT_MESSAGE, "text": text }).to_string()
}

#[test]
fn only_bruhs_pages_can_offer_a_draft() {
    let page = "http://127.0.0.1:3001/api/workbench/ui#verification";
    assert_eq!(
        dictation_draft_text(page, BASE, &message("Fix the parser")),
        Some("Fix the parser".into())
    );
    assert_eq!(
        dictation_draft_text(page, "http://127.0.0.1:3001/", &message("x")),
        Some("x".into())
    );
    for other in [
        "http://127.0.0.1:3001.example.com/api/workbench/ui",
        "http://127.0.0.1:30011/api/workbench/ui",
        "https://example.com/http://127.0.0.1:3001/",
        "http://127.0.0.1:3001",
    ] {
        assert_eq!(
            dictation_draft_text(other, BASE, &message("x")),
            None,
            "{other}"
        );
    }
    assert_eq!(dictation_draft_text(page, "", &message("x")), None);
}

#[test]
fn a_draft_needs_its_type_and_some_text() {
    let page = "http://127.0.0.1:3001/api/workbench/ui";
    assert_eq!(dictation_draft_text(page, BASE, &message("  \n ")), None);
    assert_eq!(dictation_draft_text(page, BASE, "not json"), None);
    let other = serde_json::json!({ "type": "bruhs:open-task", "text": "x" }).to_string();
    assert_eq!(dictation_draft_text(page, BASE, &other), None);
}

#[test]
fn a_draft_goes_on_a_new_line_within_the_message_limit() {
    assert_eq!(append_dictation_draft("", "Hello"), "Hello");
    assert_eq!(append_dictation_draft("Fix", "the bug"), "Fix\nthe bug");
    assert_eq!(append_dictation_draft("Fix ", "the bug"), "Fix the bug");
    assert_eq!(append_dictation_draft("Fix\n", "the bug"), "Fix\nthe bug");
    let full = "a".repeat(MESSAGE_CHAR_LIMIT - 3);
    assert_eq!(
        append_dictation_draft(&full, "bcdef"),
        format!("{full}\nbc"),
        "cut at the limit, counting the new line"
    );
    assert_eq!(
        append_dictation_draft(&"a".repeat(MESSAGE_CHAR_LIMIT), "more")
            .chars()
            .count(),
        MESSAGE_CHAR_LIMIT + 1,
        "like the web, the separator is still added when nothing fits"
    );
}
