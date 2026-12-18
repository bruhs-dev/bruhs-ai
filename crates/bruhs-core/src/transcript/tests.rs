use super::*;

#[tokio::test]
async fn capture_failure_cannot_replay_speech_deleted_during_refresh() {
    let state = AppState::new();
    let store = state.meetings();
    let meeting = store
        .create_meeting(bruhs_models::Meeting::new("Synthetic", 1.0))
        .await
        .unwrap();
    let id = &meeting.id;
    for chunk in ["deleted", "retained"] {
        store
            .append_segment(TranscriptSegment {
                id: chunk.into(),
                meeting_id: id.clone(),
                text: chunk.into(),
                speaker_id: None,
                start_ms: 0,
                end_ms: 1,
                confidence: 1.0,
                partial: false,
                speaker_confidence: None,
            })
            .await
            .unwrap();
    }
    let refresh = state
        .refresh_from(id, async {
            let _guard = state.lock_transcript_events().await;
            store.remove_segment(id, "deleted").await.unwrap();
            Err(crate::CaptureClientError::NotRunning)
        })
        .await
        .unwrap();
    assert_eq!(refresh.source, TranscriptSource::Saved);
    assert_eq!(refresh.segments.len(), 1);
    assert_eq!(refresh.segments[0].id, "retained");
    let missing = state
        .refresh_from(id, async {
            let _guard = state.lock_transcript_events().await;
            assert!(store.delete_meeting(&id.parse().unwrap()).await.unwrap());
            Err(crate::CaptureClientError::NotRunning)
        })
        .await;
    assert!(matches!(missing, Err(TranscriptError::MeetingNotFound)));
}
