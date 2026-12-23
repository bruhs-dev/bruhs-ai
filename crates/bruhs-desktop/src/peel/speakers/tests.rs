use super::*;
use bruhs_mock_http::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::{MeetingStatus, PersonProfile, Speaker, TranscriptSegment};
use std::sync::Arc;

fn review(link: bool) -> SpeakerReview {
    let mut before = Meeting::new("Site visit", 100.);
    before.status = MeetingStatus::Ended;
    before.id = "site".into();
    let segment = TranscriptSegment {
        id: "a".into(),
        meeting_id: "site".into(),
        speaker_id: Some("them".into()),
        start_ms: 1,
        end_ms: 5,
        text: "Check trees".into(),
        partial: false,
        confidence: 0.9,
        speaker_confidence: None,
    };
    SpeakerReview {
        before: Arc::new(before),
        segments: Arc::from([segment]),
        speaker_id: "them".into(),
        change: if link {
            SpeakerChange::Link(Arc::new(PersonProfile {
                id: "pat".into(),
                ..PersonProfile::new("Pat")
            }))
        } else {
            SpeakerChange::Rename("Pat".into())
        },
    }
}

async fn fixture(review: &SpeakerReview, meeting: &Meeting) -> (MockServer, ServerClient) {
    let mock = MockServer::start().await;
    let client = ServerClient::new(mock.uri(), mock.uri()).unwrap();
    for (url, data) in [
        ("/api/meetings/site", serde_json::to_value(meeting).unwrap()),
        (
            "/api/meetings/site/segments",
            serde_json::to_value(&review.segments).unwrap(),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(url))
            .respond_with(ResponseTemplate::new(200).set_body_json(data))
            .mount(&mock)
            .await;
    }
    (mock, client)
}

async fn contacts(mock: &MockServer, people: &[PersonProfile]) {
    Mock::given(method("GET"))
        .and(path("/api/people"))
        .respond_with(ResponseTemplate::new(200).set_body_json(people))
        .mount(mock)
        .await;
}

fn changed(review: &SpeakerReview) -> Meeting {
    let mut saved = review.before.as_ref().clone();
    saved.updated_at += 1;
    saved.speakers[1] = Speaker {
        id: "them".into(),
        label: "Pat".into(),
        color: None,
        person_id: matches!(review.change, SpeakerChange::Link(_)).then(|| "pat".to_owned()),
    };
    saved
}

#[tokio::test]
async fn speaker_owner_routes_verify_current_recording_and_canonical_result_before_retry() {
    for link in [false, true] {
        let review = review(link);
        let saved = changed(&review);
        for retry in [false, true] {
            let (mock, client) =
                fixture(&review, if retry { &saved } else { &review.before }).await;
            let (verb, url) = if let SpeakerChange::Link(person) = &review.change {
                contacts(&mock, std::slice::from_ref(person.as_ref())).await;
                ("POST", "/api/meetings/site/speakers/them/link/pat")
            } else {
                ("PATCH", "/api/meetings/site/speakers/them")
            };
            Mock::given(method(verb))
                .and(path(url))
                .respond_with(ResponseTemplate::new(200).set_body_json(&saved))
                .expect(u64::from(!retry))
                .mount(&mock)
                .await;
            assert_eq!(apply(&client, &review).await, Ok(saved.clone()));
        }
    }
}

#[tokio::test]
async fn speaker_owner_routes_reject_bad_ids_pending_stale_or_ambiguous_links_without_writing() {
    let mut invalid = review(true);
    let (mock, client) = fixture(&invalid, &invalid.before).await;
    for sid in ["../other", "them%2Fpat", "me", "name:Chris"] {
        invalid.speaker_id = sid.into();
        Arc::make_mut(&mut invalid.segments)[0].speaker_id = Some(sid.into());
        assert_eq!(apply(&client, &invalid).await, Err(CHANGED));
    }
    assert!(mock.received_requests().await.unwrap().is_empty());
    let review = review(true);
    let SpeakerChange::Link(person) = &review.change else {
        panic!()
    };
    for count in [0, 2] {
        let (mock, client) = fixture(&review, &review.before).await;
        contacts(&mock, &vec![person.as_ref().clone(); count]).await;
        assert_eq!(apply(&client, &review).await, Err(CHANGED));
        assert_eq!(mock.received_requests().await.unwrap().len(), 3);
    }
    let mut other = review.before.as_ref().clone();
    other.started_at_ms += 1.;
    let (mock, client) = fixture(&review, &other).await;
    assert_eq!(apply(&client, &review).await, Err(CHANGED));
    assert_eq!(mock.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn speaker_owner_denials_and_mismatched_responses_do_not_leak_details() {
    let review = review(false);
    for response in [
        ResponseTemplate::new(403).set_body_string("owner-secret"),
        ResponseTemplate::new(200).set_body_json(&review.before),
    ] {
        let (mock, client) = fixture(&review, &review.before).await;
        Mock::given(method("PATCH"))
            .and(path("/api/meetings/site/speakers/them"))
            .respond_with(response)
            .expect(1)
            .mount(&mock)
            .await;
        assert_eq!(apply(&client, &review).await, Err(FAILED));
    }
}
