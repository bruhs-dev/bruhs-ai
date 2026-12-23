use super::*;
use bruhs_core::AppState;
use std::sync::Arc;

/// PEOPLE-14: deleting a meeting deletes the observations derived from
/// it, and contact caches are told to refetch.
#[tokio::test]
async fn deleting_a_meeting_drops_its_observations_and_announces_it() {
    let state = Arc::new(AppState::new());
    let Json(meeting) = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Sync".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    let mut person = bruhs_models::PersonProfile::new("Ada");
    person.observations.push(bruhs_models::PersonObservation {
        at_meeting_id: meeting.id.clone(),
        kind: bruhs_models::ObservationKind::Topic,
        text: "Derived from the deleted meeting".into(),
        created_at: 1,
    });
    let person = state.meetings().upsert_person(person).await.unwrap();
    let mut events = state.subscribe_meeting_events();
    let status = delete_meeting(State(state.clone()), Path(meeting.id.parse().unwrap()))
        .await
        .unwrap();
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        events.try_recv().unwrap(),
        bruhs_models::MeetingEvent::PeopleUpdated
    );
    assert!(state
        .meetings()
        .get_person(&person.id)
        .await
        .unwrap()
        .unwrap()
        .observations
        .is_empty());
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    let error = delete_meeting(State(state.clone()), Path(meeting.id.parse().unwrap()))
        .await
        .unwrap_err();
    assert_eq!(error.status(), StatusCode::NOT_FOUND);
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
}

/// A meeting with no derived observations is deleted without telling
/// contact caches to refetch, and no contact changes.
#[tokio::test]
async fn deleting_a_meeting_without_observations_announces_nothing() {
    let state = Arc::new(AppState::new());
    let Json(meeting) = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Sync".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    let mut person = bruhs_models::PersonProfile::new("Ada");
    person.observations.push(bruhs_models::PersonObservation {
        at_meeting_id: "another-meeting".into(),
        kind: bruhs_models::ObservationKind::Topic,
        text: "Derived from a meeting that stays".into(),
        created_at: 1,
    });
    let person = state.meetings().upsert_person(person).await.unwrap();
    let mut events = state.subscribe_meeting_events();
    let status = delete_meeting(State(state.clone()), Path(meeting.id.parse().unwrap()))
        .await
        .unwrap();
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(state
        .meetings()
        .get_meeting(&meeting.id)
        .await
        .unwrap()
        .is_none());
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    assert_eq!(
        state.meetings().get_person(&person.id).await.unwrap(),
        Some(person)
    );
}

#[tokio::test]
async fn failed_meeting_delete_preserves_data_and_announces_nothing() {
    let state = Arc::new(AppState::new());
    let Json(meeting) = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Kept".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    let mut person = bruhs_models::PersonProfile::new("Ada");
    person.updated_at = i64::MAX;
    person.observations.push(bruhs_models::PersonObservation {
        at_meeting_id: meeting.id.clone(),
        kind: bruhs_models::ObservationKind::Topic,
        text: "Kept when deletion fails".into(),
        created_at: 1,
    });
    let person = state.meetings().upsert_person(person).await.unwrap();
    let mut events = state.subscribe_meeting_events();
    let error = delete_meeting(State(state.clone()), Path(meeting.id.parse().unwrap()))
        .await
        .unwrap_err();
    assert_eq!(error.status(), StatusCode::CONFLICT);
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    assert_eq!(
        state.meetings().get_meeting(&meeting.id).await.unwrap(),
        Some(meeting)
    );
    assert_eq!(
        state.meetings().get_person(&person.id).await.unwrap(),
        Some(person)
    );
}

#[tokio::test]
async fn create_then_list_returns_one() {
    let state = Arc::new(AppState::new());
    let _: Json<Meeting> = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Sync".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    let listed = list_meetings(State(state)).await.unwrap();
    assert_eq!(listed.0.len(), 1);
    assert_eq!(listed.0[0].title, "Sync");
}

