use super::super::client::CalendarClient;
use super::*;
use bruhs_mock_http::matchers::path;
use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};

/// A stalled Google request used to hang the sync loop forever. With the
/// clock paused, tokio jumps straight to whichever timeout fires first.
#[tokio::test(start_paused = true)]
async fn stalled_requests_time_out() {
    let server = MockServer::start().await;
    Mock::given(path("/users/me/calendarList"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "items": [] }))
                .set_delay(REQUEST_TIMEOUT * 10),
        )
        .mount(&server)
        .await;
    let err = CalendarClient::with_base(server.uri())
        .list_calendars("at")
        .await
        .unwrap_err();
    match err {
        OAuthError::Network(e) => assert!(e.is_timeout(), "{e}"),
        other => panic!("expected a timeout, got {other:?}"),
    }
}
