use super::{keep_window, last_exchange, Message, UsageInfo};

/// Web: `second_opinion_reviews_the_last_answer_with_text_and_its_question`.
#[test]
fn second_opinion_reviews_the_last_answer_with_text_and_its_question() {
    let answer = |text: &str| {
        let mut message = Message::assistant_streaming(1, None);
        message.content = text.into();
        message
    };
    assert_eq!(last_exchange(&[]), None);
    let rows = vec![
        Message::user("first"),
        answer("old answer"),
        Message::user("is add right?"),
        answer("yes"),
        Message::assistant_streaming(3, None),
    ];
    assert_eq!(
        last_exchange(&rows),
        Some(("is add right?".to_string(), "yes".to_string()))
    );
}

/// Claude's `result.usage` sums the turn's requests; the window the last
/// request reported must survive it (web: `a_turn_sum_keeps_the_last_reported_window`).
#[test]
fn a_turn_sum_keeps_the_last_reported_window() {
    let request = UsageInfo {
        cache_read_input_tokens: 47_261,
        context_tokens: Some(49_191),
        ..UsageInfo::default()
    };
    let total = UsageInfo {
        cache_read_input_tokens: 74_003,
        ..UsageInfo::default()
    };
    let kept = keep_window(total, Some(&request));
    assert_eq!(kept.cache_read_input_tokens, 74_003);
    assert_eq!(kept.context_tokens, Some(49_191));
    let fresh = keep_window(request, None);
    assert_eq!(fresh.context_tokens, Some(49_191));
}
