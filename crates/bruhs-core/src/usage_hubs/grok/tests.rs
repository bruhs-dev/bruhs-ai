use super::*;
use serde_json::json;

fn entry(issuer: &str, mode: &str, key: &str, created: &str) -> Value {
    json!({"key":key,"auth_mode":mode,"oidc_issuer":issuer,"create_time":created,"email":format!("{key}@example.test")})
}

#[test]
fn sign_in_choice_keeps_only_the_newest_xai_login() {
    let file = json!({
        "https://accounts.x.ai/sign-in": {"key":"web-login"},
        "xai::api_key": {"key":"console-key","auth_mode":"api_key"},
        "https://sso.corp.test::client-7": entry("https://sso.corp.test", "oidc", "corp", "2031-05-01T00:00:00Z"),
        "https://auth.x.ai::older-client": entry("https://auth.x.ai", "oidc", "earlier", "2031-01-01T08:00:00+08:00"),
        "https://auth.x.ai::cli-client": entry("https://auth.x.ai", "oidc", "latest", "2031-01-01T01:00:00Z"),
        "https://auth.x.ai::pasted": entry("https://auth.x.ai", "api_key", "pasted-key", "2032-01-01T00:00:00Z"),
    });
    let login = newest_xai_sign_in(&file.to_string()).unwrap().unwrap();
    assert_eq!(login.key.as_deref(), Some("latest"));
    for rejected in [
        json!({"https://accounts.x.ai/sign-in": {"key":"web-login"}}),
        json!({"xai::api_key": {"key":"console-key"}}),
        json!({"https://sso.corp.test::client-7": entry("https://sso.corp.test", "oidc", "corp", "2031-05-01T00:00:00Z")}),
        json!({"https://auth.x.ai::blank": entry("https://auth.x.ai", "oidc", "  ", "2031-05-01T00:00:00Z")}),
    ] {
        assert!(
            newest_xai_sign_in(&rejected.to_string()).unwrap().is_none(),
            "{rejected}"
        );
    }
    assert!(newest_xai_sign_in("[]").is_err());
}

#[test]
fn only_layers_that_move_the_sign_in_or_session_service_disqualify() {
    let base = bruhs_os::temp::tempdir().unwrap();
    let home = base.path().join("grok-home");
    let system = base.path().join("etc-grok");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&system).unwrap();
    let check = |file: &Path, text: &str| {
        std::fs::write(file, text).unwrap();
        let result = config_layers_keep_xai_sign_in(&home, &system);
        std::fs::remove_file(file).unwrap();
        result
    };
    let user = home.join("config.toml");
    for kept in [
        "[models]\ndefault = \"grok-build\"\n",
        "[endpoints]\nmodels_base_url = \"https://models.example.test/v1\"\n",
        "[auth]\npreferred_method = \"oidc\"\nforce_login_team_uuid = \"team-42\"\n",
        "[grok_com_config.oidc]\nscopes = [\"openid\"]\n",
    ] {
        assert!(check(&user, kept).unwrap(), "{kept}");
    }
    for moved in [
        "[auth.oidc]\nissuer = \"https://idp.example.test\"\n",
        "[grok_com_config]\npreferred_method = \"api_key\"\n",
        "[grok_com_config.oauth2]\nprincipal_type = \"Team\"\n",
        "[endpoints]\ncli_chat_proxy_base_url = \"https://relay.example.test/v1\"\n",
    ] {
        assert!(!check(&user, moved).unwrap(), "{moved}");
    }
    let managed = system.join("requirements.toml");
    assert!(!check(
        &managed,
        "[auth]\nauth_provider_command = \"/opt/mint-token\"\n"
    )
    .unwrap());
    assert!(check(&home.join("managed_config.toml"), "not = [valid").is_err());
    assert!(config_layers_keep_xai_sign_in(&home, &system).unwrap());
}

#[test]
fn windows_report_only_the_percentage_xai_sends() {
    let read = |config: Value| windows(&json!({ "config": config }), "fixture", 7);
    assert!(read(json!({"currentPeriod":{"type":"USAGE_PERIOD_TYPE_WEEKLY","start":"2031-03-03T00:00:00Z","end":"2031-03-10T00:00:00Z"}})).unwrap().is_empty());
    assert!(windows(&json!({}), "fixture", 7).unwrap().is_empty());
    let rows = read(json!({"creditUsagePercent":12.5,"currentPeriod":{"type":"USAGE_PERIOD_TYPE_WEEKLY","start":"2031-03-03T09:00:00+09:00","end":"2031-03-10T00:00:00Z"}})).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].used_percent, 12.5);
    assert_eq!(rows[0].window_id.as_deref(), Some("weekly"));
    assert_eq!(rows[0].name, "Weekly limit");
    assert_eq!(rows[0].duration_minutes, Some(7 * 1440));
    assert_eq!(rows[0].resets_at, Some(1_930_867_200));
    assert_eq!(rows[0].observed_at, 7);
    let rows = read(json!({"creditUsagePercent":140,"currentPeriod":{"type":"USAGE_PERIOD_TYPE_MONTHLY","end":"not a date"}})).unwrap();
    assert_eq!(
        (rows[0].name.as_str(), rows[0].used_percent),
        ("Monthly limit", 100.)
    );
    assert_eq!((rows[0].duration_minutes, rows[0].resets_at), (None, None));
    let rows = read(json!({"creditUsagePercent":3,"currentPeriod":{"type":"USAGE_PERIOD_TYPE_SEASONAL","start":"2031-03-10T00:00:00Z","end":"2031-03-03T00:00:00Z"}})).unwrap();
    assert_eq!(
        (rows[0].window_id.as_deref(), rows[0].name.as_str()),
        (Some("period"), "Usage limit")
    );
    assert_eq!(rows[0].duration_minutes, None);
    assert!(read(json!({"creditUsagePercent":"9"})).is_err());
    assert!(read(json!({"creditUsagePercent":1,"currentPeriod":"weekly"})).is_err());
}

#[tokio::test]
async fn billing_errors_name_privacy_mode_and_hide_other_details() {
    use bruhs_mock_http::{
        matchers::{header, method, path},
        Mock, MockServer, ResponseTemplate,
    };
    let server = MockServer::start().await;
    for (route, code, body, expected) in [
        (
            "needs-privacy",
            403,
            json!({"error":"denied: WKE=privacy-mode: account 99"}),
            PRIVACY_MODE,
        ),
        (
            "denied",
            403,
            json!({"error":"account 99 is not allowed"}),
            UNAVAILABLE,
        ),
        (
            "garbled",
            200,
            json!({"config":{"creditUsagePercent":[1]}}),
            UNAVAILABLE,
        ),
        (
            "down",
            503,
            json!({"error":"WKE=privacy-mode: but a server error"}),
            UNAVAILABLE,
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/{route}")))
            .and(header("authorization", "Bearer session-fixture"))
            .and(header("x-xai-token-auth", "xai-grok-cli"))
            .respond_with(ResponseTemplate::new(code).set_body_json(body))
            .expect(1)
            .mount(&server)
            .await;
        let error = fetch(
            &format!("{}/{route}", server.uri()),
            "session-fixture",
            "account",
            0,
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), expected, "{route}");
    }
}
