use super::*;
use bruhs_mock_http::{
    matchers::{header, method, path, query_param},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::logic::usage_pools::{label as card_title, period, Period};
use serde_json::{json, Value};

const NEW_YEAR_2027_MS: i64 = 1_798_761_600_000;
const NEW_YEAR_2027: i64 = 1_798_761_600;
const USAGE_PAGE: &str = "https://opencode.ai/console/wrk_acme/activity/overview";

fn budget(id: &str, overrides: Value) -> Value {
    let mut budget = json!({
        "id": id, "limit": 50, "spent": 12.5, "scope": "each", "per": "set",
        "coverage": "all", "models": [], "vendors": [], "picked": false, "shared": false,
        "resetsAt": NEW_YEAR_2027_MS
    });
    let fields = budget.as_object_mut().unwrap();
    for (key, value) in overrides.as_object().unwrap() {
        if value.is_null() {
            fields.remove(key);
        } else {
            fields.insert(key.clone(), value.clone());
        }
    }
    budget
}

fn model(provider: &str, id: &str, name: &str, spent: Option<f64>) -> Value {
    let mut model = json!({"providerID": provider, "modelID": id, "name": name});
    if let Some(spent) = spent {
        model["spent"] = json!(spent);
    }
    model
}

fn workspace(budgets: Vec<Value>) -> Value {
    json!({
        "workspace": {"id": "wrk_acme", "name": "Acme", "usageURL": USAGE_PAGE},
        "budgets": budgets
    })
}

fn usage(info: Value) -> AccountUsage {
    serde_json::from_value::<Console>(info).unwrap().usage()
}

fn rows(usage: &AccountUsage) -> Vec<(String, String, f64)> {
    usage
        .windows
        .as_ref()
        .unwrap()
        .iter()
        .map(|w| (w.window_id.clone().unwrap(), w.name.clone(), w.used_percent))
        .collect()
}

fn row(id: &str, name: &str, used: f64) -> (String, String, f64) {
    (id.to_owned(), name.to_owned(), used)
}

#[test]
fn an_individual_budget_is_one_monthly_window_of_the_members_spend() {
    let report = usage(workspace(vec![budget("rule_mine", json!({}))]));
    assert_eq!(
        rows(&report),
        [row("budget:rule_mine", "Monthly $50 budget", 25.)]
    );
    let window = &report.windows.as_ref().unwrap()[0];
    assert_eq!(window.resets_at, Some(NEW_YEAR_2027));
    assert_eq!(window.duration_minutes, None);
    assert_eq!(window.provider, "OpenCode");
    assert_eq!(window.account, "Acme");
    assert_eq!(period(window), Period::Monthly);
    assert_eq!(card_title(window, Period::Monthly), "Monthly $50 budget");
    assert_eq!(report.provider, "OpenCode");
    assert_eq!(report.id, "opencode");
    assert_eq!(report.label, "Acme");
    assert_eq!(
        report.identity.fingerprint.as_deref(),
        Some("workspace:wrk_acme")
    );
    let page = report.external.unwrap();
    assert_eq!(
        (page.label.as_str(), page.url.as_str()),
        ("OpenCode Console for Acme", USAGE_PAGE)
    );
}

#[test]
fn pooled_budgets_say_whether_the_whole_workspace_or_a_group_shares_them() {
    let report = usage(workspace(vec![
        budget(
            "rule_everyone",
            json!({"scope": "combined", "shared": true, "limit": 400, "spent": 100}),
        ),
        budget(
            "rule_some",
            json!({"scope": "combined", "shared": false, "limit": 120.5, "spent": 30.125,
                   "coverage": "models", "vendors": ["Anthropic", "OpenAI"],
                   "models": [model("anthropic", "claude-sonnet-4", "Claude Sonnet 4", None)]}),
        ),
    ]));
    assert_eq!(
        rows(&report),
        [
            row("budget:rule_everyone", "Monthly $400 workspace budget", 25.),
            row(
                "budget:rule_some",
                "Monthly $120.50 group budget for Anthropic and OpenAI models",
                25.
            ),
        ]
    );
}

#[test]
fn a_per_model_budget_gives_each_listed_model_its_own_window() {
    let report = usage(workspace(vec![
        budget(
            "rule_each",
            json!({"per": "model", "coverage": "models", "limit": 20, "spent": 15, "models": [
                model("anthropic", "claude-sonnet-4", "Claude Sonnet 4", Some(15.)),
                model("openai", "gpt-5", "GPT-5", None),
                model("google", "gemini-3-pro", "  ", Some(2.5)),
            ]}),
        ),
        budget("rule_any", json!({"per": "model", "limit": 10, "spent": 4})),
    ]));
    assert_eq!(
        rows(&report),
        [
            row(
                "budget:rule_each:anthropic/claude-sonnet-4",
                "Monthly $20 budget for Claude Sonnet 4",
                75.
            ),
            row(
                "budget:rule_each:openai/gpt-5",
                "Monthly $20 budget for GPT-5",
                0.
            ),
            row(
                "budget:rule_each:google/gemini-3-pro",
                "Monthly $20 budget for google/gemini-3-pro",
                12.5
            ),
            row("budget:rule_any", "Monthly $10 budget for each model", 40.),
        ]
    );
    assert!(report
        .windows
        .unwrap()
        .iter()
        .all(|w| period(w) == Period::Monthly && w.resets_at == Some(NEW_YEAR_2027)));
}

#[test]
fn budget_names_say_which_models_count() {
    let names = |overrides: Value| {
        rows(&usage(workspace(vec![budget("rule", overrides)])))
            .into_iter()
            .map(|(_, name, _)| name)
            .collect::<Vec<_>>()
    };
    let picked = |count: usize| {
        (1..=count)
            .map(|n| model("p", &format!("m{n}"), &format!("Model {n}"), None))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(json!({"coverage": "models", "vendors": ["Anthropic"], "inputPriceAtLeast": 3})),
        ["Monthly $50 budget for Anthropic models from $3 per 1M input tokens"]
    );
    assert_eq!(
        names(json!({"coverage": "models", "inputPriceAtLeast": 2.5})),
        ["Monthly $50 budget for models from $2.50 per 1M input tokens"]
    );
    assert_eq!(
        names(json!({"coverage": "models", "vendors": ["Anthropic", "Google", "OpenAI"]})),
        ["Monthly $50 budget for Anthropic, Google and OpenAI models"]
    );
    assert_eq!(
        names(json!({"coverage": "models", "picked": true, "models": picked(2)})),
        ["Monthly $50 budget for Model 1 and Model 2"]
    );
    assert_eq!(
        names(json!({"coverage": "models", "picked": true, "models": picked(5)})),
        ["Monthly $50 budget for Model 1, Model 2, Model 3 and 2 more"]
    );
    assert_eq!(
        names(json!({"coverage": "models"})),
        ["Monthly $50 budget for selected models"]
    );
    assert_eq!(
        names(json!({"coverage": "all", "vendors": ["Anthropic"]})),
        ["Monthly $50 budget"]
    );
    for name in names(json!({"coverage": "models", "models": picked(5)})) {
        assert!(!name.contains(" · ") && !name.contains('•'), "{name}");
    }
}

#[test]
fn zero_and_missing_limits_and_spend() {
    let report = usage(workspace(vec![
        budget("zero_limit", json!({"limit": 0, "spent": 0})),
        budget("negative_limit", json!({"limit": -5, "spent": 0})),
        budget("no_limit", json!({"limit": null})),
        budget("no_spend", json!({"spent": null})),
        budget("overspent", json!({"limit": 50, "spent": 80})),
        budget("refund", json!({"spent": -3})),
        budget("no_reset", json!({"resetsAt": null})),
    ]));
    assert_eq!(
        rows(&report),
        [
            row("budget:zero_limit", "Monthly $0 budget", 100.),
            row("budget:negative_limit", "Monthly $0 budget", 100.),
            row("budget:no_spend", "Monthly $50 budget", 0.),
            row("budget:overspent", "Monthly $50 budget", 100.),
            row("budget:refund", "Monthly $50 budget", 0.),
            row("budget:no_reset", "Monthly $50 budget", 25.),
        ]
    );
    assert_eq!(report.windows.unwrap()[5].resets_at, None);
}

#[test]
fn go_meters_come_first_with_the_ids_older_opencode_releases_use() {
    let meter = |percent: f64, limited: bool| json!({"percent": percent, "limited": limited, "resetsAt": NEW_YEAR_2027_MS});
    let mut info = workspace(vec![budget("rule_mine", json!({}))]);
    info["go"] = json!({
        "rolling": meter(31., false), "weekly": meter(64., true), "monthly": meter(8., false)
    });
    let report = usage(info);
    assert_eq!(
        rows(&report),
        [
            row("go-5h", "5-hour limit", 31.),
            row("go-weekly", "Weekly limit", 100.),
            row("go-monthly", "Monthly limit", 8.),
            row("budget:rule_mine", "Monthly $50 budget", 25.),
        ]
    );
    let windows = report.windows.unwrap();
    assert_eq!(
        windows.iter().map(period).collect::<Vec<_>>(),
        [
            Period::Session,
            Period::Weekly,
            Period::Monthly,
            Period::Monthly
        ]
    );
    assert_eq!(
        windows
            .iter()
            .map(|w| w.duration_minutes)
            .collect::<Vec<_>>(),
        [Some(300), Some(10080), None, None]
    );
}

#[test]
fn window_ids_stay_unique_and_survive_a_refresh() {
    let first = usage(workspace(vec![
        budget("rule_a", json!({})),
        budget(
            "rule_b",
            json!({"per": "model", "models": [model("x", "one", "One", Some(1.)), model("x", "two", "Two", None)]}),
        ),
        budget("rule_a", json!({"limit": 999})),
        budget(" ", json!({})),
    ]));
    let later = usage(workspace(vec![
        budget(
            "rule_b",
            json!({"per": "model", "limit": 80, "models": [model("x", "two", "Two", Some(9.)), model("x", "one", "One", Some(30.))]}),
        ),
        budget("rule_a", json!({"limit": 75, "spent": 70})),
    ]));
    let ids = |report: &AccountUsage| {
        let mut ids: Vec<String> = rows(report).into_iter().map(|(id, ..)| id).collect();
        ids.sort();
        ids
    };
    assert_eq!(
        ids(&first),
        [
            "budget:rule_a",
            "budget:rule_b:x/one",
            "budget:rule_b:x/two"
        ]
    );
    assert_eq!(ids(&first), ids(&later));
    assert_eq!(
        rows(&first)[0],
        row("budget:rule_a", "Monthly $50 budget", 25.)
    );
}

#[test]
fn an_empty_workspace_still_links_its_usage_page() {
    let report = usage(json!({
        "workspace": {"id": "wrk_empty", "usageURL": "https://opencode.ai/console/wrk_empty/activity/overview"},
        "budgets": []
    }));
    assert!(report.windows.as_ref().unwrap().is_empty());
    assert_eq!(report.label, "OpenCode Console");
    assert_eq!(
        report.identity.fingerprint.as_deref(),
        Some("workspace:wrk_empty")
    );
    assert_eq!(report.external.unwrap().label, "OpenCode Console");
}

#[test]
fn only_a_plain_https_usage_page_is_linked() {
    let page = |url: &str| {
        usage(json!({"workspace": {"id": "wrk", "name": "Acme", "usageURL": url}, "budgets": []}))
            .external
            .map(|page| page.url)
    };
    assert_eq!(
        page("https://console.example.test/wrk/activity/overview").as_deref(),
        Some("https://console.example.test/wrk/activity/overview")
    );
    assert!(page("http://opencode.ai/console/wrk").is_none());
    assert!(page("https://user:secret@opencode.ai/console/wrk").is_none());
    assert!(page("javascript:alert(1)").is_none());
    assert!(page("not a url").is_none());
}

#[tokio::test]
async fn only_a_signed_in_answer_is_shown_and_the_rest_fall_back() {
    let older = || account("OpenCode Go".into(), None, None, Ok(Vec::new()));
    let label = |reading: io::Result<Option<AccountUsage>>| reading.unwrap().map(|u| u.label);
    let signed_in = serde_json::from_value::<Console>(workspace(vec![])).unwrap();
    let never_asked = async { panic!("a signed-in answer needs no older reading") };
    assert_eq!(
        label(settle(Answer::Limits(Box::new(signed_in)), never_asked).await).as_deref(),
        Some("Acme")
    );
    for answer in [Answer::SignedOut, Answer::NoRoute, Answer::NotInstalled] {
        assert_eq!(
            label(settle(answer, async { Ok(Some(older())) }).await).as_deref(),
            Some("OpenCode Go")
        );
    }
    assert!(label(settle(Answer::NoRoute, async { Ok(None) }).await).is_none());
}

#[tokio::test]
async fn an_opencode_that_cannot_serve_shows_the_older_reading_or_why_it_failed() {
    let older = || account("OpenCode Go".into(), None, None, Ok(Vec::new()));
    let not_served = || Answer::NotServed(not_started());
    let shown = settle(not_served(), async { Ok(Some(older())) }).await;
    assert_eq!(shown.unwrap().unwrap().label, "OpenCode Go");
    let Err(failure) = settle(not_served(), async { Ok(None) }).await else {
        panic!("without an older reading the start-up failure shows");
    };
    assert_eq!(failure.to_string(), NOT_STARTED);
    let Err(failure) = settle(not_served(), async { Err(error()) }).await else {
        panic!("a failed older reading keeps the start-up failure");
    };
    assert_eq!(failure.to_string(), NOT_STARTED);
}

async fn answer(server: &MockServer, password: &str, location: &str) -> io::Result<Answer> {
    let base = Url::parse(&server.uri()).unwrap();
    ask(
        &crate::http_client::client(),
        &base,
        password,
        Path::new(location),
    )
    .await
}

fn limits_request() -> bruhs_mock_http::MockBuilder {
    Mock::given(method("GET")).and(path(LIMITS_ROUTE))
}

#[tokio::test]
async fn the_server_is_asked_for_the_locations_limits_with_its_launch_password() {
    let server = MockServer::start().await;
    limits_request()
        .and(header(
            "authorization",
            "Basic b3BlbmNvZGU6bGF1bmNoLXNlY3JldA==",
        ))
        .and(query_param(LOCATION_QUERY, "/tmp/neutral-location"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "location": {"directory": "/tmp/neutral-location"},
            "data": workspace(vec![budget("rule_mine", json!({}))])
        })))
        .expect(1)
        .mount(&server)
        .await;
    let Answer::Limits(console) = answer(&server, "launch-secret", "/tmp/neutral-location")
        .await
        .unwrap()
    else {
        panic!("expected the workspace limits");
    };
    assert_eq!(
        rows(&console.usage()),
        [row("budget:rule_mine", "Monthly $50 budget", 25.)]
    );
}

