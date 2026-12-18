//! Usage limits for the Grok CLI's own subscription sign-in.
//!
//! The Grok CLI signs in through xAI's OIDC service (`https://auth.x.ai`) and keeps the session
//! in `$GROK_HOME/auth.json`. Its session service reports the subscription's usage limit at
//! `/v1/billing`. Bruhs reads it only when the CLI uses xAI's sign-in and session service:
//! settings can point either somewhere else, and then the stored session isn't an xAI
//! subscription Bruhs can describe.
use super::{grouping::Identity, report::READER_TIMEOUT, AccountUsage};
use bruhs_models::{agent::AgentProvider, agent_extensions::QuotaWindow, toml};
use bruhs_time::Timestamp;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

pub(super) const BILLING_URL: &str = "https://cli-chat-proxy.grok.com/v1/billing?format=credits";
/// The Grok CLI's docs require this header, with this value, on session-service calls.
pub(super) const TOKEN_HEADER: &str = "X-XAI-Token-Auth";
pub(super) const TOKEN_KIND: &str = "xai-grok-cli";
const XAI_ISSUER: &str = "https://auth.x.ai";
/// xAI's marker in a billing refusal for an account without Privacy Mode.
const PRIVACY_MARKER: &str = "WKE=privacy-mode:";
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// Settings that move the CLI's sign-in or its session service (Grok CLI configuration
/// reference). `XAI_API_KEY` isn't here: a stored session takes precedence over it. Nor are
/// `GROK_CONFIG`/`GROK_CONFIG_PATH`, whose overlay can't change auth or network endpoints, or
/// `GROK_MODELS_BASE_URL`, which only serves inference.
const MOVES_SIGN_IN: &[&str] = &[
    "GROK_AUTH_PROVIDER_COMMAND",
    "GROK_CLI_CHAT_PROXY_BASE_URL",
    "GROK_OAUTH2_CLIENT_ID",
    "GROK_OAUTH2_ISSUER",
    "GROK_OAUTH2_PRINCIPAL_ID",
    "GROK_OAUTH2_PRINCIPAL_TYPE",
    "GROK_OIDC_CLIENT_ID",
    "GROK_OIDC_ISSUER",
];
/// The same settings in config files, under `[auth]` or `[grok_com_config]`.
const AUTH_KEYS: &[&[&str]] = &[
    &["auth_provider_command"],
    &["oidc", "issuer"],
    &["oidc", "client_id"],
    &["oauth2", "issuer"],
    &["oauth2", "client_id"],
    &["oauth2", "principal_type"],
    &["oauth2", "principal_id"],
];

const UNAVAILABLE: &str = "Grok usage limits are unavailable right now. Refresh to try again.";
const PRIVACY_MODE: &str = "xAI reports Grok usage limits only for accounts with Privacy Mode on. Turn it on in your xAI account, then refresh.";

// One message for every other failure: the details can carry account data.
fn failed() -> io::Error {
    io::Error::other(UNAVAILABLE)
}

#[derive(Deserialize)]
struct Credential {
    key: Option<String>,
    auth_mode: Option<String>,
    oidc_issuer: Option<String>,
    create_time: Option<String>,
    email: Option<String>,
}
impl Drop for Credential {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

fn read_file(path: &Path) -> io::Result<Option<Zeroizing<String>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(failed()),
    };
    let mut content = Zeroizing::new(String::new());
    file.take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut content)
        .map_err(|_| failed())?;
    if content.len() > MAX_BYTES {
        return Err(failed());
    }
    Ok(Some(content))
}

fn lookup<'a>(table: &'a toml::Table, path: &[&str]) -> Option<&'a toml::Value> {
    let (last, parents) = path.split_last()?;
    let mut table = table;
    for key in parents {
        match table.get(*key)? {
            toml::Value::Table(inner) => table = inner,
            _ => return None,
        }
    }
    table.get(*last)
}
fn set(value: Option<&toml::Value>) -> bool {
    match value {
        None => false,
        Some(toml::Value::String(s)) => !s.trim().is_empty(),
        Some(toml::Value::Array(a)) => !a.is_empty(),
        Some(toml::Value::Table(t)) => !t.is_empty(),
        Some(_) => true,
    }
}
/// Whether one config layer moves the sign-in or the session service.
fn moves_sign_in(config: &toml::Table) -> bool {
    ["auth", "grok_com_config"].iter().any(|section| {
        AUTH_KEYS
            .iter()
            .any(|key| set(lookup(config, &[&[*section][..], key].concat())))
            || matches!(
                lookup(config, &[*section, "preferred_method"]),
                Some(toml::Value::String(m)) if m.trim() == "api_key"
            )
    }) || set(lookup(config, &["endpoints", "cli_chat_proxy_base_url"]))
}

