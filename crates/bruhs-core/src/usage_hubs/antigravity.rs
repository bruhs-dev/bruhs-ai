//! Usage limits and models for the Google sign-in `agy` keeps for its ACP server, from the
//! OS keyring or `acp_token.json`.
//!
//! `agy` calls Google's Cloud Code service: personal (consumer) sign-ins use the daily host,
//! business sign-ins the production host. Bruhs asks the same host first and the other one
//! only when the first doesn't have the call (404).
use super::{
    grouping::{account_digest, Identity},
    report::READER_TIMEOUT,
    AccountUsage,
};
use bruhs_models::{agent::AgentProvider, agent_extensions::QuotaWindow};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

pub(super) mod windows;
const DAILY: &str = "https://daily-cloudcode-pa.googleapis.com";
const PROD: &str = "https://cloudcode-pa.googleapis.com";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const IDENTITY_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
const LIMIT: usize = 2 * 1024 * 1024;
const KEYRING_TARGETS: [(&str, &str); 3] = [
    ("gemini", "antigravity-acp"),
    ("antigravity-acp", "acp_token"),
    ("antigravity-acp", "oauth"),
];
/// A cached session is reused only while it has more than this left, so a request never
/// starts with a token about to expire.
const EXPIRY_MARGIN: Duration = Duration::from_secs(300);
/// Domain for the in-memory session cache key, versioned with its inputs.
const SESSION_DOMAIN: &[u8] = b"bruhs.antigravity.session.v2";

const UNAVAILABLE: &str =
    "Antigravity usage limits are unavailable right now. Refresh to try again.";
// One message for every failure: the details can carry account data.
fn failed() -> io::Error {
    io::Error::other(UNAVAILABLE)
}
/// Bruhs names itself, its version and the platform; it doesn't pose as another client.
pub(super) fn user_agent() -> String {
    format!(
        "bruhs/{} ({}; {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}
#[derive(Deserialize)]
struct Credential {
    #[serde(alias = "clientId")]
    client_id: String,
    #[serde(alias = "clientSecret")]
    client_secret: String,
    #[serde(alias = "refreshToken")]
    refresh_token: String,
    #[serde(default, alias = "projectId")]
    project_id: Option<String>,
}
impl Drop for Credential {
    fn drop(&mut self) {
        self.client_secret.zeroize();
        self.refresh_token.zeroize();
    }
}
struct Profile {
    credential: Credential,
    business: bool,
}
fn file(path: &Path) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(failed()),
    };
    let mut data = Zeroizing::new(Vec::new());
    f.take(LIMIT as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| failed())?;
    if data.len() > LIMIT {
        return Err(failed());
    }
    Ok(Some(data))
}
fn parse_credential(bytes: &[u8]) -> io::Result<Credential> {
    let c: Credential = serde_json::from_slice(bytes).map_err(|_| failed())?;
    if [&c.refresh_token, &c.client_id, &c.client_secret]
        .iter()
        .any(|s| s.trim().is_empty())
    {
        return Err(failed());
    }
    Ok(c)
}
fn read_os_keyring(service: &str, account: &str) -> io::Result<Option<Zeroizing<String>>> {
    match keyring::Entry::new(service, account).and_then(|entry| entry.get_password()) {
        Ok(secret) => Ok(Some(Zeroizing::new(secret))),
        Err(keyring::Error::NoEntry) => Ok(None),
        // Locked/unavailable OS keyrings should not prevent file fallback or crash refresh.
        Err(_) => Ok(None),
    }
}
fn open_profile_with_keyring(
    home: &Path,
    force_file_storage: bool,
    read_keyring: impl Fn(&str, &str) -> io::Result<Option<Zeroizing<String>>>,
) -> io::Result<Option<Profile>> {
    let dir = home.join("antigravity-acp");
    let settings: Value = match file(&dir.join("settings.json"))? {
        Some(s) => serde_json::from_slice(&s).map_err(|_| failed())?,
        None => Value::Null,
    };
    let business = match settings.pointer("/auth/type") {
        None => false,
        Some(v) if v == "oauth-personal" => false,
        Some(v) if v == "oauth-business" => true,
        _ => return Ok(None),
    };
    if !force_file_storage {
        for (service, account) in KEYRING_TARGETS {
            if let Some(secret) = read_keyring(service, account)? {
                let credential = parse_credential(secret.as_bytes())?;
                return Ok(Some(Profile {
                    credential,
                    business,
                }));
            }
        }
    }
    let Some(data) = file(&dir.join("acp_token.json"))? else {
        return Ok(None);
    };
    let credential = parse_credential(&data)?;
    Ok(Some(Profile {
        credential,
        business,
    }))
}
#[cfg(test)]
fn open_profile(home: &Path) -> io::Result<Option<Profile>> {
    open_profile_with_keyring(home, true, |_, _| Ok(None))
}
async fn profile() -> io::Result<Option<Profile>> {
    let vars = tokio::task::spawn_blocking(crate::secret_sources::load)
        .await
        .map_err(|_| failed())??;
    let setting = async |name: &str| {
        vars.provider_variable("antigravity", name)
            .await
            .map_err(|_| failed())
    };
    if matches!(
        setting("AGY_ADC_AUTH").await?.as_deref(),
        Some("1" | "true")
    ) {
        return Ok(None);
    }
    let force_file_storage = matches!(
        setting("AGY_ACP_FORCE_FILE_STORAGE").await?.as_deref(),
        Some("1" | "true")
    );
    let home = setting("GEMINI_HOME")
        .await?
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".gemini")))
        .ok_or_else(failed)?;
    if !home.is_absolute() {
        return Err(failed());
    }
    tokio::task::spawn_blocking(move || {
        open_profile_with_keyring(&home, force_file_storage, read_os_keyring)
    })
    .await
    .map_err(|_| failed())?
}
/// The body of a successful answer. A 404 comes back as `NotFound`, so a caller can try the
/// other host.
async fn response(req: RequestBuilder) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut res = req.send().await.map_err(|_| failed())?;
    if res.status() == StatusCode::NOT_FOUND {
        return Err(io::Error::new(io::ErrorKind::NotFound, UNAVAILABLE));
    }
    if !res.status().is_success() {
        return Err(failed());
    }
    let mut data = Zeroizing::new(Vec::new());
    while let Some(chunk) = res.chunk().await.map_err(|_| failed())? {
        if data.len() + chunk.len() > LIMIT {
            return Err(failed());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: u64,
}
impl Drop for Token {
    fn drop(&mut self) {
        self.access_token.zeroize();
    }
}
struct Session {
    profile_key: [u8; 32],
    access: Zeroizing<String>,
    account: Option<String>,
    expires: Instant,
}
type Cache = tokio::sync::Mutex<Option<Session>>;
static CACHE: Cache = Cache::const_new(None);
struct Endpoints<'a> {
    token: &'a str,
    identity: &'a str,
    daily: &'a str,
    prod: &'a str,
}
const GOOGLE: Endpoints<'static> = Endpoints {
    token: TOKEN_URL,
    identity: IDENTITY_URL,
    daily: DAILY,
    prod: PROD,
};

