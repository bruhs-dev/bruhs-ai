mod legacy;

use super::{grouping::Identity, report::READER_TIMEOUT, AccountUsage};
use bruhs_models::{
    agent::AgentProvider, agent_extensions::QuotaWindow, num::ToIntSaturating as _, Uuid,
};
use reqwest::{header::CONTENT_TYPE, Client, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{collections::HashSet, future::Future, io, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader, Lines},
    process::{Child, ChildStdout, Command},
};
use url::Url;
use zeroize::Zeroizing;

/// The page where a person manages their usage outside Bruhs: the OpenCode Console usage page
/// of the workspace OpenCode is signed in to.
///
/// OpenCode's server reports it as `workspace.usageURL` beside the workspace's limits
/// (`packages/core/src/usage-limits.ts` in github.com/sst/opencode). The
/// [`crate::usage_hubs`] module docs say how the OpenCode reader turns those limits into
/// windows.
#[derive(Clone, Serialize)]
pub struct ExternalUsage {
    /// The page's title on the usage screen, which names the workspace when OpenCode knows it.
    pub label: String,
    /// The page's HTTPS address, without credentials.
    pub url: String,
}

const PROVIDER: &str = "OpenCode";
const READER_ID: &str = "opencode";
const CONSOLE: &str = "OpenCode Console";
const UNAVAILABLE: &str = "OpenCode usage limits are unavailable right now. Refresh to try again.";
const NOT_STARTED: &str =
    "Bruhs couldn’t start OpenCode to read its usage limits. Check that OpenCode starts from a terminal.";
const SIGNED_OUT: &str =
    "OpenCode Console signed you out. To sign in again, run opencode auth login opencode in a terminal.";

const LIMITS_ROUTE: &str = "/api/experimental/usage/limits";
const LOCATION_QUERY: &str = "location[directory]";
const SERVER_USER: &str = "opencode";
const PASSWORD_VARIABLE: &str = "OPENCODE_PASSWORD";
const OLDER_PASSWORD_VARIABLE: &str = "OPENCODE_SERVER_PASSWORD";
const OLDER_USER_VARIABLE: &str = "OPENCODE_SERVER_USERNAME";
const SERVICE: &str = "opencode";
const SIGNED_OUT_REPLY: &str = "Reconnect OpenCode Console";
const LOOPBACK: &str = "127.0.0.1";
const LISTENING: &str = "server listening on ";
const STARTUP_WAIT: Duration = Duration::from_secs(20);
const MAX_REPLY_BYTES: usize = 1024 * 1024;

const FULL: f64 = 100.;
const UNKNOWN_RESET: i64 = 0;
const MILLIS_PER_SECOND: f64 = 1000.;
const SESSION_MINUTES: u32 = 5 * 60;
const WEEK_MINUTES: u32 = 7 * 24 * 60;
const PER_MODEL: &str = "model";
const COMBINED: &str = "combined";
const CHOSEN_MODELS: &str = "models";
const EACH_MODEL: &str = "each model";
const UNNAMED_MODELS: &str = "selected models";
const NAMED_MODELS: usize = 3;

fn error() -> io::Error {
    io::Error::other(UNAVAILABLE)
}
fn not_started() -> io::Error {
    io::Error::other(NOT_STARTED)
}
fn signed_out() -> io::Error {
    io::Error::other(SIGNED_OUT)
}

pub(crate) async fn read() -> Option<AccountUsage> {
    if crate::agent_extensions::availability::require_enabled(AgentProvider::OpenCode).is_err() {
        return None;
    }
    let reading = tokio::time::timeout(READER_TIMEOUT, current())
        .await
        .unwrap_or_else(|_| Err(error()));
    match reading {
        Ok(usage) => usage,
        Err(failure) => Some(account(PROVIDER.into(), None, None, Err(failure))),
    }
}

async fn current() -> io::Result<Option<AccountUsage>> {
    let program = crate::agent::opencode_executable().map_err(|_| not_started())?;
    let location = bruhs_os::temp::tempdir().map_err(|_| not_started())?;
    settle(
        served_limits(&program, location.path()).await?,
        legacy::read(),
    )
    .await
}

enum Answer {
    Limits(Box<Console>),
    SignedOut,
    NoRoute,
    NotInstalled,
    NotServed(io::Error),
}

