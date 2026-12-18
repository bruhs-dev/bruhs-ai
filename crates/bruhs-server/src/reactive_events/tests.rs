use super::*;
use bruhs_models::reactive::{ReactiveChange, ReactiveCommand};

async fn setup(
    topic: &str,
) -> (
    bruhs_os::temp::TempDir,
    ReactiveRuntime,
    AppState,
    EventSource,
    Meeting,
) {
    let directory = bruhs_os::temp::tempdir().unwrap();
    let runtime = ReactiveRuntime::open(directory.path().join("events.sqlite3"))
        .await
        .unwrap();
    let app = AppState::new();
    let mut meeting = Meeting::new("Review", 1_000.0);
    meeting.status = MeetingStatus::Ended;
    app.meetings()
        .create_meeting(meeting.clone())
        .await
        .unwrap();
    let source = EventSource {
        id: "meetings".into(),
        name: "Meetings".into(),
        enabled: true,
        kind: SourceKind::AppEvent {
            topic: topic.into(),
        },
    };
    for change in [
        ReactiveChange::SaveAgent {
            agent: bruhs_models::reactive::ReactiveAgent {
                id: "clerk".into(),
                name: "Clerk".into(),
                instructions: "Draft notes".into(),
                memory: String::new(),
                model: "sonnet".into(),
                project_path: directory.path().to_string_lossy().into_owned(),
                enabled: true,
            },
        },
        ReactiveChange::SaveSource {
            source: source.clone(),
        },
        ReactiveChange::SaveSubscription {
            subscription: bruhs_models::reactive::Subscription {
                id: "notes".into(),
                source_id: source.id.clone(),
                agent_id: "clerk".into(),
                instructions: "Summarize".into(),
                enabled: true,
                auto_run: false,
                debounce_ms: 0,
                throttle_ms: 0,
                webhook_filters: Vec::new(),
                webhook_prompt: None,
                webhook_security: Default::default(),
                webhook_dedupe: Default::default(),
                task_title: None,
                task_conversation: Default::default(),
                task_checkout: Default::default(),
                on_busy: Default::default(),
            },
        },
    ] {
        runtime
            .command(ReactiveCommand::Apply { change })
            .await
            .unwrap();
    }
    (directory, runtime, app, source, meeting)
}

#[tokio::test]
async fn recording_stop_cannot_trigger_transcribed_before_durable_finalization() {
    let (_directory, runtime, app, source, meeting) = setup("meeting.transcribed").await;
    app.meetings()
        .append_segment(bruhs_models::TranscriptSegment {
            id: "segment-1".into(),
            meeting_id: meeting.id.clone(),
            speaker_id: None,
            start_ms: 0,
            end_ms: 1_000,
            text: "A live pass already has text".into(),
            confidence: 0.9,
            partial: false,
            speaker_confidence: None,
        })
        .await
        .unwrap();
    reconcile(&runtime, &app, std::slice::from_ref(&source), None)
        .await
        .unwrap();
    assert!(runtime.snapshot().await.unwrap().events.is_empty());
    runtime
        .record_app_completion("meeting.transcribed", &meeting.id)
        .await
        .unwrap();
    reconcile(
        &runtime,
        &app,
        std::slice::from_ref(&source),
        Some(&meeting.id),
    )
    .await
    .unwrap();
    reconcile(&runtime, &app, std::slice::from_ref(&source), None)
        .await
        .unwrap();
    let snapshot = runtime.snapshot().await.unwrap();
    assert_eq!(snapshot.events.len(), 1);
    assert_eq!(snapshot.runs.len(), 1);
    assert_eq!(
        snapshot.events[0].payload["transcript"],
        "[0ms] A live pass already has text\n"
    );
}

