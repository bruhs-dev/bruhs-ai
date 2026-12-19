use super::*;
use bruhs_mock_http::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use serde_json::json;
use sha2::{Digest, Sha256};

fn active(path: &Path) -> Vec<(String, Option<String>)> {
    current_table_keys(path)
        .unwrap()
        .into_iter()
        .map(|c| (c.key.as_str().to_owned(), c.issued_for_workspace))
        .collect()
}
async fn go(endpoint: &str, keys: &[(&str, Option<&str>)]) -> io::Result<Option<AccountUsage>> {
    let keys = keys
        .iter()
        .map(|(key, org)| GoKey {
            key: Zeroizing::new((*key).to_owned()),
            issued_for_workspace: org.map(str::to_owned),
        })
        .collect();
    first_accepted_key_usage(&crate::http_client::client(), endpoint, keys).await
}

#[test]
fn credentials_follow_opencode_active_order_and_stay_with_first_party_consoles() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("opencode.db");
    assert!(active(&path).is_empty());
    assert!(!path.exists());
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE credential (id TEXT PRIMARY KEY, integration_id TEXT, label TEXT NOT NULL,
             value TEXT NOT NULL, connector_id TEXT, method_id TEXT, active INTEGER,
             time_created INTEGER, time_updated INTEGER)",
    )
    .unwrap();
    let row = |id: &str, integration: &str, active: Option<i64>, created: i64, value: Value| {
        db.execute(
            "INSERT INTO credential VALUES (?1, ?2, 'default', ?3, NULL, NULL, ?4, ?5, ?5)",
            rusqlite::params![id, integration, value.to_string(), active, created],
        )
        .unwrap();
    };
    let key = |key: &str, metadata: Value| json!({"type":"key","key":key,"metadata":metadata});
    row(
        "go-a",
        "opencode-go",
        None,
        50,
        key("go-unflagged", json!({})),
    );
    row(
        "go-b",
        "opencode-go",
        Some(1),
        10,
        key("go-flagged", json!({})),
    );
    row(
        "oc-a",
        "opencode",
        Some(0),
        5,
        key("console-older", json!({})),
    );
    row(
        "oc-b",
        "opencode",
        Some(0),
        90,
        key(
            "console-newest",
            json!({"server":"https://console.opencode.ai/","orgID":"wrk_51"}),
        ),
    );
    row("zz", "anthropic", Some(1), 99, key("unrelated", json!({})));
    assert_eq!(
        active(&path),
        [
            ("go-flagged".to_owned(), None),
            ("console-newest".to_owned(), Some("wrk_51".to_owned()))
        ],
        "a flagged row beats a newer unflagged one, and with every row switched off the \
             newest one is still the current credential, as in OpenCode"
    );
    row(
        "go-c",
        "opencode-go",
        Some(1),
        70,
        key(
            "self-hosted",
            json!({"server":"https://opencode.example.test/console"}),
        ),
    );
    assert_eq!(
        active(&path),
        [("console-newest".to_owned(), Some("wrk_51".to_owned()))],
        "a self-hosted console keeps its key, and an older row doesn't replace it"
    );
}

#[tokio::test]
async fn go_usage_moves_past_rejected_keys_and_stops_without_a_subscription() {
    let server = MockServer::start().await;
    let usage = format!("{}/zen/go/v1/usage", server.uri());
    let meter = |percent: f64, status: &str, at: &str| json!({"status":status,"percent":percent,"resetsAt":at});
    let body = json!({"usage":{
        "rolling":meter(31., "ok", "2031-06-01T05:00:00Z"),
        "weekly":meter(64., "rate-limited", "2031-06-02T00:00:00Z"),
        "monthly":meter(8., "ok", "2031-06-30T00:00:00Z")
    }});
    Mock::given(method("GET"))
        .and(path("/zen/go/v1/usage"))
        .and(header("authorization", "Bearer revoked"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/zen/go/v1/usage"))
        .and(header("authorization", "Bearer current"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/zen/go/v1/usage"))
        .and(header("authorization", "Bearer no-go"))
        .respond_with(ResponseTemplate::new(403))
        .expect(1)
        .mount(&server)
        .await;
    let report = go(&usage, &[("revoked", None), ("current", None)])
        .await
        .unwrap()
        .unwrap();
    let rows = report.windows.unwrap();
    assert_eq!(
        rows.iter()
            .map(|w| (
                w.window_id.as_deref().unwrap(),
                w.name.as_str(),
                w.used_percent,
                w.duration_minutes
            ))
            .collect::<Vec<_>>(),
        [
            ("go-5h", "5-hour limit", 31., Some(300)),
            ("go-weekly", "Weekly limit", 100., Some(10080)),
            ("go-monthly", "Monthly limit", 8., None),
        ]
    );
    assert_eq!(rows[2].resets_at, Some(1_940_544_000));
    let fingerprint = report.identity.fingerprint.unwrap();
    assert!(!fingerprint.contains("current"));
    let unkeyed = format!("{:x}", Sha256::digest(b"opencode-go\0current"));
    assert_ne!(fingerprint, unkeyed);
    assert!(go(&usage, &[("no-go", None), ("current", None)])
        .await
        .unwrap()
        .is_none());
    let with_org = go(&usage, &[("current", Some("wrk_51"))])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        with_org.identity.fingerprint.as_deref(),
        Some("workspace:wrk_51")
    );
}
