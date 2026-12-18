use super::*;
use bruhs_mock_http::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

use read_profile as read;

fn personal(project: Option<&str>) -> Profile {
    Profile {
        business: false,
        credential: Credential {
            client_id: "app-client-4".into(),
            client_secret: "app-secret-4".into(),
            refresh_token: "refresh-4".into(),
            project_id: project.map(str::to_owned),
        },
    }
}

struct Google {
    server: MockServer,
    token: String,
    identity: String,
    daily: String,
    prod: String,
}
impl Google {
    async fn start() -> Self {
        let server = MockServer::start().await;
        let base = server.uri();
        Self {
            token: format!("{base}/oauth/token"),
            identity: format!("{base}/whoami"),
            daily: format!("{base}/daily-host"),
            prod: format!("{base}/prod-host"),
            server,
        }
    }
    fn endpoints(&self) -> Endpoints<'_> {
        Endpoints {
            token: &self.token,
            identity: &self.identity,
            daily: &self.daily,
            prod: &self.prod,
        }
    }
    async fn token(&self, lifetime: u64, exchanges: u64) {
        Mock::given(method("POST"))
            .and(path("/oauth/token"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"access_token":"access-4","expires_in":lifetime})),
            )
            .expect(exchanges)
            .mount(&self.server)
            .await;
    }
    async fn answer(&self, route: &str, code: u16, body: Value, calls: u64) {
        Mock::given(method("POST"))
            .and(path(route))
            .and(header("authorization", "Bearer access-4"))
            .respond_with(ResponseTemplate::new(code).set_body_json(body))
            .expect(calls)
            .mount(&self.server)
            .await;
    }
}

fn summary_body() -> Value {
    json!({"groups":[{"displayName":"Gemini Models","buckets":[
        {"bucketId":"flash-week","window":"weekly","displayName":"Weekly Limit Remaining","remainingFraction":0.25,"resetTime":"2031-04-05T06:00:00Z"}
    ]}]})
}

