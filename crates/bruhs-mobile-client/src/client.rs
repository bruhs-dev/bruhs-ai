use crate::{
    host::{origin_of, Authority, Host, Pairing},
    transport::*,
    ClientResult, Delivery, Failure, FailureKind,
};
use bruhs_models::{
    coordination::{CoordinationCommand, GuestProposal},
    mobile::*,
    Uuid,
};
use reqwest::{Method, StatusCode, Url};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use url::form_urlencoded;

fn incompatible() -> Failure {
    Failure::invalid("The host returned an incompatible response. Update Bruhs on both devices.")
}
fn query(route: &str, params: &[(&str, &str)]) -> String {
    let encoded = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().copied())
        .finish();
    format!("/api/mobile/{route}?{encoded}")
}
async fn request<T: DeserializeOwned>(
    transport: &impl Transport,
    r: WireRequest,
) -> ClientResult<T> {
    let mutation = r.method != Method::GET;
    let response = transport.send(r).await.map_err(|mut e| {
        e.delivery = mutation.then_some(Delivery::Uncertain);
        e
    })?;
    let status = response.status;
    let delivery = mutation.then_some(
        if status.is_client_error() && status != StatusCode::REQUEST_TIMEOUT {
            Delivery::Rejected
        } else {
            Delivery::Uncertain
        },
    );
    let kind = match status {
        StatusCode::UNAUTHORIZED => FailureKind::Unauthorized,
        StatusCode::FORBIDDEN => FailureKind::Forbidden,
        StatusCode::CONFLICT => FailureKind::Conflict,
        _ => FailureKind::Invalid,
    };
    let value: Value = serde_json::from_slice(&response.body).map_err(|_| Failure {
        kind,
        message:
            "The host did not return readable JSON. Check the address and proxy configuration."
                .into(),
        delivery,
    })?;
    if !status.is_success() {
        let message = value.get("error").and_then(Value::as_str).map_or_else(
            || format!("The host rejected this request ({}).", status.as_u16()),
            str::to_owned,
        );
        return Err(Failure {
            kind,
            message,
            delivery,
        });
    }
    serde_json::from_value(value).map_err(|_| Failure {
        delivery,
        ..incompatible()
    })
}

pub async fn pair_desktop(
    transport: &impl Transport,
    pairing: &Pairing,
    name: &str,
    development: bool,
) -> ClientResult<MobilePairResult> {
    if origin_of(&pairing.origin, development).ok().as_ref() != Some(&pairing.origin) {
        return Err(Failure::invalid(
            "Review the trusted host address before pairing.",
        ));
    }
    let result: MobilePairResult = request(
        transport,
        WireRequest {
            url: Url::parse(&format!("{}/api/mobile/pair", pairing.origin))
                .map_err(|_| incompatible())?,
            method: Method::POST,
            token: None,
            body: Some(
                serde_json::to_vec(&json!({"name":name,"secret":pairing.secret}))
                    .map_err(|_| incompatible())?,
            ),
            content_type: Some("application/json"),
            deadline: REQUEST_TIMEOUT,
            max_bytes: RESPONSE_BYTES,
            pin: pairing.pin.map(|pin| PinnedHost {
                pin,
                addresses: pairing.addresses.clone(),
                peer: pairing.peer.clone(),
            }),
        },
    )
    .await?;
    if result.token.is_empty() || !valid_device(&result.device) {
        return Err(incompatible());
    }
    Ok(result)
}

/// Bind the reply to the reviewed origin, pin and relay route. A response
/// cannot substitute a different host for the address the user approved.
pub fn paired_host(pairing: &Pairing, result: MobilePairResult) -> ClientResult<Host> {
    Ok(Host {
        id: result.device.id,
        name: pairing.origin.clone(),
        origin: pairing.origin.clone(),
        authority: Authority::Desktop,
        token: result.token,
        expires_at_ms: Some(result.device.expires_at_ms),
        pin: pairing.pin.map(|pin| pin.to_string()),
        addresses: pairing.addresses.clone(),
        peer: pairing.paired_peer(result.relay_token)?,
    })
}

