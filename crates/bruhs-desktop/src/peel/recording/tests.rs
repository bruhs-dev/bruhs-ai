use super::*;
use bruhs_mock_http::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::{api::MeetingAudioMode, MeetingStatus, TranscriptionProvider, Uuid};
use serde_json::{json, Value};

#[test]
fn meeting_recording_requires_loopback_services() {
    for (owner, daemon) in [
        ("https://example.invalid", "http://127.0.0.1:3002"),
        ("http://127.0.0.1:3001", "http://example.invalid:3002"),
        ("http://127.0.0.1:3001", "http://127.0.0.1:3002/redirect"),
    ] {
        assert!(ServerClient::new(owner, daemon)
            .unwrap()
            .local_recorder()
            .is_err());
    }
}

#[test]
fn meeting_recording_local_services_preserve_consent_options_and_session_identity() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let token = "a".repeat(64);
    let file = root.path().join("synthetic-token");
    std::fs::write(&file, &token).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let owner = runtime.block_on(MockServer::start());
    let daemon = runtime.block_on(MockServer::start());
    let mut meeting = Meeting::new("Planning", 1000.);
    meeting.id = "planning-1".into();
    let session = CaptureSession {
        meeting_id: meeting.id.clone(),
        generation: Uuid::new_v4(),
    };
    let mut ended = meeting.clone();
    ended.status = MeetingStatus::Ended;
    ended.ended_at_ms = Some(1200.);
    runtime.block_on(async {
        for (endpoint, response) in [
            ("/api/meetings", &meeting),
            ("/api/meetings/planning-1/stop", &ended),
        ] {
            Mock::given(method("POST"))
                .and(path(endpoint))
                .respond_with(ResponseTemplate::new(200).set_body_json(response))
                .expect(1)
                .mount(&owner)
                .await;
        }
        for (verb, endpoint, response) in [
            ("GET", "/capture/session", Value::Null),
            ("POST", "/capture/session", json!(session)),
            (
                "POST",
                "/capture/session/stop",
                json!({"meeting_id":"planning-1","ended_at_ms":1200.}),
            ),
        ] {
            Mock::given(method(verb))
                .and(path(endpoint))
                .and(header("authorization", format!("Bearer {token}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(response))
                .expect(1)
                .mount(&daemon)
                .await;
        }
    });
    let host = Host {
        runtime: runtime.handle().clone(),
        client: ServerClient::new(owner.uri(), daemon.uri())
            .unwrap()
            .with_capture_token_file(Some(file))
            .local_recorder()
            .unwrap(),
    };
    let mut prefs = MeetingPrefs {
        audio_mode: Some(MeetingAudioMode::MicrophoneOnly),
        ..Default::default()
    };
    prefs.transcription.provider = TranscriptionProvider::OpenAiCompatible;
    prefs.transcription.remote_model = "demo".into();
    prefs.diarize.max_speakers = 4;
    assert!(host.active().unwrap().is_none());
    let created = host.create("Planning").unwrap();
    assert_eq!(created, meeting);
    assert_eq!(host.start(&created, &prefs).unwrap(), session);
    let at = host.stop(&session).unwrap();
    assert_eq!(at.as_millis(), 1200);
    assert_eq!(host.finish(&session.meeting_id, at).unwrap(), ended);
    let requests = runtime.block_on(daemon.received_requests()).unwrap();
    assert_eq!(requests.len(), 3);
    let body: Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(body["meeting_id"], "planning-1");
    assert_eq!(body["audio_mode"], "microphone_only");
    assert_eq!(body["transcription"]["remote_model"], "demo");
    assert_eq!(body["max_speakers"], 4);
    assert_eq!(body["video_ocr_enabled"], false);
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[2].body).unwrap(),
        json!(session)
    );
    let requests = runtime.block_on(owner.received_requests()).unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&requests[1].body).unwrap(),
        json!({"ended_at_ms":1200})
    );
}
