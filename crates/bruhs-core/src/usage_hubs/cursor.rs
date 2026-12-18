//! Usage limits for a Cursor plan, read from the dashboard service the Cursor CLI signs in to.
//!
//! Cursor's plans meter usage in pools: one for Cursor's own models (Auto and Composer), one
//! for other providers' models billed at API rates, and the plan as a whole. The dashboard
//! reports each pool as a percentage, so Bruhs shows those numbers as they are and draws a
//! window only for a pool the dashboard reports.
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
// One message for every failure: the details can carry account data.
fn failed() -> io::Error {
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
            .map_err(|_| failed())?
            .map_err(|_| failed())?;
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
    .unwrap_or_else(|_| Err(failed()));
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

/// A session from exchanging an API key. The CLI accepts one only with both tokens.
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

/// A session token is used as is. An API key is exchanged for a session first, at the same
/// endpoint the usage request goes to, as the Cursor CLI does with `--endpoint` or
/// `CURSOR_API_ENDPOINT`.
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
            let key = api_key.ok_or_else(failed)?;
            let request = client
                .post(
                    endpoint
                        .join("auth/exchange_user_api_key")
                        .map_err(|_| failed())?,
                )
                .bearer_auth(key.trim());
            let mut exchange: Exchange = post(request).await?;
            let filled = |s: &Option<String>| s.as_ref().is_some_and(|s| !s.trim().is_empty());
            if !filled(&exchange.access_token) || !filled(&exchange.refresh_token) {
                return Err(failed());
            }
            Zeroizing::new(exchange.access_token.take().unwrap_or_default())
        }
    };
    // Connect protocol unary call with a JSON body.
    let request = client
        .post(
            endpoint
                .join("aiserver.v1.DashboardService/GetCurrentPeriodUsage")
                .map_err(|_| failed())?,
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
        .map_err(|_| failed())?;
    if !response.status().is_success() {
        return Err(failed());
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err(failed());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| failed())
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
        // Each window is named as Cursor names the pool and keyed by the dashboard field it
        // reads, which the pool views also use.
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
mod tests {
    use super::*;
    use bruhs_mock_http::{
        matchers::{body_json, header, method, path},
        Mock, MockServer, ResponseTemplate,
    };
    use serde_json::json;

    const USAGE: &str = "aiserver.v1.DashboardService/GetCurrentPeriodUsage";

    #[tokio::test]
    async fn api_key_is_exchanged_at_the_endpoint_the_cli_is_pointed_at() {
        let server = MockServer::start().await;
        let relay = endpoint(&format!("{}/relay", server.uri())).unwrap();
        Mock::given(method("POST"))
            .and(path("/relay/auth/exchange_user_api_key"))
            .and(header("authorization", "Bearer key-for-relay"))
            .and(body_json(json!({})))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({"accessToken":"relay-session","refreshToken":"unused-refresh"}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!("/relay/{USAGE}")))
            .and(header("authorization", "Bearer relay-session"))
            .and(header("connect-protocol-version", "1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "billingCycleStart":"1900000000000","billingCycleEnd":1902592000000_i64,
                "planUsage":{"totalPercentUsed":61,"autoPercentUsed":12.5,"apiPercentUsed":140}
            })))
            .expect(1)
            .mount(&server)
            .await;
        let rows = fetch(
            &super::super::report::client().unwrap(),
            &relay,
            None,
            Some(Zeroizing::new("key-for-relay".into())),
            9,
        )
        .await
        .unwrap();
        assert_eq!(
            rows.iter()
                .map(|w| (
                    w.window_id.as_deref().unwrap(),
                    w.name.as_str(),
                    w.used_percent
                ))
                .collect::<Vec<_>>(),
            [
                ("totalPercentUsed", "Total usage", 61.),
                ("autoPercentUsed", "Auto + Composer", 12.5),
                ("apiPercentUsed", "API", 100.)
            ]
        );
        assert_eq!(rows[2].duration_minutes, Some(30 * 1440));
        assert_eq!(rows[2].resets_at, Some(1_902_592_000));
        assert_eq!(rows[2].observed_at, 9);
    }

    #[tokio::test]
    async fn an_exchange_without_a_session_and_redirects_both_fail_quietly() {
        let server = MockServer::start().await;
        let elsewhere = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/auth/exchange_user_api_key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"accessToken":" "})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(format!("/moved/{USAGE}")))
            .and(header("authorization", "Bearer token-wins"))
            .respond_with(ResponseTemplate::new(308).insert_header("Location", elsewhere.uri()))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&elsewhere)
            .await;
        let client = super::super::report::client().unwrap();
        let base = endpoint(&server.uri()).unwrap();
        let error = fetch(&client, &base, None, Some(Zeroizing::new("key".into())), 1)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), UNAVAILABLE);
        let moved = endpoint(&format!("{}/moved/", server.uri())).unwrap();
        let error = fetch(
            &client,
            &moved,
            Some(Zeroizing::new("token-wins".into())),
            Some(Zeroizing::new("never-sent".into())),
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), UNAVAILABLE);
    }

    #[test]
    fn only_reported_percentages_become_windows() {
        let dashboard: Dashboard = serde_json::from_value(
            json!({"billingCycleEnd":"soon","planUsage":{"autoPercentUsed":0,"totalSpend":900}}),
        )
        .unwrap();
        let rows = dashboard.windows(4);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].window_id.as_deref(), rows[0].name.as_str()),
            (Some("autoPercentUsed"), "Auto + Composer")
        );
        assert_eq!((rows[0].duration_minutes, rows[0].resets_at), (None, None));
        let empty: Dashboard = serde_json::from_value(json!({})).unwrap();
        assert!(empty.windows(4).is_empty());
    }
}
