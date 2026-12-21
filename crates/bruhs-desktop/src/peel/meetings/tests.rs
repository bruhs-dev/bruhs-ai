use super::*;
use bruhs_mock_http::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::{MeetingSummary, SummaryGenerationReceipt};
use serde_json::{json, Value};

fn sample() -> Meeting {
    let mut m = Meeting::new("Review", 100.);
    m.id = "visit".into();
    m.status = MeetingStatus::Ended;
    m.ended_at_ms = Some(200.);
    m
}
fn generation() -> Checkpoint {
    let request = SummaryGenerationRequest::new("visit".into(), true, false);
    Checkpoint {
        token: request.request_id.clone(),
        minimum_version: 100,
        expected: None,
        generation: Some(request),
    }
}
async fn fixture(before: &Meeting, after: Option<&Meeting>) -> (MockServer, ServerClient) {
    let mock = MockServer::start().await;
    let client = ServerClient::new(mock.uri(), mock.uri())
        .unwrap()
        .local_owner_client()
        .unwrap();
    Mock::given(method("GET"))
        .and(path("/api/meetings/visit"))
        .respond_with(ResponseTemplate::new(200).set_body_json(before))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    if let Some(after) = after {
        Mock::given(method("GET"))
            .and(path("/api/meetings/visit"))
            .respond_with(ResponseTemplate::new(200).set_body_json(after))
            .mount(&mock)
            .await;
    }
    (mock, client)
}
#[tokio::test]
async fn meeting_owner_chat_requires_matching_thread_recording_and_server_binding() {
    let before = sample();
    let mut after = before.clone();
    after.thread_id = Some("garden".into());
    after.updated_at += 1;
    for (thread, meeting, ok) in [
        ("garden", "visit", true),
        ("other", "visit", false),
        ("garden", "other", false),
    ] {
        let (mock, client) = fixture(&before, Some(&after)).await;
        Mock::given(method("POST")).and(path("/api/meetings/visit/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":thread,"meeting_id":meeting,"updated_at":201,"title":"Review","system_prompt":"private"}))).expect(1).mount(&mock).await;
        let result = chat(&client, &before).await;
        assert_eq!(result.is_ok(), ok);
        if ok {
            assert_eq!(result.unwrap(), after);
        }
        assert!(mock
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.body.is_empty()));
    }
}
#[tokio::test]
async fn meeting_owner_mismatched_recording_stops_before_any_mutation() {
    let before = sample();
    let mut other = before.clone();
    other.started_at_ms += 1.;
    let action = Action::Generate {
        extract: true,
        replace: false,
    };
    for chat_requested in [true, false] {
        let (mock, client) = fixture(&other, None).await;
        if chat_requested {
            assert_eq!(chat(&client, &before).await.unwrap_err(), CHANGED);
        } else {
            assert_eq!(
                perform(&client, &before, action, &generation(), None)
                    .await
                    .unwrap_err()
                    .message,
                CHANGED
            );
        }
        let calls = mock.received_requests().await.unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method.as_str(), "GET");
    }
}
#[tokio::test]
async fn meeting_owner_generation_transmits_only_saved_intent_then_verifies_summary() {
    let before = sample();
    let mut after = before.clone();
    let summary = MeetingSummary {
        tldr: "Check irrigation".into(),
        decisions: vec![],
        action_items: vec![],
        topics: vec![],
        generated_at: 201,
        generated_by: "demo".into(),
    };
    after.updated_at += 1;
    after.summary = Some(summary.clone());
    for accepted in [true, false] {
        let (mock, client) = fixture(&before, Some(if accepted { &after } else { &before })).await;
        let checkpoint = generation();
        Mock::given(method("POST"))
            .and(path("/api/meetings/visit/summarize"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&summary))
            .expect(1)
            .mount(&mock)
            .await;
        let result = perform(
            &client,
            &before,
            Action::Generate {
                extract: true,
                replace: false,
            },
            &checkpoint,
            Some("claude-test".into()),
        )
        .await;
        assert_eq!(result.is_ok(), accepted);
        let calls = mock.received_requests().await.unwrap();
        assert_eq!(calls.len(), 3);
        let sent = calls[1].body_json::<Value>().unwrap();
        assert_eq!(sent["request_id"], checkpoint.token);
        assert_eq!(sent["extract_observations"], true);
        assert_eq!(sent["replace_observations"], false);
        assert_eq!(sent["model"], "claude-test");
        assert!(sent.get("transcript").is_none());
    }
}
#[tokio::test]
async fn meeting_owner_cancellation_and_restart_validate_exact_receipt_without_generation() {
    let before = sample();
    for action in [Action::LoadLatest, Action::CancelGeneration] {
        for case in 0..3 {
            let (mock, client) = fixture(&before, Some(&before)).await;
            let mut checkpoint = generation();
            if action == Action::CancelGeneration {
                checkpoint.token = "foreign-review".into();
                checkpoint
                    .generation
                    .as_mut()
                    .unwrap()
                    .request_id
                    .clone_from(&checkpoint.token);
            }
            let mut request = checkpoint.generation.clone().unwrap();
            if case == 1 {
                request.extract_observations = false;
            }
            let receipt = SummaryGenerationReceipt {
                request,
                state: if case == 2 {
                    SummaryGenerationState::Pending
                } else {
                    SummaryGenerationState::Cancelled
                },
            };
            let verb = if action == Action::LoadLatest {
                "GET"
            } else {
                "DELETE"
            };
            Mock::given(method(verb))
                .and(path(format!(
                    "/api/meetings/visit/generations/{}",
                    checkpoint.token
                )))
                .respond_with(ResponseTemplate::new(200).set_body_json(receipt))
                .expect(1)
                .mount(&mock)
                .await;
            let result = perform(&client, &before, action, &checkpoint, None).await;
            assert_eq!(result.is_ok(), case == 0);
            let calls = mock.received_requests().await.unwrap();
            assert!(calls
                .iter()
                .all(|r| r.method.as_str() == "GET" || r.method.as_str() == verb));
            if action == Action::CancelGeneration {
                assert_eq!(
                    calls[1].body_json::<Value>().unwrap(),
                    json!({"extract_observations":true,"replace_observations":false})
                );
            }
        }
    }
}