#[tokio::test]
async fn a_signed_out_location_or_a_server_without_the_route_falls_back() {
    let server = MockServer::start().await;
    limits_request()
        .and(query_param(LOCATION_QUERY, "/signed-out"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"location": {}, "data": null})),
        )
        .mount(&server)
        .await;
    limits_request()
        .and(query_param(LOCATION_QUERY, "/web-app"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            "<!doctype html><html><body>OpenCode</body></html>",
            "text/html; charset=utf-8",
        ))
        .mount(&server)
        .await;
    assert!(matches!(
        answer(&server, "pw", "/signed-out").await.unwrap(),
        Answer::SignedOut
    ));
    assert!(matches!(
        answer(&server, "pw", "/web-app").await.unwrap(),
        Answer::NoRoute
    ));
    assert!(matches!(
        answer(&server, "pw", "/no-mock-answers-404").await.unwrap(),
        Answer::NoRoute
    ));
}

#[tokio::test]
async fn unreadable_or_refused_replies_show_one_message_without_server_details() {
    let server = MockServer::start().await;
    let reply = |location: &str, response: ResponseTemplate| {
        limits_request()
            .and(query_param(LOCATION_QUERY, location))
            .respond_with(response)
    };
    reply(
        "/unavailable",
        ResponseTemplate::new(503).set_body_json(
            json!({"message": "OpenCode Console budgets are unavailable: wrk_acme", "service": "opencode"}),
        ),
    )
    .mount(&server)
    .await;
    reply(
        "/not-json",
        ResponseTemplate::new(200).set_body_string("wrk_acme budgets"),
    )
    .mount(&server)
    .await;
    reply(
        "/no-data",
        ResponseTemplate::new(200).set_body_json(json!({"location": {}})),
    )
    .mount(&server)
    .await;
    reply(
        "/wrong-shape",
        ResponseTemplate::new(200).set_body_json(json!({"data": {"budgets": "wrk_acme"}})),
    )
    .mount(&server)
    .await;
    reply(
        "/oversized",
        ResponseTemplate::new(200)
            .set_body_string(format!("{{\"data\":\"{}\"}}", "x".repeat(MAX_REPLY_BYTES))),
    )
    .mount(&server)
    .await;
    for location in [
        "/unavailable",
        "/not-json",
        "/no-data",
        "/wrong-shape",
        "/oversized",
    ] {
        let Err(failure) = answer(&server, "pw", location).await else {
            panic!("{location} should fail");
        };
        assert_eq!(failure.to_string(), UNAVAILABLE, "{location}");
    }
}

