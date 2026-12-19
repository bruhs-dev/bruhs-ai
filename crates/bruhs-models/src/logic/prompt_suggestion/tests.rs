use super::*;

fn key(turn: &str) -> SuggestionKey {
    SuggestionKey {
        thread: "thread".into(),
        turn: turn.into(),
        model: "model".into(),
    }
}

#[test]
fn stale_and_dismissed_results_cannot_return() {
    let mut state = PromptSuggestion::default();
    assert!(state.begin(key("old")));
    assert!(state.begin(key("new")));
    state.finish(
        &key("old"),
        SuggestionReply {
            suggestion: "stale".into(),
        },
    );
    assert_eq!(state.suffix("", 0..0), None);
    state.dismiss();
    state.finish(
        &key("new"),
        SuggestionReply {
            suggestion: "dismissed".into(),
        },
    );
    assert_eq!(state.suffix("", 0..0), None);
    assert!(
        !state.begin(key("new")),
        "no repeated spend after dismissing"
    );
}

#[test]
fn unicode_prefixes_selections_and_divergent_drafts() {
    let mut state = PromptSuggestion::default();
    state.begin(key("turn"));
    state.finish(
        &key("turn"),
        SuggestionReply {
            suggestion: "説明して 🦀".into(),
        },
    );
    assert_eq!(state.suffix("説明", 6..6), Some("して 🦀"));
    assert_eq!(state.suffix("説明", 0..6), None);
    assert_eq!(state.suffix("説明", 0..0), None);
    assert_eq!(state.suffix("other", 5..5), None);
    assert_eq!(state.suffix("説明して 🦀", 17..17), None);
}

#[test]
fn context_is_bounded_without_splitting_unicode() {
    let context = recent_context((0..20).map(|_| PromptLine {
        role: Role::User,
        text: "🦀".repeat(3000),
    }));
    assert_eq!(context.len(), MAX_CONTEXT_MESSAGES);
    assert!(context
        .iter()
        .all(|line| line.text.chars().count() == MAX_MESSAGE_CHARS));
}

#[test]
fn invalid_predictions_stay_out_of_the_composer() {
    for text in [
        "line\nbreak".into(),
        " padded ".into(),
        "x".repeat(MAX_SUGGESTION_CHARS + 1),
    ] {
        assert!(!SuggestionReply { suggestion: text }.is_valid());
    }
    assert!(SuggestionReply {
        suggestion: String::new()
    }
    .is_valid());
}

#[test]
fn context_requires_a_user_and_a_completed_assistant_answer() {
    let mut request = SuggestionRequest {
        model: "model".into(),
        messages: vec![
            PromptLine {
                role: Role::User,
                text: "Fix the bug".into(),
            },
            PromptLine {
                role: Role::Assistant,
                text: "Fixed the bug.".into(),
            },
        ],
    };
    assert!(request.is_valid());
    request.messages[0].role = Role::Tool;
    assert!(!request.is_valid(), "tool content never enters predictions");
    request.messages[0].role = Role::User;
    request.messages[1].role = Role::User;
    assert!(!request.is_valid(), "a user draft is not a completed reply");
    request.messages[1].role = Role::Assistant;
    request.messages[1].text = "x".repeat(MAX_MESSAGE_CHARS + 1);
    assert!(
        !request.is_valid(),
        "the API enforces the client context budget"
    );
}
