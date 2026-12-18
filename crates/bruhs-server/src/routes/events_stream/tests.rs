use super::*;
use axum::response::IntoResponse;

/// A connection opens with the saved usage revision under its name.
#[tokio::test]
async fn a_connection_opens_with_the_usage_revision() {
    let config =
        crate::config::Config::from_settings(crate::config::Settings { port: Some("0") }).unwrap();
    let query = format!("owner={}", config.access.owner_header().1);
    let mut body = get_events_stream(
        State(Arc::new(config)),
        HeaderMap::new(),
        RawQuery(Some(query)),
    )
    .await
    .into_response()
    .into_body()
    .into_data_stream();
    let mut text = String::new();
    while !text.contains("\n\n") {
        let chunk = tokio::time::timeout(std::time::Duration::from_secs(5), body.next())
            .await
            .expect("frame before timeout")
            .expect("stream still open")
            .expect("frame");
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    let frame = text.split("\n\n").next().unwrap();
    assert!(frame.lines().any(|line| line == "event: usage"), "{text}");
    let data = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("usage handshake");
    let revision: String = serde_json::from_str(data).unwrap();
    assert!(revision.len() == 16 && revision.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

/// BNLE-91: a stream opened without this launch's token (another
/// process with no `Origin`, a stale token) gets no frame.
#[tokio::test]
async fn a_connection_without_the_owner_token_gets_nothing() {
    for query in [None, Some(format!("owner={}", "0".repeat(64)))] {
        let config =
            crate::config::Config::from_settings(crate::config::Settings { port: Some("0") })
                .unwrap();
        let mut body =
            get_events_stream(State(Arc::new(config)), HeaderMap::new(), RawQuery(query))
                .await
                .into_response()
                .into_body()
                .into_data_stream();
        let first = tokio::time::timeout(std::time::Duration::from_millis(300), body.next()).await;
        assert!(
            !matches!(&first, Ok(Some(Ok(chunk))) if String::from_utf8_lossy(chunk).contains("event: usage")),
            "{first:?}"
        );
    }
}
