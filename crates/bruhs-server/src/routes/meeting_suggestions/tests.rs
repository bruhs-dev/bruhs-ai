use bruhs_models::meeting_suggestions::Trigger;

use super::*;

#[tokio::test]
async fn a_round_without_transcript_is_refused_before_a_provider_starts() {
    let result = post_round(Json(MeetingSuggestionRequest {
        model: "claude-haiku-4-5".into(),
        trigger: Trigger::Request,
        meeting_title: "Sync".into(),
        transcript: Vec::new(),
        context: Vec::new(),
        recent: Vec::new(),
    }))
    .await;
    assert!(matches!(result, Err(AppError::BadRequest(_))));
}
