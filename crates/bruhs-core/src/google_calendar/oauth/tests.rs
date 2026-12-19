use super::*;
use bruhs_mock_http::matchers::{method, path};
use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};

#[test]
fn build_auth_url_includes_required_params() {
    let cfg = OAuthConfig::for_test("http://example");
    let url = build_auth_url(&cfg, "state-xyz", "verifier-abc", None);
    assert!(url.starts_with("http://example/auth?"));
    assert!(url.contains("client_id=test-client-id"));
    assert!(url.contains("redirect_uri="));
    assert!(url.contains("response_type=code"));
    assert!(url.contains("state=state-xyz"));
    assert!(url.contains("code_challenge="));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains("access_type=offline"));
    assert!(url.contains("scope=https"));
    assert!(url.contains("prompt=consent+select_account"));
    assert!(!url.contains("login_hint"));
    let hinted = build_auth_url(&cfg, "s", "v", Some("me+cal@example.com"));
    assert!(
        hinted.contains("login_hint=me%2Bcal%40example.com"),
        "{hinted}"
    );
    assert!(!build_auth_url(&cfg, "s", "v", Some("  ")).contains("login_hint"));
}

#[tokio::test]
async fn exchange_code_for_tokens_happy_path() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "at-1",
            "refresh_token": "rt-1",
            "expires_in": 3600
        })))
        .mount(&server)
        .await;

    let cfg = OAuthConfig::for_test(&server.uri());
    let got = exchange_code_for_tokens(&cfg, "the-code", "the-verifier")
        .await
        .unwrap();
    assert_eq!(got.access_token, "at-1");
    assert_eq!(got.refresh_token, "rt-1");
    assert_eq!(got.expires_in_secs, 3600);
}

#[tokio::test]
async fn exchange_returns_status_error_on_bad_code() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_string(r#"{"error":"invalid_grant"}"#))
        .mount(&server)
        .await;

    let cfg = OAuthConfig::for_test(&server.uri());
    let err = exchange_code_for_tokens(&cfg, "x", "y").await.unwrap_err();
    match err {
        OAuthError::Status { status, body } => {
            assert_eq!(status, 400);
            assert!(body.contains("invalid_grant"));
        }
        _ => panic!("expected Status error, got {err:?}"),
    }
}

#[tokio::test]
async fn exchange_rejects_response_missing_refresh_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "at-1",
            "expires_in": 3600
        })))
        .mount(&server)
        .await;
    let cfg = OAuthConfig::for_test(&server.uri());
    let err = exchange_code_for_tokens(&cfg, "x", "y").await.unwrap_err();
    assert!(matches!(err, OAuthError::MissingRefreshToken));
}

#[tokio::test]
async fn refresh_access_token_happy_path() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "at-refreshed",
            "expires_in": 3600
        })))
        .mount(&server)
        .await;
    let cfg = OAuthConfig::for_test(&server.uri());
    let got = refresh_access_token(&cfg, "rt-1").await.unwrap();
    assert_eq!(got.access_token, "at-refreshed");
    assert_eq!(got.expires_in_secs, 3600);
}

#[tokio::test]
async fn fetch_userinfo_returns_subject_and_email() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/userinfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "email": "you@example.com",
            "sub": "abc"
        })))
        .mount(&server)
        .await;
    let cfg = OAuthConfig::for_test(&server.uri());
    let info = fetch_userinfo(&cfg, "at").await.unwrap();
    assert_eq!(info.email.as_deref(), Some("you@example.com"));
    assert_eq!(info.sub.as_deref(), Some("abc"));
}
