use super::*;

#[tokio::test]
async fn summarize_segments_rejects_empty() {
    let err = summarize_segments(&[], &[], DEFAULT_SUMMARIZE_MODEL, true)
        .await
        .unwrap_err();
    assert!(matches!(err, SummarizeError::EmptyTranscript));
}