async fn settle(
    answer: Answer,
    older_release_reading: impl Future<Output = io::Result<Option<AccountUsage>>>,
) -> io::Result<Option<AccountUsage>> {
    match answer {
        Answer::Limits(console) => Ok(Some(console.usage())),
        Answer::SignedOut | Answer::NoRoute | Answer::NotInstalled => older_release_reading.await,
        Answer::NotServed(failure) => match older_release_reading.await {
            Ok(Some(usage)) => Ok(Some(usage)),
            Ok(None) | Err(_) => Err(failure),
        },
    }
}

fn command(program: &Path, location: &Path) -> Command {
    let mut command = crate::process::background_tokio_command(program);
    command
        .current_dir(location)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    crate::connections::protect_command(&mut command);
    command
}

async fn served_limits(program: &Path, location: &Path) -> io::Result<Answer> {
    let password = Zeroizing::new(Uuid::new_v4().to_string());
    let server = match Server::start(program, location, &password).await {
        Ok(Some(server)) => server,
        Ok(None) => return Ok(Answer::NotInstalled),
        Err(failure) => return Ok(Answer::NotServed(failure)),
    };
    let client = super::report::client().map_err(|_| error())?;
    ask(&client, &server.base, &password, location).await
}

struct Server {
    base: Url,
    _output: Lines<BufReader<ChildStdout>>,
    #[cfg(unix)]
    _group: crate::agent::ProcessGroup,
    _child: Child,
}

impl Server {
    async fn start(program: &Path, location: &Path, password: &str) -> io::Result<Option<Self>> {
        let port = std::net::TcpListener::bind((LOOPBACK, 0))
            .and_then(|listener| listener.local_addr())
            .map_err(|_| not_started())?
            .port();
        let mut command = command(program, location);
        command
            .arg("serve")
            .arg(format!("--hostname={LOOPBACK}"))
            .arg(format!("--port={port}"))
            .env(PASSWORD_VARIABLE, password)
            .env(OLDER_PASSWORD_VARIABLE, password)
            .env(OLDER_USER_VARIABLE, SERVER_USER);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(failure) if failure.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(not_started()),
        };
        #[cfg(unix)]
        let group = crate::agent::ProcessGroup::of(&child);
        let mut output = BufReader::new(child.stdout.take().ok_or_else(not_started)?).lines();
        let base = tokio::time::timeout(STARTUP_WAIT, announced(&mut output))
            .await
            .map_err(|_| not_started())??;
        Ok(Some(Self {
            base,
            _output: output,
            #[cfg(unix)]
            _group: group,
            _child: child,
        }))
    }
}

async fn announced(output: &mut Lines<BufReader<ChildStdout>>) -> io::Result<Url> {
    while let Some(line) = output.next_line().await.map_err(|_| not_started())? {
        if let Some((_, address)) = line.split_once(LISTENING) {
            return loopback(address.trim()).ok_or_else(not_started);
        }
    }
    Err(not_started())
}

fn loopback(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    (url.scheme() == "http"
        && url.host_str() == Some(LOOPBACK)
        && url.port().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

async fn ask(client: &Client, base: &Url, password: &str, location: &Path) -> io::Result<Answer> {
    let url = base.join(LIMITS_ROUTE).map_err(|_| error())?;
    let location = location.to_str().ok_or_else(not_started)?;
    let response = client
        .get(url)
        .basic_auth(SERVER_USER, Some(password))
        .query(&[(LOCATION_QUERY, location)])
        .send()
        .await
        .map_err(|_| error())?;
    if response.status() == StatusCode::NOT_FOUND || is_web_page(&response) {
        return Ok(Answer::NoRoute);
    }
    if response.status() == StatusCode::SERVICE_UNAVAILABLE {
        let refusal: Refusal = json(response).await?;
        return Err(if refusal.signed_out() {
            signed_out()
        } else {
            error()
        });
    }
    let envelope: Envelope = body(response).await?;
    let console: Option<Console> = serde_json::from_value(envelope.data).map_err(|_| error())?;
    Ok(console.map_or(Answer::SignedOut, |console| {
        Answer::Limits(Box::new(console))
    }))
}

fn is_web_page(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("text/html"))
}

async fn body<T: DeserializeOwned>(response: reqwest::Response) -> io::Result<T> {
    if !response.status().is_success() {
        return Err(error());
    }
    json(response).await
}

async fn json<T: DeserializeOwned>(mut response: reqwest::Response) -> io::Result<T> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| error())? {
        if bytes.len() + chunk.len() > MAX_REPLY_BYTES {
            return Err(error());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| error())
}

