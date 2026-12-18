use super::*;

#[test]
fn only_short_structured_predictions_are_accepted() {
    assert_eq!(
        parse_reply(r#"{"suggestion":"Run the tests"}"#)
            .unwrap()
            .suggestion,
        "Run the tests"
    );
    assert!(parse_reply(r#"{"suggestion":""}"#).is_ok());
    assert_eq!(
        parse_reply("```json\n{\"suggestion\":\"Run the tests\"}\n```")
            .unwrap()
            .suggestion,
        "Run the tests"
    );
    for reply in [
        "I suggest running tests",
        r#"{"suggestion":"bad\ntext"}"#,
        r#"{"suggestion":"ok","extra":true}"#,
        "Here is JSON:\n```json\n{\"suggestion\":\"Run tests\"}\n```",
        "```json\n{\"suggestion\":\"Run tests\"}",
    ] {
        assert!(matches!(
            parse_reply(reply),
            Err(SuggestionError::InvalidReply)
        ));
    }
}