#[tokio::test]
async fn an_expired_console_sign_in_says_how_to_sign_in_again() {
    let server = MockServer::start().await;
    let reply = |location: &str, body: Value| {
        limits_request()
            .and(query_param(LOCATION_QUERY, location))
            .respond_with(ResponseTemplate::new(503).set_body_json(body))
    };
    reply(
        "/signed-out",
        json!({"message": "Reconnect OpenCode Console to continue.", "service": "opencode"}),
    )
    .mount(&server)
    .await;
    reply(
        "/other-service",
        json!({"message": "Reconnect OpenCode Console to continue.", "service": "wrk_acme"}),
    )
    .mount(&server)
    .await;
    let Err(failure) = answer(&server, "pw", "/signed-out").await else {
        panic!("an expired sign-in should fail");
    };
    assert_eq!(failure.to_string(), SIGNED_OUT);
    assert!(SIGNED_OUT.contains("opencode console login"));
    let Err(failure) = answer(&server, "pw", "/other-service").await else {
        panic!("another service's refusal should fail");
    };
    assert_eq!(failure.to_string(), UNAVAILABLE);
}

#[test]
fn only_a_loopback_http_address_is_trusted_with_the_password() {
    assert!(loopback("http://127.0.0.1:4096").is_some());
    assert!(loopback("http://127.0.0.1").is_none());
    assert!(loopback("https://127.0.0.1:4096").is_none());
    assert!(loopback("http://example.test:4096").is_none());
    assert!(loopback("http://user:pw@127.0.0.1:4096").is_none());
}

