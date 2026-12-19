use super::*;

#[tokio::test]
async fn contact_changes_emit_only_the_committed_identity_and_version() {
    let state = Arc::new(AppState::new());
    let mut events = state.subscribe_meeting_events();
    let (_, Json(created)) = create_person(
        State(state.clone()),
        Json(CreatePersonRequest {
            id: "narrow-contact".into(),
            display_name: "Original".into(),
            created_at: 1,
            updated_at: 1,
        }),
    )
    .await
    .unwrap();
    assert_changed(events.try_recv().unwrap(), &created);
    let Json(renamed) = rename_person(
        State(state.clone()),
        Path(created.id.parse().unwrap()),
        Json(RenamePersonBody {
            display_name: "Renamed".into(),
        }),
    )
    .await
    .unwrap();
    assert_changed(events.try_recv().unwrap(), &renamed);
    let Json(tracked) = patch_person_tracked(
        State(state.clone()),
        Path(created.id.parse().unwrap()),
        Json(PatchPersonTrackedBody { tracked: false }),
    )
    .await
    .unwrap();
    assert_changed(events.try_recv().unwrap(), &tracked);
    let fetched = state.meetings().get_person(&created.id).await.unwrap();
    assert_eq!(fetched, Some(tracked));
    assert!(matches!(
        rename_person(
            State(state.clone()),
            Path(created.id.parse().unwrap()),
            Json(RenamePersonBody {
                display_name: " ".into()
            })
        )
        .await
        .unwrap_err(),
        AppError::BadRequest(_)
    ));
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
}

fn assert_changed(event: MeetingEvent, person: &PersonProfile) {
    assert_eq!(
        serde_json::to_value(event).unwrap(),
        serde_json::json!({
            "kind": "person_changed", "person_id": person.id, "updated_at": person.updated_at,
        })
    );
}

#[tokio::test]
async fn contact_merge_emits_source_identity_without_invalidating_the_directory() {
    let state = Arc::new(AppState::new());
    let source = state
        .meetings()
        .upsert_person(PersonProfile::new("Source"))
        .await
        .unwrap();
    let target = state
        .meetings()
        .upsert_person(PersonProfile::new("Target"))
        .await
        .unwrap();
    let mut events = state.subscribe_meeting_events();
    let Json(merged) = merge_person_into(
        State(state.clone()),
        Path((source.id.parse().unwrap(), target.id.parse().unwrap())),
    )
    .await
    .unwrap();
    assert_eq!(
        serde_json::to_value(events.try_recv().unwrap()).unwrap(),
        serde_json::json!({"kind":"person_merged", "source_id":source.id})
    );
    assert_eq!(state.meetings().get_person(&source.id).await.unwrap(), None);
    assert_eq!(
        state.meetings().get_person(&target.id).await.unwrap(),
        Some(merged)
    );
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
}

fn contact(id: &str, name: &str) -> PersonProfile {
    let mut person = PersonProfile::new(name);
    person.id = id.into();
    person
}

fn id(value: &str) -> Path<PersonId> {
    Path(value.parse().unwrap())
}

/// PEOPLE-04, PEOPLE-09, PEOPLE-10: every People change route answers with
/// the committed records and emits only the identities it changed.
#[tokio::test]
async fn delete_restore_unmerge_and_alias_routes_emit_narrow_events() {
    let state = Arc::new(AppState::new());
    let ada = state
        .meetings()
        .upsert_person(contact("ada", "Ada"))
        .await
        .unwrap();
    state
        .meetings()
        .upsert_person(contact("zoe", "Zoë"))
        .await
        .unwrap();
    let mut events = state.subscribe_meeting_events();

    let Json(deletion) = delete_person(State(state.clone()), id("ada"))
        .await
        .unwrap();
    assert_eq!(deletion.person, ada);
    assert_eq!(
        serde_json::to_value(events.try_recv().unwrap()).unwrap(),
        serde_json::json!({"kind": "person_deleted", "person_id": "ada"})
    );
    assert!(matches!(
        delete_person(State(state.clone()), id("ada"))
            .await
            .unwrap_err(),
        AppError::NotFound(_)
    ));

    let Json(restored) = restore_person(State(state.clone()), id("ada"))
        .await
        .unwrap();
    assert_eq!(restored.display_name, "Ada");
    assert_changed(events.try_recv().unwrap(), &restored);
    assert!(matches!(
        restore_person(State(state.clone()), id("ada"))
            .await
            .unwrap_err(),
        AppError::NotFound(_)
    ));

    let Json(aliased) = set_person_aliases(
        State(state.clone()),
        id("ada"),
        Json(PersonAliasesBody {
            aliases: vec![" Countess ".into()],
        }),
    )
    .await
    .unwrap();
    assert_eq!(aliased.aliases, ["Countess"]);
    assert_changed(events.try_recv().unwrap(), &aliased);
    let refused = set_person_aliases(
        State(state.clone()),
        id("ada"),
        Json(PersonAliasesBody {
            aliases: vec!["Countess".into(), "ZOË".into()],
        }),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&refused, AppError::Conflict(message) if message.contains("Zoë already uses that name")),
        "{refused:?}"
    );

    let Json(_survivor) = merge_person_into(
        State(state.clone()),
        Path(("zoe".parse().unwrap(), "ada".parse().unwrap())),
    )
    .await
    .unwrap();
    assert!(events.try_recv().is_ok(), "the merge event");
    let Json(unmerge) = unmerge_person(State(state.clone()), id("zoe"))
        .await
        .unwrap();
    assert_eq!(unmerge.source.display_name, "Zoë");
    assert_eq!(unmerge.target.aliases, ["Countess"]);
    assert_changed(events.try_recv().unwrap(), &unmerge.source);
    assert_changed(events.try_recv().unwrap(), &unmerge.target);
    assert!(matches!(
        unmerge_person(State(state.clone()), id("zoe"))
            .await
            .unwrap_err(),
        AppError::NotFound(_)
    ));
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
}

