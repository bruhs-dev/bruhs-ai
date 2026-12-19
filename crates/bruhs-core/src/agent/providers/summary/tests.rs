use super::*;
use crate::summarize::DEFAULT_SUMMARIZE_MODEL;

fn result(text: &str, is_error: bool, errors: &[&str]) -> QueryEvent {
    QueryEvent::Result {
        result: text.to_string(),
        session_id: "s".into(),
        duration_ms: 1,
        usage: Default::default(),
        total_cost_usd: None,
        is_error,
        errors: errors.iter().map(|e| e.to_string()).collect(),
    }
}

async fn reply(events: Vec<QueryEvent>) -> Result<String, SummarizeError> {
    read_reply(
        futures_util::stream::iter(events),
        tokio::time::Instant::now() + SUMMARY_TIMEOUT,
    )
    .await
}

#[tokio::test]
async fn the_result_text_is_the_reply() {
    let text = reply(vec![
        QueryEvent::Text("ignored delta".into()),
        result("{\"tldr\":\"x\"}", false, &[]),
    ])
    .await
    .unwrap();
    assert_eq!(text, "{\"tldr\":\"x\"}");
}

/// Provider failures used to be reported as "no response", hiding why.
#[tokio::test]
async fn provider_errors_keep_their_text() {
    let err = reply(vec![QueryEvent::Error("rate limited".into())])
        .await
        .unwrap_err();
    assert!(matches!(&err, SummarizeError::Provider(m) if m == "rate limited"));
    let err = reply(vec![result("", true, &["max turns", "again"])])
        .await
        .unwrap_err();
    assert!(matches!(&err, SummarizeError::Provider(m) if m == "max turns\nagain"));
    let err = reply(vec![result("bad things", true, &[])])
        .await
        .unwrap_err();
    assert!(matches!(&err, SummarizeError::Provider(m) if m == "bad things"));
}

#[tokio::test]
async fn oversized_replies_are_their_own_error() {
    let big = "x".repeat(MAX_RESULT_BYTES + 1);
    let err = reply(vec![result(&big, false, &[])]).await.unwrap_err();
    assert!(matches!(err, SummarizeError::ResultTooLarge));
    let at_limit = "x".repeat(MAX_RESULT_BYTES);
    assert_eq!(
        reply(vec![result(&at_limit, false, &[])])
            .await
            .unwrap()
            .len(),
        MAX_RESULT_BYTES
    );
}

#[tokio::test]
async fn empty_or_missing_results_are_no_response() {
    assert!(matches!(
        reply(vec![result("  ", false, &[])]).await,
        Err(SummarizeError::NoResponse)
    ));
    assert!(matches!(
        reply(vec![]).await,
        Err(SummarizeError::NoResponse)
    ));
}

#[test]
fn the_cli_runs_tool_free_in_the_given_directory() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let options = summary_options("p", DEFAULT_SUMMARIZE_MODEL, dir.path());
    assert_eq!(options.cwd, dir.path());
    assert_eq!(options.tools, Tools::None);
    assert!(!options.include_partial_messages);
}

#[tokio::test(start_paused = true)]
async fn a_silent_cli_times_out() {
    let err = read_reply(
        futures_util::stream::pending::<QueryEvent>(),
        tokio::time::Instant::now() + SUMMARY_TIMEOUT,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SummarizeError::TimedOut));
}
