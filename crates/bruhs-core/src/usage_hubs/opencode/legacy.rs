use super::{account, body, error, window, AccountUsage};
use crate::usage_hubs::grouping::account_digest;
use reqwest::{Client, StatusCode};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
#[cfg(test)]
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;
use zeroize::{Zeroize, Zeroizing};

const USAGE: &str = "https://opencode.ai/zen/go/v1/usage";
const OPENCODE_CONSOLE: &str = "https://opencode.ai/console";
const RETIRED_CONSOLE_NOW_OPENCODE_CONSOLE: &str = "https://console.opencode.ai";
const GO_KEY_INTEGRATIONS_GO_FIRST: [&str; 2] = ["opencode-go", "opencode"];
const KEY_REVOKED: StatusCode = StatusCode::UNAUTHORIZED;
const NO_GO_SUBSCRIPTION: StatusCode = StatusCode::FORBIDDEN;
const RATE_LIMITED: &str = "rate-limited";
const KEY_DIGEST_KIND: &str = "opencode-go-key";
const MAX_BYTES: usize = 1024 * 1024;

struct GoKey {
    key: Zeroizing<String>,
    issued_for_workspace: Option<String>,
}

pub(super) async fn read() -> io::Result<Option<AccountUsage>> {
    let keys = tokio::task::spawn_blocking(keys_in_opencode_preference_order)
        .await
        .map_err(|_| error())??;
    if keys.is_empty() {
        return Ok(None);
    }
    let client = crate::usage_hubs::report::client().map_err(|_| error())?;
    first_accepted_key_usage(&client, USAGE, keys).await
}

fn keys_in_opencode_preference_order() -> io::Result<Vec<GoKey>> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| bruhs_os::BaseDirs::new().map(|b| b.home_dir().join(".local/share")))
        .ok_or_else(error)?
        .join("opencode");
    let inline = std::env::var("OPENCODE_AUTH_CONTENT")
        .ok()
        .filter(|s| !s.is_empty())
        .map(Zeroizing::new);
    let db = std::env::var_os("OPENCODE_DB")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "opencode.db".into());
    let mut found = if inline.is_none() && db != ":memory:" {
        current_table_keys(&data.join(db))?
    } else {
        Vec::new()
    };
    let auth = match inline {
        Some(value) => Some(value),
        None => read_limited(&data.join("auth.json"))?,
    };
    #[derive(Deserialize)]
    struct File {
        #[serde(rename = "opencode-go")]
        go: Option<Credential>,
    }
    let from_file = auth
        .as_deref()
        .map(|s| serde_json::from_str::<File>(s))
        .transpose()
        .map_err(|_| error())?
        .and_then(|f| f.go)
        .filter(|c| c.kind == "api")
        .and_then(|mut c| c.key.take());
    if let Some(key) = from_file.or_else(|| std::env::var("OPENCODE_API_KEY").ok()) {
        add(&mut found, key, None);
    }
    Ok(found)
}

fn read_limited(path: &Path) -> io::Result<Option<Zeroizing<String>>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(error()),
    };
    let mut value = Zeroizing::new(String::new());
    file.take(2 * MAX_BYTES as u64 + 1)
        .read_to_string(&mut value)
        .map_err(|_| error())?;
    if value.len() > 2 * MAX_BYTES {
        return Err(error());
    }
    Ok(Some(value))
}

fn add(found: &mut Vec<GoKey>, key: String, workspace: Option<String>) {
    let key = Zeroizing::new(key);
    let trimmed = key.trim();
    if !trimmed.is_empty() && !found.iter().any(|c| c.key.as_str() == trimmed) {
        found.push(GoKey {
            key: Zeroizing::new(trimmed.to_owned()),
            issued_for_workspace: workspace
                .map(|o| o.trim().to_owned())
                .filter(|o| !o.is_empty()),
        });
    }
}

#[derive(Deserialize)]
struct Credential {
    #[serde(rename = "type", default)]
    kind: String,
    key: Option<String>,
    metadata: Option<Metadata>,
}
impl Drop for Credential {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}
#[derive(Deserialize)]
struct Metadata {
    server: Option<String>,
    #[serde(rename = "orgID")]
    org: Option<String>,
}

