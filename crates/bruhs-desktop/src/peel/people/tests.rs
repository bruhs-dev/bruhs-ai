use super::*;
use bruhs_mock_http::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::PersonMergeResolution;
use std::sync::Arc;

fn profile(id: &str, name: &str) -> PersonProfile {
    PersonProfile {
        id: id.into(),
        ..PersonProfile::new(name)
    }
}

async fn fixture(people: &[PersonProfile]) -> (MockServer, ServerClient) {
    let mock = MockServer::start().await;
    let client = ServerClient::new(mock.uri(), mock.uri()).expect("mock service");
    Mock::given(method("GET"))
        .and(path("/api/people"))
        .respond_with(ResponseTemplate::new(200).set_body_json(people))
        .expect(1)
        .mount(&mock)
        .await;
    (mock, client)
}

#[tokio::test]
async fn people_guard_rejects_stale_and_ambiguous_contacts_before_any_owner_write() {
    let before = profile("a", "Jo");
    let mut target = profile("b", "Jo");
    for people in [
        vec![before.clone(), target.clone()],
        vec![before.clone(), before.clone(), target.clone()],
    ] {
        let (mock, client) = fixture(&people).await;
        target.updated_at += 1;
        assert_eq!(
            apply(
                &client,
                &before,
                &PersonChange::Merge(Arc::new(target.clone()))
            )
            .await,
            Err(CHANGED)
        );
        assert_eq!(mock.received_requests().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn people_merge_retry_checks_exact_redirect_without_repeating_the_server_write() {
    let mut before = profile("duplicate", "Jo");
    before.tracked = false;
    let target = profile("target", "Josephine");
    let change = PersonChange::Merge(Arc::new(target.clone()));
    let mut after = target.clone();
    after.tracked = false;
    after.updated_at = 2;
    after.aliases = vec!["Jo".into()];
    let (mock, client) = fixture(&[before.clone(), target]).await;
    Mock::given(method("POST"))
        .and(path("/api/people/duplicate/merge_into/target"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&after))
        .expect(1)
        .mount(&mock)
        .await;
    assert_eq!(apply(&client, &before, &change).await, Ok(after.clone()));
    let (retry, client) = fixture(std::slice::from_ref(&after)).await;
    let link = PersonMergeResolution {
        source_id: before.id.clone(),
        target: after.clone(),
    };
    Mock::given(method("POST"))
        .and(path("/api/people/resolve-merges"))
        .respond_with(ResponseTemplate::new(200).set_body_json([link]))
        .expect(1)
        .mount(&retry)
        .await;
    assert_eq!(apply(&client, &before, &change).await, Ok(after));
    assert_eq!(retry.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn people_rename_hides_owner_denials_and_rejects_an_unrelated_reply() {
    let before = profile("a", "Jo");
    let change = PersonChange::Rename("Josephine".into());
    for response in [
        ResponseTemplate::new(403).set_body_string("secret owner message"),
        ResponseTemplate::new(200).set_body_json(profile("other", "Josephine")),
    ] {
        let (mock, client) = fixture(std::slice::from_ref(&before)).await;
        Mock::given(method("PATCH"))
            .and(path("/api/people/a/rename"))
            .respond_with(response)
            .expect(1)
            .mount(&mock)
            .await;
        assert_eq!(apply(&client, &before, &change).await, Err(FAILED));
    }
}

#[tokio::test]
async fn people_invalid_ids_never_reach_the_owner_service() {
    let mock = MockServer::start().await;
    let client = ServerClient::new(mock.uri(), mock.uri()).expect("mock server");
    for id in ["../other", "no%2Fpath", "name ", " other"] {
        assert_eq!(
            apply(&client, &profile(id, "Jo"), &PersonChange::Track(false)).await,
            Err(CHANGED)
        );
    }
    assert!(mock.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn people_create_confirms_exact_ack_and_retry_without_accepting_unrelated_profiles() {
    let requested = profile("synthetic", "Avery");
    let mut changed = requested.clone();
    changed.id = "other".into();
    let mut opted_out = requested.clone();
    opted_out.tracked = false;
    for (status, response, expected) in [
        (201u16, &requested, Ok(requested.clone())),
        (200, &requested, Ok(requested.clone())),
        (200, &changed, Err(CHANGED)),
        (200, &opted_out, Err(CHANGED)),
        (403, &requested, Err(FAILED)),
    ] {
        let mock = MockServer::start().await;
        let client = ServerClient::new(mock.uri(), mock.uri()).expect("mock service");
        Mock::given(method("POST"))
            .and(path("/api/people"))
            .respond_with(ResponseTemplate::new(status).set_body_json(response))
            .expect(1)
            .mount(&mock)
            .await;
        assert_eq!(create(&client, &opted_out).await, Err(CHANGED));
        let mut hidden = requested.clone();
        hidden.voice_embedding = Some(vec![0.5]);
        assert_eq!(create(&client, &hidden).await, Err(CHANGED));
        assert_eq!(create(&client, &requested).await, expected);
        let requests = mock.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            serde_json::from_slice::<PersonProfile>(&requests[0].body).unwrap(),
            requested
        );
    }
}