#[cfg(unix)]
fn fake_cli(dir: &Path, script: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let program = dir.join("opencode");
    std::fs::write(&program, format!("#!/bin/sh\n{script}")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    program
}

#[cfg(unix)]
#[tokio::test]
async fn the_cli_serves_on_loopback_and_the_reader_asks_where_it_listens() {
    let server = MockServer::start().await;
    let home = bruhs_os::temp::tempdir().unwrap();
    let location = bruhs_os::temp::tempdir().unwrap();
    let location_path = location.path().to_str().unwrap().to_owned();
    limits_request()
        .and(query_param(LOCATION_QUERY, location_path.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "location": {}, "data": workspace(vec![budget("rule_mine", json!({}))])
        })))
        .expect(1)
        .mount(&server)
        .await;
    let program = fake_cli(
        home.path(),
        &format!(
            "[ \"$1\" = serve ] && [ \"$2\" = --hostname=127.0.0.1 ] && [ -n \"$OPENCODE_PASSWORD\" ] || exit 3\n\
             [ \"$(pwd -P)\" = \"$(cd '{location_path}' && pwd -P)\" ] || exit 4\n\
             echo 'opencode starting'\necho 'server listening on {}'\nexec sleep 30\n",
            server.uri()
        ),
    );
    let Answer::Limits(console) = served_limits(&program, location.path()).await.unwrap() else {
        panic!("expected the workspace limits");
    };
    assert_eq!(console.usage().label, "Acme");
}

