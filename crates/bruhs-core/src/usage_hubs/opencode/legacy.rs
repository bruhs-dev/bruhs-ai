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
mod tests;