fn issued_by_opencode_console(server: Option<&str>) -> bool {
    let server = server.map(str::trim).filter(|s| !s.is_empty());
    let server = match server {
        None => OPENCODE_CONSOLE,
        Some(s) if s.trim_end_matches('/') == RETIRED_CONSOLE_NOW_OPENCODE_CONSOLE => {
            OPENCODE_CONSOLE
        }
        Some(s) => s,
    };
    Url::parse(server).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str() == Some("opencode.ai")
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn current_table_keys(path: &Path) -> io::Result<Vec<GoKey>> {
    let mut found = Vec::new();
    if !path.try_exists().map_err(|_| error())? {
        return Ok(found);
    }
    let db =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| error())?;
    db.busy_timeout(Duration::from_millis(100))
        .map_err(|_| error())?;
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='credential')",
            [],
            |r| r.get(0),
        )
        .map_err(|_| error())?;
    if !exists {
        return Ok(found);
    }
    for integration in GO_KEY_INTEGRATIONS_GO_FIRST {
        let value: Option<Zeroizing<String>> = db
            .query_row(
                "SELECT value FROM credential WHERE integration_id = ?1
                 ORDER BY active DESC, time_created DESC, id DESC LIMIT 1",
                [integration],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|_| error())?
            .map(Zeroizing::new);
        let Some(value) = value.filter(|v| v.len() <= MAX_BYTES) else {
            continue;
        };
        let Ok(mut stored) = serde_json::from_str::<Credential>(&value) else {
            continue;
        };
        let metadata = stored.metadata.take();
        let server = metadata.as_ref().and_then(|m| m.server.as_deref());
        if stored.kind != "key" || !issued_by_opencode_console(server) {
            continue;
        }
        if let Some(key) = stored.key.take() {
            add(&mut found, key, metadata.and_then(|m| m.org));
        }
    }
    Ok(found)
}

#[derive(Deserialize)]
struct Usage {
    usage: Windows,
}
#[derive(Deserialize)]
struct Windows {
    rolling: Meter,
    weekly: Meter,
    monthly: Meter,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meter {
    #[serde(default)]
    status: String,
    percent: f64,
    resets_at: String,
}
impl Meter {
    fn used_or_full_when_rate_limited(&self) -> f64 {
        if self.status == RATE_LIMITED {
            100.
        } else {
            self.percent
        }
    }
}

async fn first_accepted_key_usage(
    client: &Client,
    endpoint: &str,
    keys: Vec<GoKey>,
) -> io::Result<Option<AccountUsage>> {
    for GoKey {
        key,
        issued_for_workspace: org,
    } in keys
    {
        let mut request = client.get(endpoint).bearer_auth(key.as_str());
        if let Some(org) = &org {
            request = request.header("x-opencode-org-id", org);
        }
        let response = request.send().await.map_err(|_| error())?;
        let status = response.status();
        if status == KEY_REVOKED {
            continue;
        }
        if status == NO_GO_SUBSCRIPTION {
            return Ok(None);
        }
        let Usage { usage } = body(response).await?;
        let windows = [
            ("go-5h", "5-hour limit", usage.rolling, Some(300)),
            ("go-weekly", "Weekly limit", usage.weekly, Some(10080)),
            ("go-monthly", "Monthly limit", usage.monthly, None),
        ]
        .into_iter()
        .map(|(id, name, meter, duration)| {
            Ok(window(
                "OpenCode Go",
                Some(id.into()),
                name.into(),
                meter.used_or_full_when_rate_limited(),
                duration,
                bruhs_time::Timestamp::parse_rfc3339(&meter.resets_at)
                    .map_err(|_| error())?
                    .as_secs(),
            ))
        })
        .collect::<io::Result<Vec<_>>>()?;
        let identity = match org {
            Some(org) => format!("workspace:{org}"),
            None => account_digest(KEY_DIGEST_KIND, &key),
        };
        return Ok(Some(account(
            "OpenCode Go".into(),
            None,
            Some(identity),
            Ok(windows),
        )));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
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
        first_accepted_key_usage(&Client::new(), endpoint, keys).await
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
}