#[derive(Deserialize)]
struct Envelope {
    data: serde_json::Value,
}

#[derive(Deserialize)]
struct Refusal {
    #[serde(default)]
    message: String,
    #[serde(default)]
    service: Option<String>,
}

impl Refusal {
    fn signed_out(&self) -> bool {
        self.service.as_deref() == Some(SERVICE)
            && self.message.trim_start().starts_with(SIGNED_OUT_REPLY)
    }
}

#[derive(Deserialize)]
struct Console {
    workspace: Workspace,
    #[serde(default)]
    go: Option<Go>,
    #[serde(default)]
    budgets: Vec<Budget>,
}
#[derive(Deserialize)]
struct Workspace {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(rename = "usageURL", default)]
    url: Option<String>,
}
#[derive(Deserialize)]
struct Go {
    rolling: Meter,
    weekly: Meter,
    monthly: Meter,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meter {
    percent: f64,
    #[serde(default)]
    limited: bool,
    #[serde(default)]
    resets_at: Option<f64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Budget {
    id: String,
    #[serde(default)]
    limit: Option<f64>,
    #[serde(default)]
    spent: Option<f64>,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    per: String,
    #[serde(default)]
    coverage: String,
    #[serde(default)]
    models: Vec<Model>,
    #[serde(default)]
    vendors: Vec<String>,
    #[serde(default)]
    input_price_at_least: Option<f64>,
    #[serde(default)]
    shared: bool,
    #[serde(default)]
    resets_at: Option<f64>,
}
#[derive(Deserialize)]
struct Model {
    #[serde(rename = "providerID")]
    provider_id: String,
    #[serde(rename = "modelID")]
    model_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    spent: Option<f64>,
}

fn window(
    account: &str,
    window_id: Option<String>,
    name: String,
    used: f64,
    duration: Option<u32>,
    resets_at: i64,
) -> QuotaWindow {
    QuotaWindow {
        window_id,
        provider: PROVIDER.into(),
        account: account.into(),
        name,
        used_percent: if used.is_finite() {
            used.clamp(0., FULL)
        } else {
            FULL
        },
        duration_minutes: duration,
        resets_at: (resets_at > UNKNOWN_RESET).then_some(resets_at),
        observed_at: bruhs_time::Timestamp::now().as_secs(),
    }
}

fn account(
    label: String,
    external: Option<ExternalUsage>,
    identity: Option<String>,
    windows: io::Result<Vec<QuotaWindow>>,
) -> AccountUsage {
    AccountUsage {
        zero_spend_cap: false,
        external,
        plan: None,
        identity: Identity {
            fingerprint: identity,
            ..Identity::default()
        },
        checked_at: bruhs_time::Timestamp::now().as_millis(),
        id: READER_ID.into(),
        label,
        credits: None,
        provider: PROVIDER,
        windows,
    }
}

fn reset_seconds(millis: Option<f64>) -> i64 {
    millis
        .filter(|ms| ms.is_finite() && *ms > 0.)
        .map_or(UNKNOWN_RESET, |ms| {
            (ms / MILLIS_PER_SECOND).floor().to_i64_saturating()
        })
}

fn share(spent: Option<f64>, limit: f64) -> f64 {
    let spent = spent.filter(|s| s.is_finite()).unwrap_or(0.).max(0.);
    if limit <= 0. {
        return FULL;
    }
    (spent / limit * FULL).clamp(0., FULL)
}

fn dollars(amount: f64) -> String {
    let amount = amount.max(0.);
    if amount.fract().abs() < f64::EPSILON {
        format!("${amount:.0}")
    } else {
        format!("${amount:.2}")
    }
}

fn joined(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl Console {
    fn usage(&self) -> AccountUsage {
        let label = self.workspace.label();
        let mut ids = HashSet::new();
        let windows = self
            .go
            .iter()
            .flat_map(|go| go.windows(&label))
            .chain(self.budgets.iter().flat_map(|b| b.windows(&label)))
            .filter(|w| ids.insert(w.window_id.clone()))
            .collect();
        account(
            label,
            self.workspace.page(),
            self.workspace.identity(),
            Ok(windows),
        )
    }
}

impl Workspace {
    fn name(&self) -> Option<&str> {
        self.name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
    }
    fn label(&self) -> String {
        self.name().unwrap_or(CONSOLE).to_owned()
    }
    fn page(&self) -> Option<ExternalUsage> {
        let url = Url::parse(self.url.as_deref()?.trim()).ok()?;
        let safe = url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none();
        safe.then(|| ExternalUsage {
            label: self
                .name()
                .map_or_else(|| CONSOLE.to_owned(), |n| format!("{CONSOLE} for {n}")),
            url: url.into(),
        })
    }
    fn identity(&self) -> Option<String> {
        let id = self.id.trim();
        (!id.is_empty()).then(|| format!("workspace:{id}"))
    }
}

impl Go {
    fn windows(&self, account: &str) -> [QuotaWindow; 3] {
        [
            (
                "go-5h",
                "5-hour limit",
                &self.rolling,
                Some(SESSION_MINUTES),
            ),
            (
                "go-weekly",
                "Weekly limit",
                &self.weekly,
                Some(WEEK_MINUTES),
            ),
            ("go-monthly", "Monthly limit", &self.monthly, None),
        ]
        .map(|(id, name, meter, duration)| {
            window(
                account,
                Some(id.into()),
                name.into(),
                meter.used(),
                duration,
                reset_seconds(meter.resets_at),
            )
        })
    }
}

impl Meter {
    fn used(&self) -> f64 {
        if self.limited {
            FULL
        } else {
            self.percent
        }
    }
}

impl Model {
    fn display(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            format!("{}/{}", self.provider_id, self.model_id)
        } else {
            name.to_owned()
        }
    }
}

impl Budget {
    fn windows(&self, account: &str) -> Vec<QuotaWindow> {
        let rule = self.id.trim();
        let Some(limit) = self.limit.filter(|l| l.is_finite()) else {
            return Vec::new();
        };
        if rule.is_empty() {
            return Vec::new();
        }
        let id = format!("budget:{rule}");
        let resets = reset_seconds(self.resets_at);
        if self.per == PER_MODEL && !self.models.is_empty() {
            return self
                .models
                .iter()
                .map(|model| {
                    window(
                        account,
                        Some(format!("{id}:{}/{}", model.provider_id, model.model_id)),
                        self.name(limit, Some(model.display())),
                        share(model.spent, limit),
                        None,
                        resets,
                    )
                })
                .collect();
        }
        let subject = if self.per == PER_MODEL {
            Some(EACH_MODEL.to_owned())
        } else {
            self.covered()
        };
        vec![window(
            account,
            Some(id),
            self.name(limit, subject),
            share(self.spent, limit),
            None,
            resets,
        )]
    }

    fn name(&self, limit: f64, subject: Option<String>) -> String {
        let kind = match (self.scope.as_str(), self.shared) {
            (COMBINED, true) => "workspace budget",
            (COMBINED, false) => "group budget",
            _ => "budget",
        };
        let name = format!("Monthly {} {kind}", dollars(limit));
        match subject {
            Some(subject) => format!("{name} for {subject}"),
            None => name,
        }
    }

    fn covered(&self) -> Option<String> {
        if self.coverage != CHOSEN_MODELS {
            return None;
        }
        let vendors: Vec<String> = self
            .vendors
            .iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect();
        let vendors = (!vendors.is_empty()).then(|| format!("{} models", joined(&vendors)));
        let price = self
            .input_price_at_least
            .filter(|p| p.is_finite() && *p >= 0.)
            .map(|p| format!("from {} per 1M input tokens", dollars(p)));
        Some(match (vendors, price) {
            (Some(vendors), Some(price)) => format!("{vendors} {price}"),
            (Some(vendors), None) => vendors,
            (None, Some(price)) => format!("models {price}"),
            (None, None) => self.picked(),
        })
    }

    fn picked(&self) -> String {
        let names: Vec<String> = self.models.iter().map(Model::display).collect();
        if names.is_empty() {
            return UNNAMED_MODELS.into();
        }
        if names.len() > NAMED_MODELS {
            let more = names.len() - NAMED_MODELS;
            return format!("{} and {more} more", names[..NAMED_MODELS].join(", "));
        }
        joined(&names)
    }
}

#[cfg(test)]
mod tests;
