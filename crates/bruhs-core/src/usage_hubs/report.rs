use super::credits::ResetCredits;
use super::{credits, normalize_url, Hub};
use bruhs_models::agent_extensions::QuotaWindow;
use futures_util::{stream, StreamExt};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{json, Value};
use std::{io, time::Duration};
use url::Url;

pub(super) const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const READER_TIMEOUT: Duration = Duration::from_secs(30);
const HUB_CONCURRENCY: usize = 3;

pub(super) const ACCOUNT_UNREADABLE: &str = "The hub couldn’t read usage for this account.";
const UNREACHABLE: &str = "Bruhs couldn’t reach the hub. Check its address and that it’s running.";
const INTERRUPTED: &str = "The hub stopped answering partway through. Refresh to try again.";
const TOO_LARGE: &str = "The hub sent more data than a usage report holds.";
const NOT_JSON: &str = "The hub sent a reply Bruhs couldn’t read.";
const NO_ACCOUNT_LIST: &str = "The hub’s account list was in a form Bruhs couldn’t read.";
const NO_INDEX: &str = "The hub listed an account without the index it needs to call it.";
const VENDOR_REPLY: &str = "The provider’s usage reply was in a form Bruhs couldn’t read.";
const NO_PROJECT: &str = "The hub has no Google Cloud project for this Antigravity account.";

fn timed_out() -> String {
    format!(
        "The hub didn’t answer within {} seconds.",
        REQUEST_TIMEOUT.as_secs()
    )
}
pub struct AccountUsage {
    pub zero_spend_cap: bool,
    pub external: Option<super::ExternalUsage>,
    pub plan: Option<String>,
    pub(super) identity: super::grouping::Identity,
    pub(super) checked_at: i64,
    pub id: String,
    pub label: String,
    pub credits: Option<ResetCredits>,
    pub provider: &'static str,
    pub windows: io::Result<Vec<QuotaWindow>>,
}

/// Read local provider limits, workspace usage pages and explicit provider errors.
/// Journal observations stay local because they carry no account identity.
///
/// Every usage reader and hub call shares one 15 second limit per request, so a slow
/// vendor reads the same everywhere, and each reader has one 30 second limit covering its
/// local files, sign-in exchange and usage request.
pub async fn device_accounts() -> Vec<AccountUsage> {
    use bruhs_models::agent::AgentProvider;
    let read = |provider: AgentProvider, label: &'static str| async move {
        let observation = crate::agent_extensions::quota::provider_observation(provider)
            .await
            .ok()?;
        if observation.windows.is_empty()
            && observation.email.is_none()
            && observation.workspace.is_none()
        {
            return None;
        }
        Some(AccountUsage {
            zero_spend_cap: observation.zero_spend_cap,
            external: None,
            id: provider.as_str().to_owned(),
            label: observation
                .email
                .clone()
                .unwrap_or_else(|| label.to_owned()),
            provider: label,
            plan: observation.plan,
            checked_at: observation.checked_at,
            identity: super::grouping::Identity {
                email: observation.email,
                workspace: observation.workspace,
                fingerprint: None,
            },
            credits: None,
            windows: Ok(observation.windows),
        })
    };
    let (opencode, cursor, grok, antigravity, codex, claude) = tokio::join!(
        super::opencode::read(),
        super::cursor::read(),
        super::grok::read(),
        super::antigravity::read(),
        read(AgentProvider::Codex, "Codex"),
        read(AgentProvider::Claude, "Claude")
    );
    [codex, claude, opencode, cursor, grok, antigravity]
        .into_iter()
        .flatten()
        .collect()
}
pub(super) fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

async fn send(request: RequestBuilder) -> io::Result<reqwest::Response> {
    request.send().await.map_err(|e| {
        io::Error::other(if e.is_timeout() {
            timed_out()
        } else {
            UNREACHABLE.to_owned()
        })
    })
}

pub(super) async fn management_response(request: RequestBuilder) -> io::Result<reqwest::Response> {
    checked(send(request).await?)
}

fn checked(response: reqwest::Response) -> io::Result<reqwest::Response> {
    if !response.status().is_success() {
        return Err(io::Error::other(format!(
            "The hub turned the request down (HTTP {}).",
            response.status().as_u16()
        )));
    }
    Ok(response)
}