#[tokio::test]
async fn create_rejects_empty_title() {
    let state = Arc::new(AppState::new());
    let res: Result<Json<Meeting>, _> = create_meeting(
        State(state),
        Json(CreateMeetingRequest {
            title: "   ".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await;
    assert!(res.is_err());
}

#[tokio::test]
async fn stop_unknown_meeting_404s() {
    let state = Arc::new(AppState::new());
    let res = stop_meeting(
        State(state),
        Path("missing".parse().unwrap()),
        Json(StopMeetingRequest { ended_at_ms: 5.0 }),
    )
    .await;
    assert!(matches!(res, Err(AppError::NotFound(_))));
}

// ── Phase 3d: link_speaker ────────────────────────────────────────────────

#[tokio::test]
async fn link_speaker_happy_path() {
    use bruhs_models::PersonProfile;

    let state = Arc::new(AppState::new());

    // Create meeting.
    let m = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Sync".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    let mid = m.0.id.clone();

    // Create person.
    let alice = PersonProfile::new("Alice");
    let pid = alice.id.clone();
    state.meetings().upsert_person(alice).await.unwrap();

    // Link "them_1" → Alice.
    let result = link_speaker(
        State(state.clone()),
        Path((
            mid.parse().unwrap(),
            "them_1".parse().unwrap(),
            pid.parse().unwrap(),
        )),
    )
    .await
    .unwrap();

    let sp = result.0.speakers.iter().find(|s| s.id == "them_1").unwrap();
    assert_eq!(sp.label, "Alice");
    assert_eq!(sp.person_id.as_deref(), Some(pid.as_str()));
}

#[tokio::test]
async fn link_speaker_missing_meeting_is_not_found() {
    use bruhs_models::PersonProfile;

    let state = Arc::new(AppState::new());
    let alice = PersonProfile::new("Alice");
    let pid = alice.id.clone();
    state.meetings().upsert_person(alice).await.unwrap();

    let result = link_speaker(
        State(state),
        Path((
            "ghost-meeting".parse().unwrap(),
            "them_1".parse().unwrap(),
            pid.parse().unwrap(),
        )),
    )
    .await;
    assert!(matches!(result, Err(AppError::NotFound(_))));
}

#[tokio::test]
async fn link_speaker_missing_person_is_not_found() {
    let state = Arc::new(AppState::new());

    let m = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Sync".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    let mid = m.0.id.clone();

    let result = link_speaker(
        State(state),
        Path((
            mid.parse().unwrap(),
            "them_1".parse().unwrap(),
            "ghost-person".parse().unwrap(),
        )),
    )
    .await;
    assert!(matches!(result, Err(AppError::NotFound(_))));
}

/// An unknown meeting or speaker is a 404 (it used to be a 400).
#[tokio::test]
async fn patch_speaker_unknown_meeting_or_speaker_is_not_found() {
    let state = Arc::new(AppState::new());
    let Json(meeting) = create_meeting(
        State(state.clone()),
        Json(CreateMeetingRequest {
            title: "Sync".into(),
            started_at_ms: 1.0,
            calendar_event_id: None,
        }),
    )
    .await
    .unwrap();
    for (meeting_id, speaker_id) in [("ghost", "them_1"), (meeting.id.as_str(), "ghost")] {
        let result = patch_speaker(
            State(state.clone()),
            Path((meeting_id.parse().unwrap(), speaker_id.parse().unwrap())),
            Json(PatchSpeakerBody {
                label: "Alice".into(),
            }),
        )
        .await;
        assert!(
            matches!(result, Err(AppError::NotFound(_))),
            "{meeting_id}/{speaker_id}"
        );
    }
}

/// A store refusing the chat link as invalid input is the client's
/// error (400), not a 500.
#[test]
fn chat_creation_errors_keep_their_status() {
    use bruhs_core::MeetingStoreError;
    let invalid = AppError::from(CreateThreadError::MeetingStore(
        MeetingStoreError::InvalidInput("failed meeting".into()),
    ));
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    let missing = AppError::from(CreateThreadError::MeetingNotFound("m-1".parse().unwrap()));
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

/// A path id that is not a valid id is a 400 before the store is
/// touched (`%2F` decodes to `/`, `%3F` to `?`, `%25` to `%`).
#[tokio::test]
async fn malformed_path_ids_are_bad_requests() {
    let state = Arc::new(AppState::new());
    let app = axum::Router::new()
        .route("/api/meetings/{id}", axum::routing::get(get_meeting))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/meetings", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = bruhs_core::http_client::client();
    for id in ["a%2Fb", "a%3Fb", "a%25b"] {
        let status = client
            .get(format!("{base}/{id}"))
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{id}");
    }
    let status = client
        .get(format!("{base}/missing"))
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND);
    server.abort();
}

#[tokio::test]
async fn matching_meeting_delete_refuses_a_reused_id_and_requires_an_explicit_version() {
    let app = Arc::new(
        AppState::builder()
            .secret_store(bruhs_core::secrets::SecretStore::in_memory())
            .connections(bruhs_core::connections::Connections::in_memory())
            .build(),
    );
    let config =
        crate::config::Config::from_settings(crate::config::Settings { port: Some("0") }).unwrap();
    let headers = config.access.owner_headers();
    let router = crate::router(crate::config::ServerState {
        app: app.clone(),
        config: Arc::new(config),
        updates: bruhs_core::updates::UpdateChecker::new(bruhs_core::updates::BuildInfo::new(
            "", "", "unused",
        )),
    });
    let mut record = bruhs_models::Meeting::new("Garden", 1234.);
    record.status = bruhs_models::MeetingStatus::Ended;
    record.ended_at_ms = Some(9934.);
    let m = app.meetings().create_meeting(record).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let route = format!(
        "http://{}/api/meetings/{}/matching",
        listener.local_addr().unwrap(),
        m.id
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = bruhs_core::http_client::builder()
        .default_headers(headers)
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .unwrap();
    let mut version = serde_json::json!({"started_at_ms":1.0,"created_at":m.created_at,"updated_at":m.updated_at});
    let status = client
        .delete(&route)
        .json(&version)
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "Owner route did not compare the confirmed recording identity"
    );
    assert!(!client
        .delete(&route)
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    assert_eq!(
        app.meetings().get_meeting(&m.id).await.unwrap().as_ref(),
        Some(&m)
    );
    version["started_at_ms"] = serde_json::json!(m.started_at_ms);
    let untrusted = bruhs_core::http_client::builder()
        .no_proxy()
        .build()
        .unwrap();
    assert_eq!(
        untrusted
            .delete(&route)
            .json(&version)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let response = client.delete(&route).json(&version).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        response
            .headers()
            .get("x-bruhs-matching-meeting-deleted")
            .unwrap(),
        "1"
    );
    assert!(app.meetings().get_meeting(&m.id).await.unwrap().is_none());
    server.abort();
}