#[test]
fn summary_labels_come_from_groups_and_windows() {
    let at = 1_933_000_000_000;
    let data = json!({
        "groups":[
            {"displayName":"  Gemini Models ","buckets":[
                {"bucketId":"flash-week","window":"weekly","remainingFraction":0.64,"resetTime":"2031-04-05T06:00:00Z"},
                {"bucketId":"flash-5h","window":"5h","remainingFraction":1,"resetTime":"2031-04-01T05:00:00Z"},
                {"bucketId":"flash-week","window":"weekly","remainingFraction":0.01},
                {"bucketId":"flash-noread","window":"5h"}
            ]},
            {"displayName":"Claude and GPT models","buckets":[
                {"bucketId":"partner-week","window":"weekly","remainingFraction":-0.5}
            ]},
            {"buckets":[{"bucketId":"loose-day","window":"daily","displayName":"Daily Allowance","remainingFraction":0.5}]}
        ],
        "buckets":[{"bucketId":"top-level","remainingFraction":0.9}]
    });
    let rows = windows::summary(&data, "fixture", at);
    let shape = rows
        .iter()
        .map(|w| {
            (
                w.window_id.as_deref().unwrap(),
                w.name.as_str(),
                w.duration_minutes,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shape,
        [
            ("flash-week", "Weekly limit for Gemini Models", Some(10080)),
            ("flash-5h", "5-hour limit for Gemini Models", Some(300)),
            (
                "partner-week",
                "Weekly limit for Claude and GPT models",
                Some(10080)
            ),
            ("loose-day", "Daily Allowance", None),
            ("top-level", "Quota", None),
        ]
    );
    assert!((rows[0].used_percent - 36.).abs() < 1e-9);
    assert_eq!(rows[0].resets_at, Some(1_933_135_200));
    let full_bucket_not_counting_down = &rows[1];
    assert_eq!(
        (
            full_bucket_not_counting_down.used_percent,
            full_bucket_not_counting_down.resets_at
        ),
        (0., None)
    );
    assert_eq!(rows[2].used_percent, 100.);
    assert_eq!(rows[0].observed_at, at / 1000);
}

#[test]
fn model_limits_group_by_provider_and_keep_the_most_used_model() {
    let data = json!({"models":{
        "flash-lite":{"modelProvider":"MODEL_PROVIDER_GOOGLE","quotaInfo":{"remainingFraction":0.9}},
        "flash-pro":{"modelProvider":"MODEL_PROVIDER_GOOGLE","quotaInfo":{"remainingFraction":0.4},"weeklyQuotaInfo":{"remainingFraction":0.7,"resetTime":"2031-04-05T06:00:00Z"}},
        "opus-x":{"modelProvider":"MODEL_PROVIDER_ANTHROPIC","weeklyQuotaInfo":{"remainingFraction":0.8}},
        "o-series":{"modelProvider":"MODEL_PROVIDER_OPENAI","weeklyQuotaInfo":{"remainingFraction":0.3}},
        "gemini-unlabelled":{"quotaInfo":{"remainingFraction":0}}
    }});
    let mut rows = windows::models(&data, "fixture", 0);
    rows.sort_by(|a, b| a.window_id.cmp(&b.window_id));
    let shape = rows
        .iter()
        .map(|w| {
            (
                w.window_id.as_deref().unwrap(),
                w.name.as_str(),
                (w.used_percent * 10.).round() / 10.,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shape,
        [
            ("google-models-quota", "Model quota for Gemini Models", 60.),
            (
                "google-models-weekly",
                "Weekly limit for Gemini Models",
                30.
            ),
            (
                "partner-models-weekly",
                "Weekly limit for Claude and GPT models",
                70.
            ),
        ]
    );
    assert_eq!(rows[1].resets_at, Some(1_933_135_200));
}

#[test]
fn profiles_accept_only_google_sign_ins() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let dir = root.path().join("antigravity-acp");
    std::fs::create_dir(&dir).unwrap();
    assert!(open_profile(root.path()).unwrap().is_none());
    std::fs::write(dir.join("acp_token.json"), "{ not json").unwrap();
    for kind in ["gemini-api-key", "vertex-ai", "cloud-shell"] {
        std::fs::write(
            dir.join("settings.json"),
            json!({"auth":{"type":kind}}).to_string(),
        )
        .unwrap();
        assert!(open_profile(root.path()).unwrap().is_none(), "{kind}");
    }
    std::fs::write(
        dir.join("settings.json"),
        r#"{"auth":{"type":"oauth-personal"}}"#,
    )
    .unwrap();
    assert!(open_profile(root.path()).is_err());
    std::fs::write(
        dir.join("acp_token.json"),
        r#"{"clientId":"file-client","clientSecret":"file-secret","refreshToken":"file-refresh"}"#,
    )
    .unwrap();
    let profile = open_profile(root.path()).unwrap().unwrap();
    assert!(!profile.business);
    assert_eq!(profile.credential.client_id, "file-client");
    let keyring = open_profile_with_keyring(root.path(), false, |service, account| {
        Ok((service, account) == ("antigravity-acp", "acp_token")).map(|hit| {
            hit.then(|| {
                Zeroizing::new(
                    r#"{"client_id":"ring-client","client_secret":"ring-secret","refresh_token":"ring-refresh","project_id":"p-ring"}"#.into(),
                )
            })
        })
    })
    .unwrap()
    .unwrap();
    assert_eq!(keyring.credential.project_id.as_deref(), Some("p-ring"));
}

#[test]
fn user_agent_names_bruhs_and_this_platform() {
    let agent = user_agent();
    assert!(
        agent.starts_with(&format!("bruhs/{} ", env!("CARGO_PKG_VERSION"))),
        "{agent}"
    );
    assert!(agent.contains(std::env::consts::OS), "{agent}");
    assert!(agent.contains(std::env::consts::ARCH), "{agent}");
}

#[tokio::test]
async fn personal_accounts_use_the_daily_host_and_try_production_only_on_404() {
    let google = Google::start().await;
    google.token(3600, 1).await;
    Mock::given(method("GET"))
        .and(path("/whoami"))
        .and(header("authorization", "Bearer access-4"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id":"g-1077"})))
        .expect(1)
        .mount(&google.server)
        .await;
    google
        .answer(
            "/daily-host/v1internal:retrieveUserQuotaSummary",
            404,
            json!({}),
            1,
        )
        .await;
    google
        .answer(
            "/prod-host/v1internal:retrieveUserQuotaSummary",
            200,
            summary_body(),
            2,
        )
        .await;
    let cache = Cache::new(None);
    let profile = personal(Some("p-7"));
    let (account, rows) = read(&profile, &google.endpoints(), &cache).await.unwrap();
    assert_eq!(
        account.as_deref(),
        Some("238a4c2374e3a5fa5f73846d149363283c059ae7bc8f71d61790e5bc7946600d")
    );
    assert_eq!(rows[0].window_id.as_deref(), Some("flash-week"));
    let business_reusing_the_cached_session = Profile {
        business: true,
        ..personal(Some("p-7"))
    };
    read(
        &business_reusing_the_cached_session,
        &google.endpoints(),
        &cache,
    )
    .await
    .unwrap();
    let requests = google.server.received_requests().await.unwrap();
    let quota = requests
        .iter()
        .filter(|r| r.url.path().ends_with("retrieveUserQuotaSummary"))
        .collect::<Vec<_>>();
    assert!(quota.iter().all(|r| r.body == br#"{"project":"p-7"}"#));
    assert!(quota.iter().all(|r| r
        .headers
        .get("user-agent")
        .is_some_and(|v| v.to_str().unwrap().starts_with("bruhs/"))));
}

#[tokio::test]
async fn server_errors_do_not_switch_hosts_and_an_empty_summary_falls_back_to_models() {
    let google = Google::start().await;
    google.token(200, 2).await;
    Mock::given(method("GET"))
        .and(path("/whoami"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&google.server)
        .await;
    google
        .answer(
            "/daily-host/v1internal:retrieveUserQuotaSummary",
            500,
            json!({}),
            1,
        )
        .await;
    google
        .answer(
            "/prod-host/v1internal:retrieveUserQuotaSummary",
            200,
            json!({"groups":[]}),
            0,
        )
        .await;
    let cache = Cache::new(None);
    assert!(read(&personal(None), &google.endpoints(), &cache)
        .await
        .is_err());
    let requests_before_a_reset_drops_call_counts =
        google.server.received_requests().await.unwrap();
    assert!(!requests_before_a_reset_drops_call_counts
        .iter()
        .any(|r| r.url.path().starts_with("/prod-host")));
    google.server.reset().await;
    let lifetime_within_expiry_margin = 200;
    google.token(lifetime_within_expiry_margin, 1).await;
    google
        .answer(
            "/daily-host/v1internal:retrieveUserQuotaSummary",
            200,
            json!({"groups":[]}),
            1,
        )
        .await;
    Mock::given(method("POST"))
        .and(path("/daily-host/v1internal:fetchAvailableModels"))
        .and(body_json(json!({})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"models":{
            "opus-x":{"modelProvider":"MODEL_PROVIDER_ANTHROPIC","weeklyQuotaInfo":{"remainingFraction":0.5}}
        }})))
        .expect(1)
        .mount(&google.server)
        .await;
    let (account, rows) = read(&personal(None), &google.endpoints(), &cache)
        .await
        .unwrap();
    assert_eq!(account, None);
    assert_eq!(rows[0].window_id.as_deref(), Some("partner-models-weekly"));
}

#[tokio::test]
async fn a_redirect_never_carries_the_refresh_exchange_elsewhere() {
    let google = Google::start().await;
    let sink = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", sink.uri()))
        .expect(1)
        .mount(&google.server)
        .await;
    let error = read(&personal(None), &google.endpoints(), &Cache::new(None))
        .await
        .unwrap_err()
        .to_string();
    assert!(sink.received_requests().await.unwrap().is_empty());
    assert!(!error.contains("app-secret-4"));
}