fn valid_device(device: &MobileDevice) -> bool {
    !device.id.is_nil() && device.expires_at_ms >= 0 && device.last_seen_ms.is_none_or(|ms| ms >= 0)
}

pub struct HostClient<T> {
    host: Host,
    transport: T,
}
impl<T: Transport> HostClient<T> {
    pub fn new(host: Host, transport: T, development: bool) -> ClientResult<Self> {
        host.validate(development)?;
        Ok(Self { host, transport })
    }
    pub fn host(&self) -> &Host {
        &self.host
    }
    fn wire(&self, path: &str, method: Method) -> ClientResult<WireRequest> {
        Ok(WireRequest {
            url: self.host.request_url(path)?,
            method,
            token: Some(self.host.token.clone()),
            body: None,
            content_type: None,
            max_bytes: match self.host.authority {
                Authority::Desktop => RESPONSE_BYTES,
                Authority::Tasks => TASK_RESPONSE_BYTES,
            },
            deadline: REQUEST_TIMEOUT,
            pin: self.host.pinned(),
        })
    }
    async fn get<R: DeserializeOwned>(&self, path: &str) -> ClientResult<R> {
        request(&self.transport, self.wire(path, Method::GET)?).await
    }
    async fn post<R: DeserializeOwned>(
        &self,
        path: &str,
        data: &impl Serialize,
    ) -> ClientResult<R> {
        let mut wire = self.wire(path, Method::POST)?;
        wire.content_type = Some("application/json");
        wire.body = Some(serde_json::to_vec(data).map_err(|_| incompatible())?);
        request(&self.transport, wire).await
    }
    pub async fn session(&self) -> ClientResult<MobileSessionInfo> {
        let session: MobileSessionInfo = self.get("/api/mobile/session").await?;
        if !valid_device(&session.device) {
            return Err(incompatible());
        }
        if session.device.id != self.host.id {
            return Err(Failure::new(
                FailureKind::Conflict,
                "The computer returned a session for a different paired device.",
            ));
        }
        Ok(session)
    }
    pub async fn models(
        &self,
        thread: Option<&str>,
        project: Option<Uuid>,
    ) -> ClientResult<Vec<bruhs_models::runtime_models::ModelChoice>> {
        let path = match (thread, project) {
            (Some(id), None) => query("models", &[("thread_id", id)]),
            (None, Some(id)) => query("models", &[("project_id", &id.to_string())]),
            (None, None) => "/api/mobile/models".into(),
            _ => return Err(incompatible()),
        };
        match self.get(&path).await? {
            MobileReadReply::Models(rows) => Ok(rows),
            _ => Err(incompatible()),
        }
    }
    pub async fn projects(&self) -> ClientResult<Vec<MobileProject>> {
        match self.get("/api/mobile/projects").await? {
            MobileReadReply::Projects(rows) => Ok(rows),
            _ => Err(incompatible()),
        }
    }
    pub async fn history(
        &self,
        selection: &MobileUsageQuery,
    ) -> ClientResult<Box<MobileUsageHistory>> {
        let days = selection.days.to_string();
        let providers = selection.providers.to_string();
        let mut params = vec![("days", days.as_str()), ("providers", providers.as_str())];
        let names;
        if let Some(environments) = &selection.environments {
            names = serde_json::to_string(environments).map_err(|_| incompatible())?;
            params.push(("environments", names.as_str()));
        }
        let url = query("history", &params);
        match self.get(&url).await? {
            MobileReadReply::History(report)
                if report
                    .series
                    .iter()
                    .all(|s| s.points.len() == report.labels.len()) =>
            {
                Ok(report)
            }
            _ => Err(incompatible()),
        }
    }
    pub async fn limits(&self, environment: Option<&str>) -> ClientResult<MobileLimits> {
        match self
            .get(&query(
                "limits",
                &[("environment", environment.unwrap_or_default())],
            ))
            .await?
        {
            MobileReadReply::Limits(data)
                if data
                    .rows
                    .iter()
                    .all(|r| r.used_percent <= 100 && r.pool_left <= 100) =>
            {
                Ok(data)
            }
            _ => Err(incompatible()),
        }
    }
    pub async fn threads(&self, offset: usize) -> ClientResult<MobileThreadPage> {
        match self
            .get(&query("threads", &[("offset", &offset.to_string())]))
            .await?
        {
            MobileReadReply::Threads(v) => Ok(v),
            _ => Err(incompatible()),
        }
    }
    pub async fn thread_catalog(&self) -> ClientResult<Vec<MobileThread>> {
        let mut threads = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut offset = 0usize;
        loop {
            let page = self.threads(offset).await?;
            let count = page.threads.len();
            threads.extend(
                page.threads
                    .into_iter()
                    .filter(|t| seen.insert(t.id.clone())),
            );
            let Some(next) = page.next_offset else {
                return Ok(threads);
            };
            if count == 0 || offset.checked_add(count) != Some(next) {
                return Err(incompatible());
            }
            offset = next;
        }
    }
    pub async fn thread(
        &self,
        id: &str,
        before: Option<usize>,
    ) -> ClientResult<MobileThreadSnapshot> {
        let before = before.map(|n| n.to_string());
        let mut params = vec![("thread_id", id)];
        if let Some(n) = before.as_deref() {
            params.push(("before", n))
        }
        match self.get(&query("thread", &params)).await? {
            MobileReadReply::Thread(v) if v.thread.id == id => Ok(*v),
            MobileReadReply::Thread(_) => Err(Failure::new(
                FailureKind::Conflict,
                "The computer returned a different conversation than requested.",
            )),
            _ => Err(incompatible()),
        }
    }
    pub async fn linked_draft(&self, id: Uuid) -> ClientResult<MobileLinkedDraft> {
        match self
            .get(&query("linked-draft", &[("link_id", &id.to_string())]))
            .await?
        {
            MobileReadReply::LinkedDraft(v) if v.link_id == id => Ok(v),
            MobileReadReply::LinkedDraft(_) => Err(Failure::new(
                FailureKind::Conflict,
                "The computer returned a different linked draft.",
            )),
            _ => Err(incompatible()),
        }
    }
    pub async fn text(
        &self,
        thread: &str,
        offset: usize,
        revision: Option<&str>,
        page: TextSource<'_>,
    ) -> ClientResult<MobileTextPage> {
        let offset_string = offset.to_string();
        let mut params = vec![("thread_id", thread), ("offset", offset_string.as_str())];
        if let Some(rev) = revision {
            params.push(("revision", rev));
        }
        let number;
        let route = match page {
            TextSource::Diff => "diff",
            TextSource::Message { index, reference } => {
                number = index.to_string();
                params.extend([("index", &number[..]), ("reference", reference)]);
                "message"
            }
            TextSource::QuestionLink { link, review } => {
                number = review.turn_generation.to_string();
                params.extend([
                    ("link", link),
                    ("request_id", &review.request_id),
                    ("review_hash", &review.review_hash),
                    ("turn_generation", &number),
                ]);
                "question-link"
            }
        };
        match self.get(&query(route, &params)).await? {
            MobileReadReply::Text(v)
                if v.offset == offset && revision.is_none_or(|r| r == v.revision) =>
            {
                Ok(v)
            }
            _ => Err(incompatible()),
        }
    }
    pub async fn command(&self, command: &MobileCommand) -> ClientResult<MobileCommandReceipt> {
        let receipt: MobileCommandReceipt = self.post("/api/mobile/command", command).await?;
        if receipt.id != command.id || receipt.sequence != command.sequence {
            return Err(Failure {
                delivery: Some(Delivery::Uncertain),
                ..incompatible()
            });
        }
        Ok(receipt)
    }
    pub async fn question_file(
        &self,
        thread: &str,
        review: &MobileQuestion,
        position: usize,
        id: Uuid,
        file: Option<(String, Vec<u8>)>,
    ) -> ClientResult<()> {
        let generation = review.turn_generation.to_string();
        let position = position.to_string();
        let id = id.to_string();
        let mut params = vec![
            ("thread_id", thread),
            ("request_id", &review.request_id),
            ("review_hash", &review.review_hash),
            ("turn_generation", &generation),
            ("question", &position),
            ("upload_id", &id),
        ];
        if let Some((name, _)) = &file {
            params.push(("name", name));
        }
        let mut r = self.wire(
            &query("question-file", &params),
            if file.is_some() {
                Method::POST
            } else {
                Method::DELETE
            },
        )?;
        if let Some((_, bytes)) = file {
            r.deadline = UPLOAD_TIMEOUT;
            r.content_type = Some("application/octet-stream");
            r.body = Some(bytes);
        }
        let value: Value = request(&self.transport, r).await?;
        confirmed(&value, "ok")
    }
    pub async fn disconnect(&self) -> ClientResult<()> {
        confirmed(
            &self.post("/api/mobile/disconnect", &json!({})).await?,
            "disconnected",
        )
    }
    pub async fn tasks(&self) -> ClientResult<crate::tasks::TaskSnapshot> {
        self.get("/api/tasks").await
    }
    pub async fn task_command(
        &self,
        data: &CoordinationCommand,
    ) -> ClientResult<crate::tasks::TaskSnapshot> {
        self.post("/api/commands", data).await
    }
    pub async fn proposal(&self, text: &str) -> ClientResult<GuestProposal> {
        self.post("/api/proposals", &json!({"text":text})).await
    }
}
fn confirmed(value: &Value, key: &str) -> ClientResult<()> {
    if value.get(key) == Some(&Value::Bool(true)) {
        Ok(())
    } else {
        Err(Failure {
            delivery: Some(Delivery::Uncertain),
            ..incompatible()
        })
    }
}
pub enum TextSource<'a> {
    Diff,
    Message {
        index: usize,
        reference: &'a str,
    },
    QuestionLink {
        link: &'a str,
        review: &'a MobileQuestion,
    },
}

