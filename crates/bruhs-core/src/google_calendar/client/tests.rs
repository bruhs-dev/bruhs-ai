use super::*;
use bruhs_mock_http::matchers::{method, path};
use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn list_events_happy_path_returns_items_and_next_sync_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [
                {
                    "id": "evt-1",
                    "status": "confirmed",
                    "summary": "Sync",
                    "start": { "dateTime": "2026-05-15T09:00:00-07:00" },
                    "end":   { "dateTime": "2026-05-15T10:00:00-07:00" }
                },
                {
                    "id": "evt-2",
                    "status": "cancelled"
                }
            ],
            "nextSyncToken": "tok-abc"
        })))
        .mount(&server)
        .await;

    let client = CalendarClient::with_base(server.uri());
    let req = ListEventsRequest {
        calendar_id: "primary".into(),
        time_min_rfc3339: Some("2026-05-14T00:00:00Z".into()),
        time_max_rfc3339: Some("2026-05-29T00:00:00Z".into()),
        ..Default::default()
    };
    let resp = client.list_events("at", &req).await.unwrap();
    assert_eq!(resp.items.len(), 2);
    assert_eq!(resp.items[0].id, "evt-1");
    assert_eq!(resp.items[1].status.as_deref(), Some("cancelled"));
    assert_eq!(resp.next_sync_token.as_deref(), Some("tok-abc"));
}

#[tokio::test]
async fn list_events_returns_status_error_on_401() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(401).set_body_string(r#"{"error":"unauthorized"}"#))
        .mount(&server)
        .await;
    let client = CalendarClient::with_base(server.uri());
    let req = ListEventsRequest {
        calendar_id: "primary".into(),
        ..Default::default()
    };
    let err = client.list_events("at", &req).await.unwrap_err();
    match err {
        OAuthError::Status { status, .. } => assert_eq!(status, 401),
        _ => panic!("expected Status, got {err:?}"),
    }
}

#[tokio::test]
async fn list_events_with_sync_token_omits_time_bounds() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/calendars/primary/events"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [], "nextSyncToken": "tok-2"
        })))
        .mount(&server)
        .await;
    let client = CalendarClient::with_base(server.uri());
    let req = ListEventsRequest {
        calendar_id: "primary".into(),
        time_min_rfc3339: Some("ignored".into()),
        sync_token: Some("tok-1".into()),
        ..Default::default()
    };
    let resp = client.list_events("at", &req).await.unwrap();
    let received = server.received_requests().await.unwrap();
    assert_eq!(received.len(), 1);
    let url = received[0].url.to_string();
    assert!(url.contains("syncToken=tok-1"), "actual url: {url}");
    assert!(
        !url.contains("timeMin="),
        "syncToken path must NOT include timeMin"
    );
    assert_eq!(resp.next_sync_token.as_deref(), Some("tok-2"));
}

#[tokio::test]
async fn list_calendars_happy_path() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/users/me/calendarList"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "items": [
                {
                    "id": "primary",
                    "summary": "Bryant",
                    "primary": true,
                    "accessRole": "owner",
                    "backgroundColor": "#7986cb"
                },
                {
                    "id": "abc@group.calendar.google.com",
                    "summary": "Team",
                    "accessRole": "reader",
                    "backgroundColor": "#33b679"
                }
            ]
        })))
        .mount(&server)
        .await;
    let client = CalendarClient::with_base(server.uri());
    let resp = client.list_calendars("at").await.unwrap();
    assert_eq!(resp.items.len(), 2);
    assert_eq!(resp.items[0].id, "primary");
    assert!(resp.items[0].primary);
    assert_eq!(resp.items[1].access_role.as_deref(), Some("reader"));
}