async fn serve(state: Arc<AppState>) -> (String, tokio::task::JoinHandle<()>) {
    let app = axum::Router::new()
        .route("/api/people", axum::routing::post(create_person))
        .route("/api/people/{id}/enroll", axum::routing::post(enroll_voice))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, server)
}

/// A person id cannot carry URL structure to the capture daemon: an
/// encoded `../capture/stop` used to reach the daemon's stop route.
/// Unknown people are refused before the daemon is called at all.
#[tokio::test]
async fn enroll_rejects_path_injection_and_unknown_people_before_the_daemon() {
    let (url, server) = serve(Arc::new(AppState::new())).await;
    let client = bruhs_core::http_client::builder()
        .no_proxy()
        .build()
        .unwrap();
    for (id, status) in [
        ("..%2Fcapture%2Fstop", reqwest::StatusCode::BAD_REQUEST),
        ("a%3Fb", reqwest::StatusCode::BAD_REQUEST),
        ("nobody", reqwest::StatusCode::NOT_FOUND),
    ] {
        let response = client
            .post(format!("{url}/api/people/{id}/enroll"))
            .body(vec![0u8; 44])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{id}");
    }
    server.abort();
}

/// Concurrent creates of one id write once: one 201, the rest 200 with
/// the saved contact (check-then-insert used to race).
#[tokio::test]
async fn concurrent_creates_of_one_id_write_once() {
    let state = Arc::new(AppState::new());
    let mut events = state.subscribe_meeting_events();
    let (url, server) = serve(state.clone()).await;
    let client = bruhs_core::http_client::builder()
        .no_proxy()
        .build()
        .unwrap();
    let creates = (0..8).map(|i| {
        let client = client.clone();
        let url = url.clone();
        async move {
            let response = client
                .post(format!("{url}/api/people"))
                .json(&serde_json::json!({
                    "id": "same-contact",
                    "display_name": format!("Name {i}"),
                    "created_at": 1,
                    "updated_at": 1,
                }))
                .send()
                .await
                .unwrap();
            let status = response.status();
            (status, response.json::<PersonProfile>().await.unwrap())
        }
    });
    let results = futures_util::future::join_all(creates).await;
    let created: Vec<_> = results
        .iter()
        .filter(|(status, _)| *status == reqwest::StatusCode::CREATED)
        .collect();
    assert_eq!(created.len(), 1, "{results:?}");
    assert!(results.iter().all(|(_, person)| person == &created[0].1));
    assert!(events.try_recv().is_ok());
    assert!(events.try_recv().is_err(), "one change event");

    let invalid = client
        .post(format!("{url}/api/people"))
        .json(&serde_json::json!({
            "id": "a/b", "display_name": "X", "created_at": 1, "updated_at": 1,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), reqwest::StatusCode::BAD_REQUEST);
    server.abort();
}

#[test]
fn person_from_request_should_trim_and_preserve_client_identity() {
    let person = person_from_request(CreatePersonRequest {
        id: "person-1".to_string(),
        display_name: "  Ada Lovelace  ".to_string(),
        created_at: 10,
        updated_at: 20,
    })
    .expect("valid contact");

    assert_eq!(person.id, "person-1");
    assert_eq!(person.display_name, "Ada Lovelace");
}

#[test]
fn person_from_request_should_reject_blank_names() {
    let result = person_from_request(CreatePersonRequest {
        id: "person-1".to_string(),
        display_name: "  ".to_string(),
        created_at: 10,
        updated_at: 10,
    });

    assert!(matches!(result.unwrap_err(), AppError::BadRequest(_)));
}