pub use bruhs_sync::Error as FeedError;
impl HostClient<HttpsTransport> {
    pub async fn follow_thread(
        &self,
        snapshot: MobileThreadSnapshot,
        tx: tokio::sync::mpsc::Sender<Result<MobileThreadSnapshot, FeedError>>,
    ) {
        let id = &snapshot.thread.id;
        let path = query("thread/events", &[("thread_id", id)]);
        let view = bruhs_sync::View::encode(&snapshot, RESPONSE_BYTES).unwrap_or_default();
        let path = path.as_str();
        bruhs_sync::follow(
            |cursor| async move {
                let wire = self.wire(path, Method::GET)?;
                self.transport.response(wire, Some(&cursor)).await
            },
            view,
            RESPONSE_BYTES,
            |s: &MobileThreadSnapshot| s.thread.id == *id,
            tx,
        )
        .await;
    }
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
pub enum TerminalDisplay {
    Observer(String),
    Controller(MobileConsole),
}

impl HostClient<HttpsTransport> {
    pub async fn watch_terminal(
        &self,
        control: bool,
        tx: tokio::sync::mpsc::Sender<Result<Option<TerminalDisplay>, FeedError>>,
    ) {
        let path = if control {
            "/api/mobile/console/events"
        } else {
            "/api/mobile/terminal/events"
        };
        let Ok(wire) = self.wire(path, Method::GET) else {
            return;
        };
        bruhs_sync::receive_response(
            self.transport.response(wire, None),
            bruhs_sync::View::default(),
            RESPONSE_BYTES,
            |screen: &Option<TerminalDisplay>| {
                screen
                    .as_ref()
                    .is_none_or(|v| matches!(v, TerminalDisplay::Controller(_)) == control)
            },
            tx,
        )
        .await;
    }
}

impl HostClient<HttpsTransport> {
    pub async fn follow_terminal(
        &self,
        tx: tokio::sync::mpsc::Sender<Result<Option<String>, FeedError>>,
    ) {
        let Ok(wire) = self.wire("/api/mobile/terminal/events", Method::GET) else {
            return;
        };
        let response = self.transport.response(wire, None);
        bruhs_sync::receive_response(
            response,
            bruhs_sync::View::default(),
            RESPONSE_BYTES,
            |_| true,
            tx,
        )
        .await;
    }
}
