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
pub(super) const TOKEN_HEADER: &str = "X-XAI-Token-Auth";
pub(super) const TOKEN_KIND: &str = "xai-grok-cli";
const XAI_ISSUER: &str = "https://auth.x.ai";
const PRIVACY_MODE_REFUSAL_MARKER: &str = "WKE=privacy-mode:";
const MAX_BYTES: usize = 2 * 1024 * 1024;

const ENV_SETTINGS_THAT_MOVE_SIGN_IN: &[&str] = &[
    "GROK_AUTH_PROVIDER_COMMAND",
    "GROK_CLI_CHAT_PROXY_BASE_URL",
    "GROK_OAUTH2_CLIENT_ID",
    "GROK_OAUTH2_ISSUER",
    "GROK_OAUTH2_PRINCIPAL_ID",
    "GROK_OAUTH2_PRINCIPAL_TYPE",
    "GROK_OIDC_CLIENT_ID",
    "GROK_OIDC_ISSUER",
];
const CONFIG_KEYS_THAT_MOVE_SIGN_IN: &[&[&str]] = &[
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

fn failure_without_account_details() -> io::Error {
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
        Err(_) => return Err(failure_without_account_details()),
    };
    let mut content = Zeroizing::new(String::new());
    file.take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut content)
        .map_err(|_| failure_without_account_details())?;
    if content.len() > MAX_BYTES {
        return Err(failure_without_account_details());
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
fn moves_sign_in(config: &toml::Table) -> bool {
    ["auth", "grok_com_config"].iter().any(|section| {
        CONFIG_KEYS_THAT_MOVE_SIGN_IN
            .iter()
            .any(|key| set(lookup(config, &[&[*section][..], key].concat())))
            || matches!(
                lookup(config, &[*section, "preferred_method"]),
                Some(toml::Value::String(m)) if m.trim() == "api_key"
            )
    }) || set(lookup(config, &["endpoints", "cli_chat_proxy_base_url"]))
}

fn config_layers_keep_xai_sign_in(home: &Path, system: &Path) -> io::Result<bool> {
    for path in [
        system.join("managed_config.toml"),
        home.join("managed_config.toml"),
        home.join("config.toml"),
        home.join("requirements.toml"),
        system.join("requirements.toml"),
    ] {
        if let Some(text) = read_file(&path)? {
            if moves_sign_in(&toml::parse(&text).map_err(|_| failure_without_account_details())?) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn newest_xai_sign_in(text: &str) -> io::Result<Option<Credential>> {
    let entries: HashMap<String, Credential> =
        serde_json::from_str(text).map_err(|_| failure_without_account_details())?;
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
        .map_err(|_| failure_without_account_details())?
        .map_err(|_| failure_without_account_details())?;
    let setting = async |name: &str| -> io::Result<Option<Zeroizing<String>>> {
        Ok(bindings
            .provider_variable("grok", name)
            .await
            .map_err(|_| failure_without_account_details())?
            .map(Zeroizing::new)
            .filter(|s| !s.trim().is_empty()))
    };
    for name in ENV_SETTINGS_THAT_MOVE_SIGN_IN {
        if setting(name).await?.is_some() {
            return Ok(None);
        }
    }
    let home = setting("GROK_HOME")
        .await?
        .map(|s| PathBuf::from(s.trim()))
        .or_else(|| std::env::home_dir().map(|p| p.join(".grok")))
        .ok_or_else(failure_without_account_details)?;
    let auth_file_content = setting("GROK_AUTH").await?;
    let path = match setting("GROK_AUTH_PATH").await? {
        Some(path) => PathBuf::from(path.trim()),
        None => home.join("auth.json"),
    };
    tokio::task::spawn_blocking(move || {
        if !config_layers_keep_xai_sign_in(&home, Path::new("/etc/grok"))? {
            return Ok(None);
        }
        match auth_file_content {
            Some(text) => newest_xai_sign_in(&text),
            None => read_file(&path)?.map_or(Ok(None), |text| newest_xai_sign_in(&text)),
        }
    })
    .await
    .map_err(|_| failure_without_account_details())?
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
        Ok(Err(_)) | Err(_) => (None, Err(failure_without_account_details())),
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
        .map_err(|_| failure_without_account_details())?
        .get(url)
        .bearer_auth(token)
        .header(TOKEN_HEADER, TOKEN_KIND)
        .send()
        .await
        .map_err(|_| failure_without_account_details())?;
    let status = response.status();
    if !status.is_success() && status != reqwest::StatusCode::FORBIDDEN {
        return Err(failure_without_account_details());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| failure_without_account_details())?
    {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return Err(failure_without_account_details());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        let privacy = String::from_utf8_lossy(&bytes).contains(PRIVACY_MODE_REFUSAL_MARKER);
        return Err(if privacy {
            io::Error::other(PRIVACY_MODE)
        } else {
            failure_without_account_details()
        });
    }
    let body: Value =
        serde_json::from_slice(&bytes).map_err(|_| failure_without_account_details())?;
    windows(&body, account, now)
}

pub(super) fn windows(body: &Value, account: &str, now: i64) -> io::Result<Vec<QuotaWindow>> {
    let config = match body.get("config") {
        _ if !body.is_object() => return Err(failure_without_account_details()),
        None | Some(Value::Null) => return Ok(vec![]),
        Some(config) if config.is_object() => config,
        Some(_) => return Err(failure_without_account_details()),
    };
    let used = match config.get("creditUsagePercent") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(failure_without_account_details)?,
    };
    let period = match config.get("currentPeriod") {
        None | Some(Value::Null) => &Value::Null,
        Some(period) if period.is_object() => period,
        Some(_) => return Err(failure_without_account_details()),
    };
    let kind = period["type"].as_str().unwrap_or_default();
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
mod tests;
