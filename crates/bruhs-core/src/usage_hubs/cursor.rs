use super::{report::READER_TIMEOUT, AccountUsage};
use bruhs_models::{agent::AgentProvider, agent_extensions::QuotaWindow};
use reqwest::{Client, RequestBuilder};
use serde::{de::DeserializeOwned, Deserialize};
use std::io;
use url::{Host, Url};
use zeroize::{Zeroize, Zeroizing};

const DEFAULT_ENDPOINT: &str = "https://api2.cursor.sh/";
const TOKEN: &str = "CURSOR_AUTH_TOKEN";
const API_KEY: &str = "CURSOR_API_KEY";
const ENDPOINT: &str = "CURSOR_API_ENDPOINT";

const UNAVAILABLE: &str = "Cursor usage limits are unavailable right now. Refresh to try again.";
fn failure_without_account_details() -> io::Error {
    io::Error::other(UNAVAILABLE)
}

pub(crate) async fn read() -> Option<AccountUsage> {
    if crate::agent_extensions::availability::require_enabled(AgentProvider::Cursor).is_err() {
        return None;
    }
    let checked_at = bruhs_time::Timestamp::now();
    let result = tokio::time::timeout(READER_TIMEOUT, async {
        let bindings = tokio::task::spawn_blocking(crate::secret_sources::load)
            .await
            .map_err(|_| failure_without_account_details())?
            .map_err(|_| failure_without_account_details())?;
        let setting = async |name: &str| -> io::Result<Option<Zeroizing<String>>> {
            Ok(bindings
                .provider_variable("cursor", name)
                .await
                .map_err(|_| io::Error::other("Could not resolve the Cursor settings in Secrets."))?
                .map(Zeroizing::new)
                .filter(|v| !v.trim().is_empty()))
        };
        let token = setting(TOKEN).await?;
        let api_key = if token.is_none() {
            setting(API_KEY).await?
        } else {
            None
        };
        if token.is_none() && api_key.is_none() {
            return Ok(None);
        }
        let configured = setting(ENDPOINT).await?;
        let endpoint = endpoint(configured.as_ref().map_or(DEFAULT_ENDPOINT, |s| s.trim()))?;
        let client = super::report::client()?;
        let windows = fetch(&client, &endpoint, token, api_key, checked_at.as_secs()).await?;
        Ok(Some(windows))
    })
    .await
    .unwrap_or_else(|_| Err(failure_without_account_details()));
    Some(AccountUsage {
        zero_spend_cap: false,
        label: "Cursor".into(),
        id: "cursor".into(),
        provider: "Cursor",
        plan: None,
        identity: Default::default(),
        checked_at: checked_at.as_millis(),
        credits: None,
        external: None,
        windows: result.transpose()?,
    })
}

fn endpoint(value: &str) -> io::Result<Url> {
    let fail = || {
        io::Error::other("Check the Cursor API endpoint. Use HTTPS or a local loopback address.")
    };
    let mut base = Url::parse(value).map_err(|_| fail())?;
    let local = match base.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    if !(base.scheme() == "https" || base.scheme() == "http" && local)
        || base.host().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err(fail());
    }
    if !base.path().ends_with('/') {
        base.path_segments_mut().map_err(|_| fail())?.push("");
    }
    Ok(base)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exchange {
    access_token: Option<String>,
    refresh_token: Option<String>,
}
impl Drop for Exchange {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}

async fn fetch(
    client: &Client,
    endpoint: &Url,
    token: Option<Zeroizing<String>>,
    api_key: Option<Zeroizing<String>>,
    observed_at: i64,
) -> io::Result<Vec<QuotaWindow>> {
    let token = match token {
        Some(token) => token,
        None => {
            let key = api_key.ok_or_else(failure_without_account_details)?;
            let request = client
                .post(
                    endpoint
                        .join("auth/exchange_user_api_key")
                        .map_err(|_| failure_without_account_details())?,
                )
                .bearer_auth(key.trim());
            let mut exchange: Exchange = post(request).await?;
            let filled = |s: &Option<String>| s.as_ref().is_some_and(|s| !s.trim().is_empty());
            if !filled(&exchange.access_token) || !filled(&exchange.refresh_token) {
                return Err(failure_without_account_details());
            }
            Zeroizing::new(exchange.access_token.take().unwrap_or_default())
        }
    };
    let request = client
        .post(
            endpoint
                .join("aiserver.v1.DashboardService/GetCurrentPeriodUsage")
                .map_err(|_| failure_without_account_details())?,
        )
        .bearer_auth(token.trim())
        .header("connect-protocol-version", "1");
    let usage: Dashboard = post(request).await?;
    Ok(usage.windows(observed_at))
}

async fn post<T: DeserializeOwned>(request: RequestBuilder) -> io::Result<T> {
    let mut response = request
        .json(&serde_json::json!({}))
        .send()
        .await
        .map_err(|_| failure_without_account_details())?;
    if !response.status().is_success() {
        return Err(failure_without_account_details());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| failure_without_account_details())?
    {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err(failure_without_account_details());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| failure_without_account_details())
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Millis {
    Number(f64),
    Text(String),
}
impl Millis {
    fn positive(self) -> Option<f64> {
        let n = match self {
            Self::Number(n) => n,
            Self::Text(s) => s.trim().parse().ok()?,
        };
        (n.is_finite() && n > 0. && n <= 8.64e15).then_some(n)
    }
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    total_percent_used: Option<f64>,
    auto_percent_used: Option<f64>,
    api_percent_used: Option<f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dashboard {
    billing_cycle_start: Option<Millis>,
    billing_cycle_end: Option<Millis>,
    plan_usage: Option<Plan>,
}
impl Dashboard {
    fn windows(self, observed_at: i64) -> Vec<QuotaWindow> {
        let end = self.billing_cycle_end.and_then(Millis::positive);
        let duration_minutes = end
            .zip(self.billing_cycle_start.and_then(Millis::positive))
            .map(|(end, start)| ((end - start) / 60000.).round())
            .filter(|n| (1. ..=f64::from(u32::MAX)).contains(n))
            .map(|n| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "filtered to finite values within 1..=u32::MAX"
                )]
                {
                    n as u32
                }
            });
        let plan = self.plan_usage.unwrap_or_default();
        [
            ("totalPercentUsed", "Total usage", plan.total_percent_used),
            ("autoPercentUsed", "Auto + Composer", plan.auto_percent_used),
            ("apiPercentUsed", "API", plan.api_percent_used),
        ]
        .into_iter()
        .filter_map(|(id, name, value)| {
            Some(QuotaWindow {
                window_id: Some(id.into()),
                name: name.into(),
                provider: "cursor".into(),
                account: "Cursor".into(),
                observed_at,
                used_percent: value?.clamp(0., 100.),
                resets_at: end.map(|ms| {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "positive millisecond epoch divided by 1000 fits in i64"
                    )]
                    {
                        (ms / 1000.) as i64
                    }
                }),
                duration_minutes,
            })
        })
        .collect()
    }
}

#[cfg(test)]
mod tests;
