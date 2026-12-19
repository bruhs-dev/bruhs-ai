use super::*;

#[test]
fn host_must_be_loopback_without_credentials() {
    for host in [
        "127.0.0.1:3002",
        "localhost",
        "[::1]:3002",
        "capture.bruhs.localhost:1355",
    ] {
        assert!(local_authority(host), "{host}");
    }
    for host in [
        "evil.test",
        "localhost.evil.test",
        "evil@localhost",
        "127.0.0.2",
        "localhost:99999",
        ".localhost",
        "a..localhost",
    ] {
        assert!(!local_authority(host), "{host}");
    }
}

#[tokio::test]
async fn browser_requests_cannot_reach_handlers_even_without_preflight() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let app = axum::Router::new()
        .route(
            "/",
            axum::routing::post(move || async move {
                seen.fetch_add(1, Ordering::SeqCst);
                StatusCode::NO_CONTENT
            }),
        )
        .layer(axum::middleware::from_fn(guard));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    #[expect(
        clippy::disallowed_methods,
        reason = "bruhs-capture does not depend on bruhs-core"
    )]
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    // Every browser origin is refused, loopback ones and the dev
    // `*.localhost` names included: browsers go through bruhs-server.
    for origin in [
        "https://evil.test",
        "null",
        "http://localhost.evil.test",
        "http://localhost:8088",
        "http://127.0.0.1:3001",
        "https://bruhs.localhost",
    ] {
        assert_eq!(
            client
                .post(&url)
                .header("origin", origin)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN,
            "{origin}"
        );
    }
    let preflight = client
        .request(reqwest::Method::OPTIONS, &url)
        .header("origin", "http://localhost:8088")
        .header("access-control-request-method", "POST")
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), StatusCode::FORBIDDEN);
    assert!(!preflight
        .headers()
        .contains_key("access-control-allow-origin"));
    assert_eq!(
        client
            .post(&url)
            .header("host", "rebinding.evil.test")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    for site in ["cross-site", "same-site"] {
        assert_eq!(
            client
                .post(&url)
                .header("sec-fetch-site", site)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    // Native clients send no Origin.
    assert_eq!(
        client.post(&url).send().await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
    let _ = server.await;
}