async fn response_json(request: RequestBuilder) -> io::Result<Value> {
    read_json(management_response(request).await?).await
}

async fn read_json(mut response: reqwest::Response) -> io::Result<Value> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| io::Error::other(INTERRUPTED))?
    {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err(io::Error::other(TOO_LARGE));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| io::Error::other(NOT_JSON))
}

/// Read the usage of every account a CLIProxyAPI hub holds.
///
/// Bruhs asks the hub's `/v8/management` API and uses `/v0/management` only when a hub
/// from before CLIProxyAPI v8 answers 404; CLIProxyAPI retires its built-in v0 routes on
/// 2027-01-01.
///
/// Bruhs reads usage only for the vendors it has a usage endpoint for, named by
/// CLIProxyAPI's OAuth provider ids (management API v8); the rest are left out, not shown
/// empty. CLIProxyAPI forwards each call with that account's credential, so at most three
/// accounts are read at once to keep one hub from bursting a vendor. Requests share the
/// per request limit described on [`device_accounts`].
///
/// - Codex: the account's token and, for a workspace sign-in, the ChatGPT account it acts
///   in, as the Codex backend client sends them.
/// - Claude: the OAuth beta flag the Claude CLI sends to the usage endpoint. Bruhs sends no
///   client version it can't stand behind.
/// - Grok: the token marker the Grok CLI's session-service docs require on every call.
/// - Antigravity: the Google account id names the account; the email the hub lists may be
///   stale, so it is left out.
pub async fn report(hub: &Hub) -> io::Result<Vec<AccountUsage>> {
    let key = hub.checked_key().await?;
    fetch(normalize_url(&hub.url)?, &key).await
}
pub(super) fn client() -> io::Result<Client> {
    crate::http_client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(io::Error::other)
}
#[derive(Debug, Clone)]
pub(super) struct Management {
    root: Url,
    v8: bool,
}

impl Management {
    fn path(&self, v8: &str, v0: &str) -> io::Result<Url> {
        let (version, name) = if self.v8 {
            ("v8/management/", v8)
        } else {
            ("v0/management/", v0)
        };
        self.root
            .join(version)
            .and_then(|management| management.join(name))
            .map_err(io::Error::other)
    }

    pub(super) fn api_call(&self) -> io::Result<Url> {
        self.path("requests/api-call", "api-call")
    }

    pub(super) fn cooldown_reset(&self) -> io::Result<Url> {
        self.path("routing/cooldown/reset", "reset-quota")
    }

    pub(super) fn serves(root: &Url, endpoint: &Url) -> bool {
        [true, false].into_iter().any(|v8| {
            Management {
                root: root.clone(),
                v8,
            }
            .api_call()
            .is_ok_and(|url| url == *endpoint)
        })
    }
}

pub(super) async fn accounts(
    client: &Client,
    root: &Url,
    key: &str,
) -> io::Result<(Management, Vec<Value>)> {
    let list = |management: &Management| -> io::Result<RequestBuilder> {
        Ok(client
            .get(management.path("credentials", "auth-files")?)
            .bearer_auth(key))
    };
    let mut management = Management {
        root: root.clone(),
        v8: true,
    };
    let mut response = send(list(&management)?).await?;
    if response.status() == StatusCode::NOT_FOUND {
        management.v8 = false;
        response = send(list(&management)?).await?;
    }
    let list = read_json(checked(response)?).await?;
    #[derive(serde::Deserialize)]
    struct AccountList {
        files: Vec<Value>,
    }
    serde_json::from_value::<AccountList>(list)
        .map(|list| (management, list.files))
        .map_err(|_| io::Error::other(NO_ACCOUNT_LIST))
}
fn usage_provider(cliproxy_oauth_provider_id: &str) -> Option<&'static str> {
    match cliproxy_oauth_provider_id {
        "antigravity" => Some("Antigravity"),
        "claude" => Some("Claude"),
        "codex" => Some("Codex"),
        "xai" => Some("Grok"),
        _ => None,
    }
}