#[tokio::test]
async fn meeting_owner_delete_never_downgrades_to_an_unconditional_request() {
    let before = sample();
    for (status, marker) in [
        (404, false),
        (409, false),
        (204, false),
        (200, true),
        (204, true),
    ] {
        let (mock, client) = fixture(&before, None).await;
        let mut response = ResponseTemplate::new(status);
        if marker {
            response =
                response.insert_header(bruhs_core::meetings::MeetingDeletion::CONFIRMED, "1");
        }
        Mock::given(method("DELETE"))
            .and(path("/api/meetings/visit/matching"))
            .respond_with(response)
            .expect(1)
            .mount(&mock)
            .await;
        let result = remove(&client, &before).await;
        assert_eq!(result.is_ok(), status == 204 && marker);
        let calls = mock.received_requests().await.unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[1].body_json::<Value>().unwrap(),
            json!({"created_at":before.created_at,"updated_at":before.updated_at,"started_at_ms":before.started_at_ms})
        );
    }
    for field in ["live", "version", "identity", "text"] {
        let mut changed = before.clone();
        match field {
            "live" => changed.status = MeetingStatus::Live,
            "version" => changed.updated_at += 1,
            "identity" => changed.started_at_ms += 1.,
            _ => changed.title = "Another recording".into(),
        }
        let (mock, client) = fixture(&changed, None).await;
        assert!(remove(&client, &before).await.is_err());
        assert_eq!(mock.received_requests().await.unwrap().len(), 1);
    }
}
