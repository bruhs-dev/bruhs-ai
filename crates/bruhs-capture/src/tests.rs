use super::*;

/// Every route but `/health` answers 401 without the launch token.
#[tokio::test]
async fn routes_require_the_launch_token() {
    let (_root, mut state) = state::isolated_state();
    state.permission = capture::PermissionCache::new(|| capture::PermissionStatus::NotDetermined);
    let (app, authorized) = test_router(Arc::new(state));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    #[expect(
        clippy::disallowed_methods,
        reason = "bruhs-capture does not depend on bruhs-core"
    )]
    let anonymous = reqwest::Client::builder().no_proxy().build().unwrap();
    let wrong = format!("Bearer {}", auth::DaemonToken::generate().as_str());
    for (method, path) in [
        ("GET", "/status"),
        #[cfg(target_os = "macos")]
        ("POST", "/capture/audio-access"),
        ("GET", "/activity-monitor"),
        ("GET", "/capture/session"),
        ("POST", "/capture/session"),
        ("POST", "/capture/session/stop"),
        ("POST", "/capture/start"),
        ("POST", "/capture/stop"),
        ("GET", "/events"),
        ("GET", "/recovery"),
        ("GET", "/recovery/failures"),
        ("GET", "/segments/m"),
        ("GET", "/centroids/m"),
        ("GET", "/ocr/m"),
        ("POST", "/enroll/p"),
    ] {
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        let url = format!("{base}{path}");
        for request in [
            anonymous.request(method.clone(), &url),
            anonymous
                .request(method.clone(), &url)
                .header("authorization", &wrong),
            anonymous
                .request(method.clone(), &url)
                .header("authorization", "Basic Zm9vOmJhcg=="),
        ] {
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), 401, "{method} {path}");
            assert_eq!(response.headers()["www-authenticate"], "Bearer");
        }
    }
    assert_eq!(
        anonymous
            .get(format!("{base}/health"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        authorized
            .get(format!("{base}/status"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    server.abort();
}