async fn fetch(base: Url, key: &str) -> io::Result<Vec<AccountUsage>> {
    let client = client()?;
    let (management, files) = accounts(&client, &base, key).await?;
    let endpoint = management.api_call()?;
    let accounts = files
        .iter()
        .filter_map(|file| {
            if file["disabled"] == true {
                return None;
            }
            let provider = usage_provider(file["provider"].as_str()?)?;
            let (client, endpoint) = (&client, &endpoint);
            Some(async move {
                let checked_at = bruhs_time::Timestamp::now().as_millis();
                let label = file["email"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .or(file["id"].as_str())
                    .unwrap_or(provider)
                    .to_owned();
                let (plan, windows, zero_spend_cap) =
                    match probe(client, endpoint, key, file, provider, &label).await {
                        Ok(reading) => (reading.plan, Ok(reading.windows), reading.zero_spend_cap),
                        Err(error) => (None, Err(error), false),
                    };
                let credits = if provider == "Codex" && windows.is_ok() {
                    credits::available(client, endpoint, key, file).await.ok()
                } else {
                    None
                };
                let mut identity = super::grouping::Identity {
                    email: text(&file["email"]),
                    workspace: text(&file["id_token"]["chatgpt_account_id"]),
                    fingerprint: None,
                };
                if provider == "Antigravity" && windows.as_ref().is_ok_and(|w| !w.is_empty()) {
                    if let Ok(info) = account_call(
                        client,
                        endpoint,
                        key,
                        file,
                        "https://www.googleapis.com/oauth2/v2/userinfo",
                        json!({"Authorization":"Bearer $TOKEN$"}),
                        None,
                    )
                    .await
                    {
                        if let Some(id) = text(&info["id"]) {
                            identity = super::grouping::Identity {
                                fingerprint: Some(super::grouping::account_digest(
                                    "google-account",
                                    &id,
                                )),
                                ..Default::default()
                            };
                        }
                    }
                }
                AccountUsage {
                    zero_spend_cap,
                    external: None,
                    plan,
                    identity,
                    checked_at,
                    id: file["id"].as_str().unwrap_or_default().into(),
                    credits,
                    label,
                    provider,
                    windows,
                }
            })
        })
        .collect::<Vec<_>>();
    Ok(stream::iter(accounts)
        .buffered(HUB_CONCURRENCY)
        .collect()
        .await)
}

struct HubReading {
    plan: Option<String>,
    windows: Vec<QuotaWindow>,
    zero_spend_cap: bool,
}

async fn probe(
    client: &Client,
    endpoint: &Url,
    key: &str,
    file: &Value,
    provider: &'static str,
    account: &str,
) -> io::Result<HubReading> {
    let token = "Bearer $TOKEN$";
    let (url, header, data) = match provider {
        "Codex" => (
            "https://chatgpt.com/backend-api/wham/usage",
            codex_headers(file),
            None,
        ),
        "Claude" => (
            "https://api.anthropic.com/api/oauth/usage",
            json!({"Authorization":token, "anthropic-beta":"oauth-2025-04-20"}),
            None,
        ),
        "Grok" => (
            super::grok::BILLING_URL,
            json!({"Authorization":token, (super::grok::TOKEN_HEADER):super::grok::TOKEN_KIND}),
            None,
        ),
        _ => {
            let project = file["project_id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| io::Error::other(NO_PROJECT))?;
            let agent = super::antigravity::user_agent();
            (
                "https://daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
                json!({"Authorization":token,"Content-Type":"application/json","User-Agent":agent}),
                Some(json!({"project":project})),
            )
        }
    };
    let requested_at = bruhs_time::Timestamp::now().as_millis();
    let usage = account_call(client, endpoint, key, file, url, header, data)
        .await
        .map_err(|_| io::Error::other(ACCOUNT_UNREADABLE))?;
    let plan = (provider == "Codex")
        .then(|| {
            text(&usage["plan_type"])
                .or_else(|| text(&file["id_token"]["plan_type"]))
                .or_else(|| text(&file["id_token"]["chatgpt_plan_type"]))
        })
        .flatten();
    let windows = if provider == "Grok" {
        super::grok::windows(&usage, account, bruhs_time::Timestamp::now().as_secs())?
    } else if provider == "Antigravity" {
        super::antigravity::windows::summary(&usage, account, requested_at)
    } else {
        windows(&usage, provider, account, plan.as_deref())
    };
    Ok(HubReading {
        plan,
        windows,
        zero_spend_cap: provider == "Claude"
            && crate::agent_extensions::quota::claude_zero_spend_cap(&usage),
    })
}

pub(super) fn codex_headers(file: &Value) -> Value {
    let mut header = json!({"Authorization":"Bearer $TOKEN$"});
    if let Some(id) = text(&file["id_token"]["chatgpt_account_id"]) {
        header["ChatGPT-Account-Id"] = json!(id);
    }
    header
}
pub(super) async fn account_call(
    client: &Client,
    endpoint: &Url,
    key: &str,
    file: &Value,
    url: &'static str,
    header: Value,
    data: Option<Value>,
) -> io::Result<Value> {
    let index = file["auth_index"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other(NO_INDEX))?;
    let mut body = json!({"auth_index":index,"method": if data.is_some() {"POST"} else {"GET"}, "url":url,"header":header});
    if let Some(data) = data {
        body["data"] = json!(data.to_string());
    }
    let response =
        response_json(client.post(endpoint.clone()).bearer_auth(key).json(&body)).await?;
    if !response["status_code"]
        .as_u64()
        .is_some_and(|n| (200..300).contains(&n))
    {
        return Err(io::Error::other(ACCOUNT_UNREADABLE));
    }
    serde_json::from_str(response["body"].as_str().unwrap_or(""))
        .map_err(|_| io::Error::other(VENDOR_REPLY))
}

fn timestamp(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| {
        bruhs_time::Zoned::parse_rfc3339(v.as_str()?)
            .ok()
            .map(|t| t.as_secs())
    })
}
fn windows(v: &Value, provider: &str, account: &str, plan: Option<&str>) -> Vec<QuotaWindow> {
    let now = bruhs_time::Timestamp::now().as_secs();
    let mut rows = Vec::new();
    let mut add = |name: &str, used: Option<f64>, resets_at, duration_minutes| {
        if let Some(used) = used.filter(|n| n.is_finite()) {
            rows.push(QuotaWindow {
                window_id: None,
                name: name.into(),
                account: account.into(),
                provider: provider.into(),
                used_percent: used.clamp(0., 100.),
                duration_minutes,
                observed_at: now,
                resets_at,
            });
        }
    };
    match provider {
        "Codex" => {
            for (id, fallback) in [
                ("primary_window", "Primary"),
                ("secondary_window", "Secondary"),
            ] {
                let w = &v["rate_limit"][id];
                let mins = w["limit_window_seconds"]
                    .as_u64()
                    .and_then(|s| u32::try_from(s / 60).ok());
                let mins = mins.filter(|n| *n > 0).unwrap_or(match (id, plan) {
                    ("secondary_window", _) => 10080,
                    (_, Some("free" | "go")) => 43200,
                    _ => 300,
                });
                let label = match mins {
                    300 => "5-hour",
                    10080 => "Weekly",
                    43200 => "Monthly",
                    _ => fallback,
                };
                add(
                    label,
                    w["used_percent"].as_f64(),
                    timestamp(&w["reset_at"]),
                    Some(mins),
                );
            }
        }
        "Claude" => {
            let scoped = v["limits"].as_array().into_iter().flatten().filter(|w| w["kind"] == "weekly_scoped").map(|w|json!({"display_name":w["scope"]["model"]["display_name"],"utilization":w["percent"],"resets_at":w["resets_at"]})).collect::<Vec<_>>();
            let limits = json!({"rate_limits":{"five_hour":v["five_hour"],"seven_day":v["seven_day"],"model_scoped":scoped,"spend":v["spend"],"extra_usage":v["extra_usage"]}});
            rows = crate::agent_extensions::quota::claude_windows(&limits, now).unwrap_or_default();
            for w in &mut rows {
                w.account = account.into();
                w.name = match w.name.as_str() {
                    "five_hour" => "5-hour".into(),
                    "seven_day" => "Weekly".into(),
                    "monthly_spend" => "Monthly spend".into(),
                    other => other
                        .strip_prefix("seven_day_")
                        .map_or_else(|| other.to_owned(), |model| format!("Weekly ({model})")),
                };
            }
        }
        _ => {}
    }
    rows
}

#[cfg(test)]
mod tests;