/// Whether the CLI's config layers, in the CLI's order (managed, user, requirements), leave
/// it on xAI's sign-in and session service. A project's `.grok/config.toml` can't set auth or
/// endpoints, so it isn't read.
fn first_party(home: &Path, system: &Path) -> io::Result<bool> {
    for path in [
        system.join("managed_config.toml"),
        home.join("managed_config.toml"),
        home.join("config.toml"),
        home.join("requirements.toml"),
        system.join("requirements.toml"),
    ] {
        if let Some(text) = read_file(&path)? {
            if moves_sign_in(&toml::parse(&text).map_err(|_| failed())?) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The newest xAI sign-in in an `auth.json`. Entries are keyed `{issuer}::{client_id}`; API
/// keys and other issuers' sign-ins are skipped, and so is the retired web-login entry,
/// which the current CLI no longer uses.
fn subscription(text: &str) -> io::Result<Option<Credential>> {
    let entries: HashMap<String, Credential> = serde_json::from_str(text).map_err(|_| failed())?;
    Ok(entries
        .into_iter()
        .filter(|(name, c)| {
            let issuer = c
                .oidc_issuer
                .as_deref()
                .or_else(|| name.split_once("::").map(|(issuer, _)| issuer));
            issuer.is_some_and(|i| i.trim().trim_end_matches('/') == XAI_ISSUER)
                && c.auth_mode.as_deref() != Some("api_key")
                && c.key.as_ref().is_some_and(|s| !s.trim().is_empty())
        })
        .max_by(|(a_name, a), (b_name, b)| {
            let created = |c: &Credential| {
                c.create_time
                    .as_deref()
                    .and_then(|t| Timestamp::parse_rfc3339(t).ok())
            };
            (created(a), a_name).cmp(&(created(b), b_name))
        })
        .map(|(_, c)| c))
}

async fn credential() -> io::Result<Option<Credential>> {
    let bindings = tokio::task::spawn_blocking(crate::secret_sources::load)
        .await
        .map_err(|_| failed())?
        .map_err(|_| failed())?;
    let setting = async |name: &str| -> io::Result<Option<Zeroizing<String>>> {
        Ok(bindings
            .provider_variable("grok", name)
            .await
            .map_err(|_| failed())?
            .map(Zeroizing::new)
            .filter(|s| !s.trim().is_empty()))
    };
    for name in MOVES_SIGN_IN {
        if setting(name).await?.is_some() {
            return Ok(None);
        }
    }
    let home = setting("GROK_HOME")
        .await?
        .map(|s| PathBuf::from(s.trim()))
        .or_else(|| std::env::home_dir().map(|p| p.join(".grok")))
        .ok_or_else(failed)?;
    // GROK_AUTH holds the auth file's content, GROK_AUTH_PATH names another file.
    let inline = setting("GROK_AUTH").await?;
    let path = match setting("GROK_AUTH_PATH").await? {
        Some(path) => PathBuf::from(path.trim()),
        None => home.join("auth.json"),
    };
    tokio::task::spawn_blocking(move || {
        if !first_party(&home, Path::new("/etc/grok"))? {
            return Ok(None);
        }
        match inline {
            Some(text) => subscription(&text),
            None => read_file(&path)?.map_or(Ok(None), |text| subscription(&text)),
        }
    })
    .await
    .map_err(|_| failed())?
}

pub(crate) async fn read() -> Option<AccountUsage> {
    crate::agent_extensions::availability::require_enabled(AgentProvider::Grok).ok()?;
    let checked_at = Timestamp::now();
    let reading = tokio::time::timeout(READER_TIMEOUT, async {
        let Some(mut credential) = credential().await? else {
            return Ok(None);
        };
        let email = credential
            .email
            .take()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let key = credential.key.as_deref().unwrap_or_default().trim();
        let account = email.as_deref().unwrap_or("Grok");
        let windows = fetch(BILLING_URL, key, account, checked_at.as_secs()).await;
        Ok::<_, io::Error>(Some((email, windows)))
    })
    .await;
    let (email, windows) = match reading {
        Ok(Ok(None)) => return None,
        Ok(Ok(Some(found))) => found,
        Ok(Err(_)) | Err(_) => (None, Err(failed())),
    };
    Some(AccountUsage {
        id: "grok".into(),
        label: email.clone().unwrap_or_else(|| "Grok".into()),
        provider: "Grok",
        identity: Identity {
            email,
            ..Default::default()
        },
        checked_at: checked_at.as_millis(),
        zero_spend_cap: false,
        plan: None,
        external: None,
        credits: None,
        windows,
    })
}

async fn fetch(url: &str, token: &str, account: &str, now: i64) -> io::Result<Vec<QuotaWindow>> {
    let mut response = super::report::client()
        .map_err(|_| failed())?
        .get(url)
        .bearer_auth(token)
        .header(TOKEN_HEADER, TOKEN_KIND)
        .send()
        .await
        .map_err(|_| failed())?;
    let status = response.status();
    if !status.is_success() && status != reqwest::StatusCode::FORBIDDEN {
        return Err(failed());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return Err(failed());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        let privacy = String::from_utf8_lossy(&bytes).contains(PRIVACY_MARKER);
        return Err(if privacy {
            io::Error::other(PRIVACY_MODE)
        } else {
            failed()
        });
    }
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    windows(&body, account, now)
}

/// The subscription's one usage window. xAI sends the percentage used; without it there is
/// no window, since a missing number says nothing about usage.
pub(super) fn windows(body: &Value, account: &str, now: i64) -> io::Result<Vec<QuotaWindow>> {
    let config = match body.get("config") {
        _ if !body.is_object() => return Err(failed()),
        None | Some(Value::Null) => return Ok(vec![]),
        Some(config) if config.is_object() => config,
        Some(_) => return Err(failed()),
    };
    let used = match config.get("creditUsagePercent") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(n) => n.as_f64().filter(|n| n.is_finite()).ok_or_else(failed)?,
    };
    let period = match config.get("currentPeriod") {
        None | Some(Value::Null) => &Value::Null,
        Some(period) if period.is_object() => period,
        Some(_) => return Err(failed()),
    };
    let kind = period["type"].as_str().unwrap_or_default();
    // The CLI's own usage view names the period the same way.
    let (id, name) = match kind.strip_prefix("USAGE_PERIOD_TYPE_").unwrap_or(kind) {
        "WEEKLY" => ("weekly", "Weekly limit"),
        "MONTHLY" => ("monthly", "Monthly limit"),
        _ => ("period", "Usage limit"),
    };
    let at = |key: &str| {
        period[key]
            .as_str()
            .and_then(|s| Timestamp::parse_rfc3339(s).ok())
    };
    let end = at("end");
    let duration_minutes = at("start")
        .zip(end)
        .map(|(start, end)| end.as_secs() - start.as_secs())
        .filter(|secs| *secs > 0)
        .and_then(|secs| u32::try_from((secs + 30) / 60).ok());
    Ok(vec![QuotaWindow {
        window_id: Some(id.into()),
        name: name.into(),
        provider: "grok".into(),
        account: account.into(),
        used_percent: used.clamp(0., 100.),
        duration_minutes,
        resets_at: end.map(|e| e.as_secs()),
        observed_at: now,
    }])
}

#[cfg(test)]
mod tests {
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
        let login = subscription(&file.to_string()).unwrap().unwrap();
        assert_eq!(login.key.as_deref(), Some("latest"));
        for rejected in [
            json!({"https://accounts.x.ai/sign-in": {"key":"web-login"}}),
            json!({"xai::api_key": {"key":"console-key"}}),
            json!({"https://sso.corp.test::client-7": entry("https://sso.corp.test", "oidc", "corp", "2031-05-01T00:00:00Z")}),
            json!({"https://auth.x.ai::blank": entry("https://auth.x.ai", "oidc", "  ", "2031-05-01T00:00:00Z")}),
        ] {
            assert!(
                subscription(&rejected.to_string()).unwrap().is_none(),
                "{rejected}"
            );
        }
        assert!(subscription("[]").is_err());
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
            let result = first_party(&home, &system);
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
        assert!(first_party(&home, &system).unwrap());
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
}