#[cfg(unix)]
#[tokio::test]
async fn an_older_cli_that_reads_only_the_server_password_still_gets_it() {
    let server = MockServer::start().await;
    let home = bruhs_os::temp::tempdir().unwrap();
    let location = bruhs_os::temp::tempdir().unwrap();
    limits_request()
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "location": {}, "data": workspace(vec![budget("rule_mine", json!({}))])
        })))
        .expect(1)
        .mount(&server)
        .await;
    let program = fake_cli(
        home.path(),
        &format!(
            "[ -n \"$OPENCODE_SERVER_PASSWORD\" ] || exit 3\n\
             [ \"$OPENCODE_SERVER_PASSWORD\" = \"$OPENCODE_PASSWORD\" ] || exit 4\n\
             [ \"$OPENCODE_SERVER_USERNAME\" = opencode ] || exit 5\n\
             echo 'server listening on {}'\nexec sleep 30\n",
            server.uri()
        ),
    );
    let Answer::Limits(console) = served_limits(&program, location.path()).await.unwrap() else {
        panic!("an older OpenCode should be served with the launch password");
    };
    assert_eq!(console.usage().label, "Acme");
}

#[cfg(unix)]
#[tokio::test]
async fn a_cli_that_never_listens_is_not_served_and_a_missing_cli_falls_back() {
    let home = bruhs_os::temp::tempdir().unwrap();
    let location = bruhs_os::temp::tempdir().unwrap();
    let quits = fake_cli(home.path(), "echo 'Error: unknown command serve'\nexit 1\n");
    let Ok(Answer::NotServed(failure)) = served_limits(&quits, location.path()).await else {
        panic!("a CLI that exits should not be served");
    };
    assert_eq!(failure.to_string(), NOT_STARTED);
    let elsewhere = fake_cli(
        home.path(),
        "echo 'server listening on http://example.test:4096'\nexec sleep 30\n",
    );
    let Ok(Answer::NotServed(failure)) = served_limits(&elsewhere, location.path()).await else {
        panic!("a non-loopback address should not be trusted");
    };
    assert_eq!(failure.to_string(), NOT_STARTED);
    let missing = home.path().join("not-installed/opencode");
    assert!(matches!(
        served_limits(&missing, location.path()).await.unwrap(),
        Answer::NotInstalled
    ));
}
