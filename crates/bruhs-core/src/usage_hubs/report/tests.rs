use super::*;
use bruhs_mock_http::{
    matchers::{body_partial_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

#[test]
fn hub_urls_preserve_prefixes_and_normalize_the_management_page() {
    for value in [
        "https://example.test/team",
        "https://example.test/team/management.html/",
    ] {
        assert_eq!(
            normalize_url(value).unwrap().as_str(),
            "https://example.test/team/"
        );
    }
    for value in [
        "file:///tmp/report",
        "https://key@example.test",
        "https://example.test/?key=secret",
    ] {
        assert!(normalize_url(value).is_err());
    }
}

#[tokio::test]
async fn hub_calls_carry_only_the_headers_each_vendor_cli_sends() {
    let server = MockServer::start().await;
    let files = json!({"files":[
        {"provider":"codex","auth_index":"k1","id":"slot-a","email":"ops@example.test","id_token":{"chatgpt_account_id":"acct-31"}},
        {"provider":"claude","auth_index":"k2","id":"slot-b"},
        {"provider":"xai","auth_index":"k3","id":"slot-c","email":"grok@example.test"},
        {"provider":"antigravity","auth_index":"k4","id":"slot-d","project_id":"p-hub"},
        {"provider":"gemini","auth_index":"k5","id":"slot-e"},
        {"provider":"codex","auth_index":"k6","id":"slot-f","disabled":true},
        {"provider":"codex","auth_index":"k7","id":"slot-g"}
    ]});
    Mock::given(method("GET"))
        .and(path("/edge/v8/management/credentials"))
        .and(header("authorization", "Bearer mgmt-fixture"))
        .respond_with(ResponseTemplate::new(200).set_body_json(files))
        .expect(1)
        .mount(&server)
        .await;
    let answer = |index: &str, url: &str, status: u16, body: Value| {
        Mock::given(method("POST"))
            .and(path("/edge/v8/management/requests/api-call"))
            .and(body_partial_json(json!({"auth_index":index,"url":url})))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"status_code":status,"body":body.to_string()})),
            )
            .expect(1)
    };
    for mock in [
        answer(
            "k1",
            "https://chatgpt.com/backend-api/wham/usage",
            200,
            json!({"rate_limit":{"primary_window":{"used_percent":15,"limit_window_seconds":18000}}}),
        ),
        answer(
            "k1",
            "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits",
            200,
            json!({"available_count":0,"credits":[]}),
        ),
        answer(
            "k2",
            "https://api.anthropic.com/api/oauth/usage",
            200,
            json!({"five_hour":{"utilization":22}}),
        ),
        answer(
            "k3",
            "https://cli-chat-proxy.grok.com/v1/billing?format=credits",
            200,
            json!({"config":{"creditUsagePercent":45,"currentPeriod":{"type":"USAGE_PERIOD_TYPE_MONTHLY","end":"2031-02-01T00:00:00Z"}}}),
        ),
        answer(
            "k4",
            "https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
            200,
            json!({"groups":[{"displayName":"Gemini Models","buckets":[{"bucketId":"flash-week","window":"weekly","remainingFraction":0.3}]}]}),
        ),
        answer(
            "k4",
            "https://www.googleapis.com/oauth2/v2/userinfo",
            200,
            json!({"id":"g-hub-3","email":"hidden@example.test"}),
        ),
        answer(
            "k7",
            "https://chatgpt.com/backend-api/wham/usage",
            401,
            json!({"detail":"must stay private"}),
        ),
    ] {
        mock.mount(&server).await;
    }
    let accounts = fetch(
        normalize_url(&format!("{}/edge", server.uri())).unwrap(),
        "mgmt-fixture",
    )
    .await
    .unwrap();
    assert_eq!(
        accounts.iter().map(|a| a.provider).collect::<Vec<_>>(),
        ["Codex", "Claude", "Grok", "Antigravity", "Codex"]
    );
    for (account, used) in accounts.iter().zip([15., 22., 45., 70.]) {
        assert_eq!(
            account.windows.as_ref().unwrap()[0].used_percent,
            used,
            "{}",
            account.provider
        );
    }
    assert_eq!(accounts[0].identity.workspace.as_deref(), Some("acct-31"));
    assert_eq!(accounts[0].credits.as_ref().map(|c| c.count), Some(0));
    assert_eq!(
        accounts[2].identity.email.as_deref(),
        Some("grok@example.test")
    );
    assert_eq!(
        accounts[3].identity.fingerprint.as_deref(),
        Some("7dce5c5a4b3ca231a053ff7cc550e209d2fa2790463439fb89347489168f24f7")
    );
    assert!(accounts[3].identity.email.is_none());
    assert_eq!(
        accounts[4].windows.as_ref().unwrap_err().to_string(),
        ACCOUNT_UNREADABLE
    );
    let sent = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path().ends_with("api-call"))
        .map(|r| {
            let body: Value = serde_json::from_slice(&r.body).unwrap();
            (
                format!(
                    "{} {}",
                    body["auth_index"].as_str().unwrap(),
                    body["url"].as_str().unwrap()
                ),
                body["header"].clone(),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let bearer = "Bearer $TOKEN$";
    assert_eq!(
        sent["k1 https://chatgpt.com/backend-api/wham/usage"],
        json!({"Authorization":bearer,"ChatGPT-Account-Id":"acct-31"})
    );
    assert_eq!(
        sent["k7 https://chatgpt.com/backend-api/wham/usage"],
        json!({"Authorization":bearer})
    );
    assert_eq!(
        sent["k2 https://api.anthropic.com/api/oauth/usage"],
        json!({"Authorization":bearer,"anthropic-beta":"oauth-2025-04-20"})
    );
    assert_eq!(
        sent["k3 https://cli-chat-proxy.grok.com/v1/billing?format=credits"],
        json!({"Authorization":bearer,"X-XAI-Token-Auth":"xai-grok-cli"})
    );
    assert_eq!(
        sent["k4 https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary"],
        json!({"Authorization":bearer,"Content-Type":"application/json","User-Agent":super::super::antigravity::user_agent()})
    );
    assert_eq!(sent.len(), 7);
}

#[test]
fn codex_plan_fills_only_missing_window_durations() {
    let payload = json!({"rate_limit":{
        "primary_window":{"used_percent":42},
        "secondary_window":{"limit_window_seconds":18000,"used_percent":17}
    }});
    for (plan, expected) in [(Some("free"), 43200), (Some("plus"), 300), (None, 300)] {
        let windows = windows(&payload, "Codex", "fixture", plan);
        assert_eq!(windows[0].duration_minutes, Some(expected));
        assert_eq!(windows[1].duration_minutes, Some(300));
    }
}

#[tokio::test]
async fn hub_never_follows_a_management_redirect() {
    let server = MockServer::start().await;
    let other = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(307).insert_header("location", other.uri()))
        .mount(&server)
        .await;
    assert!(fetch(normalize_url(&server.uri()).unwrap(), "fixture")
        .await
        .is_err());
    assert!(other.received_requests().await.unwrap().is_empty());
}