/// Which sign-in a cached session belongs to: a domain-separated hash of the fields that
/// make one, each length-prefixed so no two sign-ins can collide by shifting bytes.
fn profile_key(c: &Credential) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(SESSION_DOMAIN);
    for part in [
        c.client_id.as_str(),
        c.refresh_token.as_str(),
        c.project_id.as_deref().unwrap_or_default(),
    ] {
        hash.update(u64::try_from(part.len()).unwrap_or(u64::MAX).to_be_bytes());
        hash.update(part.as_bytes());
    }
    hash.finalize().into()
}

/// An access token for the sign-in and the Google account it belongs to, if Google says.
async fn session(
    client: &Client,
    c: &Credential,
    endpoints: &Endpoints<'_>,
    cache: &Cache,
) -> io::Result<(Zeroizing<String>, Option<String>)> {
    let profile_key = profile_key(c);
    let mut slot = cache.lock().await;
    if let Some(s) = slot.as_ref().filter(|s| {
        s.profile_key == profile_key
            && s.expires.saturating_duration_since(Instant::now()) > EXPIRY_MARGIN
    }) {
        return Ok((s.access.clone(), s.account.clone()));
    }
    *slot = None;
    let data = response(client.post(endpoints.token).form(&[
        ("grant_type", "refresh_token"),
        ("client_id", &c.client_id),
        ("client_secret", &c.client_secret),
        ("refresh_token", &c.refresh_token),
    ]))
    .await
    .map_err(|_| failed())?;
    let mut token: Token = serde_json::from_slice(&data).map_err(|_| failed())?;
    if token.expires_in == 0 || token.access_token.is_empty() {
        return Err(failed());
    }
    let access = Zeroizing::new(std::mem::take(&mut token.access_token));
    #[derive(Deserialize)]
    struct User {
        id: String,
    }
    // Without the account id the reading stays unidentified rather than guessed.
    let account = response(client.get(endpoints.identity).bearer_auth(&*access))
        .await
        .ok()
        .and_then(|v| serde_json::from_slice::<User>(&v).ok())
        .map(|u| u.id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .map(|id| account_digest("google-account", &id));
    if let Some(expires) = Instant::now().checked_add(Duration::from_secs(token.expires_in)) {
        *slot = Some(Session {
            profile_key,
            access: access.clone(),
            account: account.clone(),
            expires,
        });
    }
    drop(slot);
    Ok((access, account))
}

/// One Cloud Code call: the sign-in's own host first, the other only on a 404. `None` when
/// neither host has the call.
async fn call(
    client: &Client,
    profile: &Profile,
    endpoints: &Endpoints<'_>,
    access: &str,
    operation: &str,
) -> io::Result<Option<Value>> {
    let body = profile
        .credential
        .project_id
        .as_ref()
        .filter(|s| !s.is_empty())
        .map_or_else(|| json!({}), |s| json!({"project":s}));
    let hosts = if profile.business {
        [endpoints.prod, endpoints.daily]
    } else {
        [endpoints.daily, endpoints.prod]
    };
    for host in hosts {
        let request = client
            .post(format!("{host}/v1internal:{operation}"))
            .header(reqwest::header::USER_AGENT, user_agent())
            .bearer_auth(access)
            .json(&body);
        match response(request).await {
            Ok(bytes) => {
                return serde_json::from_slice(&bytes)
                    .map(Some)
                    .map_err(|_| failed())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(failed()),
        }
    }
    Ok(None)
}

/// Forget a session Google may have revoked early, so the next refresh signs in again.
async fn forget(cache: &Cache, access: &Zeroizing<String>) {
    let mut slot = cache.lock().await;
    if slot.as_ref().is_some_and(|s| s.access == *access) {
        *slot = None;
    }
}

/// The usage summary `agy usage` shows, or the per-model limits when the summary isn't
/// there or has no limits in it.
async fn read_profile(
    profile: &Profile,
    endpoints: &Endpoints<'_>,
    cache: &Cache,
) -> io::Result<(Option<String>, Vec<QuotaWindow>)> {
    let client = super::report::client().map_err(|_| failed())?;
    let (access, account) = session(&client, &profile.credential, endpoints, cache).await?;
    let read = async {
        for (operation, parse) in [
            (
                "retrieveUserQuotaSummary",
                windows::summary as fn(&Value, &str, i64) -> Vec<QuotaWindow>,
            ),
            ("fetchAvailableModels", windows::models),
        ] {
            let at = bruhs_time::Timestamp::now().as_millis();
            if let Some(data) = call(&client, profile, endpoints, &access, operation).await? {
                let rows = parse(&data, "Antigravity", at);
                if !rows.is_empty() {
                    return Ok(rows);
                }
            }
        }
        Err(failed())
    };
    match read.await {
        Ok(rows) => Ok((account, rows)),
        Err(e) => {
            forget(cache, &access).await;
            Err(e)
        }
    }
}
pub(crate) async fn read() -> Option<AccountUsage> {
    if crate::agent_extensions::availability::require_enabled(AgentProvider::Antigravity).is_err() {
        *CACHE.lock().await = None;
        return None;
    }
    let result = tokio::time::timeout(READER_TIMEOUT, async {
        let Some(p) = profile().await? else {
            *CACHE.lock().await = None;
            return Ok(None);
        };
        read_profile(&p, &GOOGLE, &CACHE).await.map(Some)
    })
    .await
    .unwrap_or_else(|_| Err(failed()));
    let (fingerprint, windows) = match result {
        Ok(None) => return None,
        Ok(Some((id, rows))) => (id, Ok(rows)),
        Err(_) => (None, Err(failed())),
    };
    Some(AccountUsage {
        id: "antigravity".into(),
        label: "Antigravity".into(),
        provider: "Antigravity",
        identity: Identity {
            fingerprint,
            ..Default::default()
        },
        checked_at: bruhs_time::Timestamp::now().as_millis(),
        credits: None,
        plan: None,
        external: None,
        zero_spend_cap: false,
        windows,
    })
}

async fn read_models_profile(
    profile: &Profile,
    endpoints: &Endpoints<'_>,
    cache: &Cache,
) -> io::Result<Value> {
    let client = super::report::client().map_err(|_| failed())?;
    let (access, _) = session(&client, &profile.credential, endpoints, cache).await?;
    let data = call(&client, profile, endpoints, &access, "fetchAvailableModels").await;
    match data {
        Ok(Some(data)) if data["models"].as_object().is_some_and(|m| !m.is_empty()) => {
            Ok(json!({ "models": data["models"] }))
        }
        _ => {
            forget(cache, &access).await;
            Err(failed())
        }
    }
}

/// Fetch available Antigravity models for the local signed-in OAuth account
/// (used as a fallback when `agy acp` does not list models).
pub(crate) async fn fetch_available_models() -> io::Result<Option<Value>> {
    if crate::agent_extensions::availability::require_enabled(AgentProvider::Antigravity).is_err() {
        return Ok(None);
    }
    let Some(p) = profile().await? else {
        return Ok(None);
    };
    read_models_profile(&p, &GOOGLE, &CACHE).await.map(Some)
}

#[cfg(test)]
mod tests;