#[tokio::test]
async fn summary_tail_changes_are_not_lost_when_context_is_truncated() {
    let (_directory, runtime, app, source, meeting) = setup("meeting.summary").await;
    let id = meeting.id.parse().unwrap();
    let mut summary = bruhs_models::MeetingSummary {
        tldr: "x".repeat(CONTEXT_BYTES + 100),
        action_items: Vec::new(),
        decisions: Vec::new(),
        topics: Vec::new(),
        generated_by: "fixture".into(),
        generated_at: 1,
    };
    app.meetings()
        .patch_meeting_summary(&id, summary.clone())
        .await
        .unwrap();
    reconcile(&runtime, &app, std::slice::from_ref(&source), None)
        .await
        .unwrap();
    summary
        .tldr
        .push_str(" a changed decision beyond the preview");
    app.meetings()
        .patch_meeting_summary(&id, summary)
        .await
        .unwrap();
    reconcile(&runtime, &app, std::slice::from_ref(&source), None)
        .await
        .unwrap();
    let snapshot = runtime.snapshot().await.unwrap();
    assert_eq!(snapshot.events.len(), 2);
    assert_eq!(
        snapshot.events[0].payload["summary"],
        snapshot.events[1].payload["summary"]
    );
    assert_ne!(
        snapshot.events[0].payload["summary_digest"],
        snapshot.events[1].payload["summary_digest"]
    );
    assert_eq!(snapshot.events[0].payload["context_truncated"], true);
}

#[tokio::test]
async fn reconcile_recovers_missed_events_without_duplicate_or_audio_path() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let runtime = ReactiveRuntime::open(dir.path().join("reactive.sqlite3"))
        .await
        .unwrap();
    let app = AppState::new();
    let mut meeting = Meeting::new("Review", 1_000.0);
    meeting.status = MeetingStatus::Ended;
    meeting.audio_path = Some("/private/audio.wav".into());
    app.meetings().create_meeting(meeting).await.unwrap();
    let source = EventSource {
        id: "meetings".into(),
        name: "Finished meetings".into(),
        enabled: true,
        kind: SourceKind::AppEvent {
            topic: "meeting.completed".into(),
        },
    };
    runtime
        .command(ReactiveCommand::Apply {
            change: ReactiveChange::SaveSource {
                source: source.clone(),
            },
        })
        .await
        .unwrap();
    // Explicit sources passed here exercise reconciliation without a worker
    // or live provider; ingest still enforces current subscription state.
    runtime
        .command(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAgent {
                agent: bruhs_models::reactive::ReactiveAgent {
                    id: "notes".into(),
                    name: "Notes".into(),
                    instructions: "Draft notes".into(),
                    memory: String::new(),
                    model: "sonnet".into(),
                    project_path: dir.path().to_string_lossy().into_owned(),
                    enabled: true,
                },
            },
        })
        .await
        .unwrap();
    runtime
        .command(ReactiveCommand::Apply {
            change: ReactiveChange::SaveSubscription {
                subscription: bruhs_models::reactive::Subscription {
                    id: "meeting-notes".into(),
                    source_id: source.id.clone(),
                    agent_id: "notes".into(),
                    instructions: "Review meeting".into(),
                    enabled: true,
                    auto_run: false,
                    debounce_ms: 0,
                    throttle_ms: 0,
                    webhook_filters: Vec::new(),
                    webhook_prompt: None,
                    webhook_security: Default::default(),
                    webhook_dedupe: Default::default(),
                    task_title: None,
                    task_conversation: Default::default(),
                    task_checkout: Default::default(),
                    on_busy: Default::default(),
                },
            },
        })
        .await
        .unwrap();
    reconcile(&runtime, &app, std::slice::from_ref(&source), None)
        .await
        .unwrap();
    reconcile(&runtime, &app, std::slice::from_ref(&source), None)
        .await
        .unwrap();
    let snapshot = runtime.snapshot().await.unwrap();
    assert_eq!(snapshot.events.len(), 1);
    assert_eq!(snapshot.runs.len(), 1);
    assert!(!serde_json::to_string(&snapshot.events)
        .unwrap()
        .contains("audio.wav"));
}
