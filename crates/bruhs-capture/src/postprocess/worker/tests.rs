use super::*;
use bruhs_models::MeetingEvent;

fn isolated_state() -> (bruhs_os::temp::TempDir, CaptureState) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut state = CaptureState::new(crate::paths::DataRoot::at(dir.path()));
    state.recovery = crate::recovery::RecoveryQueue::new(Some(dir.path().join("recovery.sqlite3")));
    (dir, state)
}

#[tokio::test]
async fn successful_worker_preserves_value_without_failure_event() {
    let (_dir, state) = isolated_state();
    let mut receiver = state.subscribe();
    let joined = tokio::task::spawn_blocking(|| Ok::<_, std::io::Error>(42)).await;
    assert_eq!(
        finish_required(&state, "synthetic", 10.0, "mix", joined)
            .await
            .unwrap(),
        42
    );
    assert!(receiver.try_recv().is_err());
}

#[tokio::test]
async fn operation_failure_is_returned_and_published_once() {
    let (_dir, state) = isolated_state();
    let mut receiver = state.subscribe();
    let joined =
        tokio::task::spawn_blocking(|| Err::<(), _>(std::io::Error::other("synthetic disk error")))
            .await;
    assert!(matches!(
        finish_required(&state, "synthetic", 10.0, "mix", joined).await,
        Err(WorkerFailure::Operation(_))
    ));
    assert!(
        matches!(receiver.recv().await.unwrap(), MeetingEvent::CaptureError { meeting_id, message }
            if meeting_id == "synthetic" && message == "mix failed: synthetic disk error")
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(state.recovery.failure_page(0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn panic_stops_each_required_stage_without_exposing_payload() {
    for stage in ["mix", "transcription", "final transcript"] {
        let (_dir, state) = isolated_state();
        let mut receiver = state.subscribe();
        let joined = tokio::task::spawn_blocking(|| -> Result<(), std::io::Error> {
            panic!("synthetic-private-panic-payload")
        })
        .await;
        assert!(matches!(
            finish_required(&state, "synthetic", 10.0, stage, joined).await,
            Err(WorkerFailure::Panicked)
        ));
        assert!(
            matches!(receiver.recv().await.unwrap(), MeetingEvent::CaptureError { meeting_id, message }
                if meeting_id == "synthetic" && message.starts_with(stage) && message.contains("stopped unexpectedly") && !message.contains("synthetic-private"))
        );
        assert!(receiver.try_recv().is_err());
        assert_eq!(state.recovery.failure_page(0).await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn cancelled_join_is_a_failure_not_a_successful_stage() {
    let (_dir, state) = isolated_state();
    let mut receiver = state.subscribe();
    let task = tokio::spawn(std::future::pending::<Result<(), std::io::Error>>());
    task.abort();
    assert!(matches!(
        finish_required(&state, "synthetic", 10.0, "transcription", task.await).await,
        Err(WorkerFailure::Cancelled)
    ));
    assert!(
        matches!(receiver.recv().await.unwrap(), MeetingEvent::CaptureError { message, .. } if message.contains("cancelled"))
    );
    assert_eq!(state.recovery.failure_page(0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn unavailable_recovery_warns_without_losing_original_processing_error() {
    let (_root, mut state) = crate::state::isolated_state();
    state.recovery = crate::recovery::RecoveryQueue::new(None);
    let mut receiver = state.subscribe();
    fail(
        &state,
        "synthetic",
        10.0,
        "model download failed: synthetic outage".into(),
    )
    .await;
    assert!(
        matches!(receiver.try_recv().unwrap(), MeetingEvent::CaptureWarning { message, .. }
            if message.contains("recovery status could not be saved"))
    );
    assert!(
        matches!(receiver.try_recv().unwrap(), MeetingEvent::CaptureError { message, .. }
            if message == "model download failed: synthetic outage")
    );
    assert!(receiver.try_recv().is_err());
}

#[tokio::test]
async fn final_write_failure_is_durable_without_speakers_or_completion() {
    let (dir, state) = isolated_state();
    let mut receiver = state.subscribe();
    let path = dir.path().join("not-a-directory");
    std::fs::write(&path, "synthetic retained fixture").unwrap();
    let joined = tokio::task::spawn_blocking(move || {
        crate::transcribe::segments_log::write_all(&path.join("segments.jsonl"), &[])
    })
    .await;
    finish_final(&state, "synthetic", 10.0, joined).await;
    assert!(
        matches!(receiver.try_recv().unwrap(), MeetingEvent::CaptureError { message, .. }
            if message.starts_with("final transcript failed:"))
    );
    assert!(
        receiver.try_recv().is_err(),
        "No successful completion after failed write"
    );
    assert!(state.recovery.page(0).await.unwrap().is_empty());
    assert_eq!(state.recovery.failure_page(0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn successful_final_stage_announces_durable_speakers_then_completion() {
    let (_dir, state) = isolated_state();
    let mut receiver = state.subscribe();
    finish_final(&state, "synthetic", 10.0, Ok(Ok::<(), std::io::Error>(()))).await;
    assert!(
        matches!(receiver.try_recv().unwrap(), MeetingEvent::SpeakersAssigned { meeting_id }
            if meeting_id == "synthetic")
    );
    assert!(
        matches!(receiver.try_recv().unwrap(), MeetingEvent::TranscriptionCompleted { meeting_id }
            if meeting_id == "synthetic")
    );
    assert!(receiver.try_recv().is_err());
    assert_eq!(state.recovery.page(0).await.unwrap().len(), 1);
    assert!(state.recovery.failure_page(0).await.unwrap().is_empty());
}

#[tokio::test]
async fn processing_failure_is_saved_before_event_and_replay_does_not_replace_receipt() {
    let (dir, state) = isolated_state();
    let mut receiver = state.subscribe();
    fail(
        &state,
        "synthetic",
        10.0,
        "model download failed: private fixture".into(),
    )
    .await;
    let reopened = crate::recovery::RecoveryQueue::new(Some(dir.path().join("recovery.sqlite3")));
    let original = reopened.failure_page(0).await.unwrap();
    assert_eq!(original.len(), 1);
    assert_eq!(original[0].started_at_ms, 10.0);
    assert!(matches!(
        receiver.try_recv().unwrap(),
        MeetingEvent::CaptureError { .. }
    ));
    fail(
        &state,
        "synthetic",
        10.0,
        "transcription failed: other private fixture".into(),
    )
    .await;
    assert_eq!(reopened.failure_page(0).await.unwrap(), original);
    let serialized = serde_json::to_string(&original).unwrap();
    assert!(!serialized.contains("private"));
}
