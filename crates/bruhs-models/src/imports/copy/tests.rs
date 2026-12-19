use super::*;

#[test]
fn copy_follows_the_ui_standard() {
    for text in ALL_COPY {
        assert!(
            !text.contains(" - ")
                && !text.contains("--")
                && !text.contains('—')
                && !text.contains('–')
                && !text.contains('\u{2212}'),
            "{text}"
        );
        assert!(
            !text.contains('•') && !text.contains('·') && !text.trim_start().starts_with("- "),
            "{text}"
        );
    }
    assert!(ALL_COPY.iter().all(|text| !text.contains("recognise")));
    assert_eq!(EXPORT_SEARCH, "Search titles");
    assert_eq!(NO_MATCHING_CHATS, "No chats match this search.");
    assert!(MOVE_IN_PROMPT.contains("one fact per line") && MOVE_IN_PROMPT.contains("passwords"));
}
