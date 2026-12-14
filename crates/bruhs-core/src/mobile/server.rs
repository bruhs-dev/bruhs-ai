//! Isolated HTTPS surface. Never mounts companion-server routes or trusts proxy identity.
mod io;
mod live;
#[cfg(test)]
mod tests;
use super::{
    authority::*, MobileBroker, MobileError, MobilePending, MobileQuestionFile, MobileResult,
    REQUEST_TIMEOUT,
};
use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Router,
};
use bruhs_models::mobile::*;
use bruhs_models::{api::QuestionUpload, logic::attachments::MAX_FILE_BYTES};
use futures_util::stream;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    collections::BTreeMap, convert::Infallible, net::SocketAddr, path::PathBuf, sync::Arc,
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, Semaphore},
    task::{JoinHandle, JoinSet},
};
use tokio_rustls::{rustls, TlsAcceptor};
use tower::ServiceExt;
use url::Url;

pub enum MobileTransport {
    /// Only a loopback bind is accepted; an existing trusted HTTPS proxy owns TLS.
    HttpsProxy,
    DirectTls {
        certificate: PathBuf,
        private_key: PathBuf,
    },
    /// Bruhs Connect: TLS 1.3 with the desktop's raw public key (RFC 7250).
    /// Phones pin its hash from the pairing link, so no certificate authority is involved.
    Pinned(super::MobileIdentity),
}
pub struct MobileHostConfig {
    pub bind: SocketAddr,
    pub origin: Url,
    pub transport: MobileTransport,
}
pub struct MobileHost {
    authority: MobileAuthority,
    origin: Url,
    pin: Option<HostPin>,
    address: SocketAddr,
    worker: JoinHandle<()>,
    peer: Option<Box<PeerHost>>,
}
struct PeerHost {
    route: bruhs_connect::Route,
    worker: JoinHandle<()>,
}
#[derive(Clone)]
struct HttpState {
    relay_token: Option<Arc<zeroize::Zeroizing<String>>>,
    authority: MobileAuthority,
    broker: MobileBroker,
    origin: String,
    host: String,
    proxy_host: Option<String>,
    question_files: Arc<Semaphore>,
}
// A paired phone reconnects to the same port. Allow a brief handoff on
// restart, but never change the requested port or mask other bind errors.
async fn bind_listener(address: SocketAddr) -> std::io::Result<TcpListener> {
    let mut result = TcpListener::bind(address).await;
    for delay in [10, 20, 40, 80, 160] {
        if address.port() == 0
            || !matches!(&result, Err(error) if error.kind() == std::io::ErrorKind::AddrInUse)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(delay)).await;
        result = TcpListener::bind(address).await;
    }
    result
}

impl MobileHost {
    pub async fn start(
        config: MobileHostConfig,
        authority: MobileAuthority,
    ) -> MobileResult<(Self, mpsc::Receiver<MobilePending>)> {
        let port = if matches!(config.transport, MobileTransport::Pinned(_)) {
            std::env::var("BRUHS_CONNECT_UDP_PORT")
                .ok()
                .map(|s| {
                    s.parse::<std::num::NonZeroU16>()
                        .map(std::num::NonZeroU16::get)
                        .map_err(|_| config_error())
                })
                .transpose()?
        } else {
            None
        };
        Self::start_with_peer(config, authority, port, None).await
    }
    pub async fn start_remote(
        config: MobileHostConfig,
        authority: MobileAuthority,
        token: String,
    ) -> MobileResult<(Self, mpsc::Receiver<MobilePending>)> {
        if !matches!(config.transport, MobileTransport::Pinned(_)) {
            return Err(MobileError::Forbidden);
        }
        Self::start_with_peer(
            config,
            authority,
            Some(0),
            Some(Arc::new(zeroize::Zeroizing::new(token))),
        )
        .await
    }
    async fn start_with_peer(
        config: MobileHostConfig,
        authority: MobileAuthority,
        port: Option<u16>,
        relay_token: Option<Arc<zeroize::Zeroizing<String>>>,
    ) -> MobileResult<(Self, mpsc::Receiver<MobilePending>)> {
        validate_config(&config)?;
        authority.healthy()?;
        let tls = match &config.transport {
            MobileTransport::HttpsProxy => None,
            MobileTransport::DirectTls {
                certificate,
                private_key,
            } => {
                let cert = certificate.clone();
                let key = private_key.clone();
                Some(
                    tokio::task::spawn_blocking(move || load_tls(&cert, &key))
                        .await
                        .map_err(|_| config_error())??,
                )
            }
            MobileTransport::Pinned(identity) => {
                Some(TlsAcceptor::from(Arc::new(identity.server_config()?)))
            }
        };
        let pin = match &config.transport {
            MobileTransport::Pinned(identity) => Some(identity.pin()),
            _ => None,
        };
        let listener = match bind_listener(config.bind).await {
            // A dual-stack `[::]` bind needs IPv6; without it, listen on IPv4 alone.
            Err(_) if config.bind.ip() == std::net::Ipv6Addr::UNSPECIFIED => {
                bind_listener(SocketAddr::from((
                    std::net::Ipv4Addr::UNSPECIFIED,
                    config.bind.port(),
                )))
                .await
            }
            result => result,
        }
        .map_err(|_| {
            MobileError::Invalid(
                "The mobile address cannot be opened. Check its interface and port.".into(),
            )
        })?;
        let address = listener.local_addr().map_err(|_| config_error())?;
        let mut origin = config.origin;
        if origin.port() == Some(0) {
            origin
                .set_port(Some(address.port()))
                .map_err(|()| config_error())?;
        }
        let (broker, requests) = MobileBroker::new();
        let router = {
            let state = HttpState {
                relay_token: relay_token.clone(),
                authority: authority.clone(),
                broker,
                host: authority_host(&origin),
                origin: origin.origin().ascii_serialization(),
                proxy_host: matches!(config.transport, MobileTransport::HttpsProxy)
                    .then(|| address.to_string()),
                question_files: Arc::new(Semaphore::new(1)),
            };
            Router::new().fallback(dispatch).with_state(state)
        };
        let peer = match (&config.transport, port, tls.clone()) {
            (MobileTransport::Pinned(identity), Some(port), Some(acceptor)) => {
                let ip = if address.ip().is_unspecified() {
                    std::net::Ipv4Addr::UNSPECIFIED.into()
                } else {
                    address.ip()
                };
                let endpoint = SocketAddr::new(ip, port);
                let peer = if let Some(token) = &relay_token {
                    bruhs_connect::Listener::bind_remote(endpoint,identity.peer_key(),token).await
                        .map_err(|_|MobileError::Invalid("Could not sign in to relay.bruhs.ai. Check the relay token and network, or choose Same network.".into()))?
                } else {
                    bruhs_connect::Listener::bind(endpoint, identity.peer_key())
                        .await
                        .map_err(|_| {
                            MobileError::Invalid(
                                "Check the Bruhs Connect UDP port and relay settings.".into(),
                            )
                        })?
                };
                Some(Box::new(PeerHost {
                    route: peer.route.clone(),
                    worker: tokio::spawn(serve_peer(peer, router.clone(), acceptor)),
                }))
            }
            _ => None,
        };
        let worker = tokio::spawn(serve(listener, router, tls));
        Ok((
            Self {
                authority,
                origin,
                pin,
                address,
                worker,
                peer,
            },
            requests,
        ))
    }
    pub fn authority(&self) -> MobileAuthority {
        self.authority.clone()
    }
    pub fn origin(&self) -> &Url {
        &self.origin
    }
    /// The key phones pin, when this host serves Bruhs Connect.
    pub fn pin(&self) -> Option<HostPin> {
        self.pin
    }
    /// Starts a one-use pairing whose link carries this host's pin, if it has one.
    pub fn begin_pairing(
        &self,
        scopes: MobileScopes,
        lifetime: Duration,
    ) -> MobileResult<MobilePairingOffer> {
        let addresses = if self.pin.is_some() && self.address.ip().is_unspecified() {
            super::identity::network_addresses()
        } else {
            Vec::new()
        };
        let mut offer = self.authority.begin_pairing_with(
            &self.origin,
            scopes,
            lifetime,
            self.pin.as_ref(),
            &addresses,
        )?;
        if let Some(peer) = &self.peer {
            offer.url.push_str(&format!("&peer={}", peer.route));
        }
        Ok(offer)
    }
    pub fn address(&self) -> SocketAddr {
        self.address
    }
    pub fn stop_now(&self) {
        self.authority.disable();
        self.worker.abort();
        if let Some(peer) = &self.peer {
            peer.worker.abort();
        }
    }
    pub async fn shutdown(mut self) {
        self.stop_now();
        // Aborting schedules cancellation. Wait for the listener to drop before a restart.
        let _ = (&mut self.worker).await;
        if let Some(peer) = self.peer.take() {
            let _ = peer.worker.await;
        }
        self.authority.release().await;
    }
}
impl Drop for MobileHost {
    fn drop(&mut self) {
        self.stop_now();
    }
}
fn validate_config(config: &MobileHostConfig) -> MobileResult<()> {
    let u = &config.origin;
    if u.scheme() != "https"
        || u.host_str().is_none()
        || u.path() != "/"
        || u.query().is_some()
        || u.fragment().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err(MobileError::Invalid(
            "Enter the trusted HTTPS origin, without a path, credentials, query or fragment."
                .into(),
        ));
    }
    if matches!(config.transport, MobileTransport::HttpsProxy) && !config.bind.ip().is_loopback() {
        return Err(MobileError::Invalid("HTTPS proxy mode must bind to a loopback address. Use direct TLS to bind a network interface.".into()));
    }
    Ok(())
}
fn config_error() -> MobileError {
    MobileError::Invalid("The TLS certificate or key could not be loaded. Supply PEM files for a certificate your phone trusts.".into())
}
fn load_tls(cert: &std::path::Path, key: &std::path::Path) -> MobileResult<TlsAcceptor> {
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
    use std::io::Read;
    fn bounded(path: &std::path::Path) -> MobileResult<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = options.open(path).map_err(|_| config_error())?;
        if !file.metadata().map_err(|_| config_error())?.is_file() {
            return Err(config_error());
        }
        file.take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| config_error())?;
        if bytes.len() > 1024 * 1024 {
            return Err(config_error());
        }
        Ok(bytes)
    }
    let certificate = bounded(cert)?;
    let private_key = zeroize::Zeroizing::new(bounded(key)?);
    let certificates = CertificateDer::pem_slice_iter(&certificate)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| config_error())?;
    let key = PrivateKeyDer::from_pem_slice(&private_key).map_err(|_| config_error())?;
    let server = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| config_error())?
    .with_no_client_auth()
    .with_single_cert(certificates, key)
    .map_err(|_| config_error())?;
    Ok(TlsAcceptor::from(Arc::new(server)))
}
fn authority_host(origin: &Url) -> String {
    let mut host = origin[url::Position::BeforeHost..url::Position::AfterPort].to_owned();
    if origin.port() == Some(443) {
        host = origin[url::Position::BeforeHost..url::Position::AfterHost].to_owned();
    }
    host
}
async fn serve(listener: TcpListener, router: Router, tls: Option<TlsAcceptor>) {
    // One stream and one RPC per maximum device, plus the native broker's backlog.
    let connections = Arc::new(Semaphore::new(PAGE_SIZE * 2 + super::BROKER_CAPACITY));
    let handshakes = Arc::new(Semaphore::new(super::BROKER_CAPACITY));
    let mut tasks = JoinSet::new();
    loop {
        let permit = match connections.clone().acquire_owned().await {
            Ok(p) => p,
            Err(_) => break,
        };
        let Ok((socket, _)) = listener.accept().await else {
            break;
        };
        let _ = socket.set_nodelay(true);
        let app = router.clone();
        let tls = tls.clone();
        let gate = handshakes.clone();
        tasks.spawn(async move {
            let _permit = permit;
            let socket = io::IdleIo::new(socket);
            if let Some(tls) = tls {
                let handshake = async {
                    let _slot = gate.acquire_owned().await.ok()?;
                    tls.accept(socket).await.ok()
                };
                if let Ok(Some(socket)) = tokio::time::timeout(REQUEST_TIMEOUT, handshake).await {
                    serve_connection(socket, app).await;
                }
            } else {
                serve_connection(socket, app).await;
            }
        });
        while tasks.try_join_next().is_some() {}
    }
}
async fn serve_peer(mut peer: bruhs_connect::Listener, router: Router, tls: TlsAcceptor) {
    let mut tasks = JoinSet::new();
    while let Some(channel) = peer.accept().await {
        while tasks.try_join_next().is_some() {}
        if tasks.len() >= PAGE_SIZE * 2 + super::BROKER_CAPACITY {
            continue;
        }
        let (tls, app) = (tls.clone(), router.clone());
        tasks.spawn(async move {
            if let Ok(Ok(socket)) =
                tokio::time::timeout(REQUEST_TIMEOUT, tls.accept(io::IdleIo::new(channel))).await
            {
                serve_connection(socket, app).await;
            }
        });
    }
}
async fn serve_connection<T>(socket: T, app: Router)
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let service = hyper::service::service_fn(move |request| {
        let app = app.clone();
        async move { app.oneshot(request.map(Body::new)).await }
    });
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(REQUEST_TIMEOUT)
        .max_buf_size(REQUEST_BYTES)
        .keep_alive(false)
        .serve_connection(TokioIo::new(socket), service)
        .await;
}
async fn dispatch(State(state): State<HttpState>, request: Request) -> Response {
    let mut response = match handle(&state, request).await {
        Ok(reply) => reply,
        Err(error) => error_response(error),
    };
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("content-security-policy", HeaderValue::from_static("default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"));
    response
}
fn one_header<'a>(headers: &'a HeaderMap, name: &str) -> MobileResult<Option<&'a str>> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(MobileError::Unauthorized);
    }
    first
        .map(|value| value.to_str().map_err(|_| MobileError::Unauthorized))
        .transpose()
}
fn check_origin(state: &HttpState, request: &Request) -> MobileResult<()> {
    let host = one_header(request.headers(), "host")?.ok_or(MobileError::Unauthorized)?;
    if host != state.host && state.proxy_host.as_deref() != Some(host) {
        return Err(MobileError::Unauthorized);
    }
    if let Some(origin) = one_header(request.headers(), "origin")? {
        if origin != state.origin {
            return Err(MobileError::Unauthorized);
        }
    }
    // Never interpret ambiguous Authorization, even on a public bootstrap route.
    one_header(request.headers(), "authorization")?;
    if request.uri().to_string().len() > REQUEST_BYTES {
        return Err(MobileError::Invalid("The request URL is too long.".into()));
    }
    Ok(())
}
fn lease(state: &HttpState, request: &Request) -> MobileResult<MobileLease> {
    let token = one_header(request.headers(), "authorization")?
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(MobileError::Unauthorized)?;
    state.authority.authenticate(token)
}
fn json<T: serde::Serialize>(value: &T) -> MobileResult<Response> {
    let bytes = serde_json::to_vec(value).map_err(|_| MobileError::Unavailable)?;
    if bytes.len() > RESPONSE_BYTES {
        return Err(MobileError::Invalid(
            "This response is too large. Read it on the laptop.".into(),
        ));
    }
    Ok(([(header::CONTENT_TYPE, "application/json")], bytes).into_response())
}
fn error_response(error: MobileError) -> Response {
    let status = match error {
        MobileError::Unauthorized | MobileError::Disabled => StatusCode::UNAUTHORIZED,
        MobileError::Forbidden => StatusCode::FORBIDDEN,
        MobileError::Conflict(_) => StatusCode::CONFLICT,
        MobileError::Invalid(_) => StatusCode::BAD_REQUEST,
        MobileError::Storage | MobileError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        axum::Json(serde_json::json!({"error": error.to_string()})),
    )
        .into_response()
}
async fn body<T: serde::de::DeserializeOwned>(request: Request) -> MobileResult<T> {
    if one_header(request.headers(), "content-type")?
        .is_none_or(|s| !s.eq_ignore_ascii_case("application/json"))
    {
        return Err(MobileError::Invalid(
            "Use an application/json request.".into(),
        ));
    }
    let bytes = tokio::time::timeout(
        REQUEST_TIMEOUT,
        to_bytes(request.into_body(), REQUEST_BYTES),
    )
    .await
    .map_err(|_| MobileError::Unavailable)?
    .map_err(|_| MobileError::Invalid("The request body exceeds 64 KiB.".into()))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| MobileError::Invalid("The mobile request is malformed.".into()))
}
fn query(request: &Request, allowed: &[&str]) -> MobileResult<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(request.uri().query().unwrap_or("").as_bytes())
    {
        if !allowed.contains(&key.as_ref())
            || result
                .insert(key.into_owned(), value.into_owned())
                .is_some()
        {
            return Err(MobileError::Invalid(
                "Unknown or repeated mobile query field.".into(),
            ));
        }
    }
    Ok(result)
}
fn valid_environment(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
}

fn history_query(request: &Request) -> MobileResult<MobileUsageQuery> {
    use bruhs_models::agent_extensions::ALL_USAGE_PROVIDERS;
    let q = query(request, &["days", "providers", "environments"])?;
    let days = number(&q, "days")?.unwrap_or(30);
    let providers = number(&q, "providers")?.unwrap_or(usize::from(ALL_USAGE_PROVIDERS));
    let (Ok(days @ (0 | 7 | 30 | 90)), Ok(providers @ 1..=ALL_USAGE_PROVIDERS)) =
        (u16::try_from(days), u8::try_from(providers))
    else {
        return Err(MobileError::Invalid(
            "Choose a valid usage period and provider.".into(),
        ));
    };
    let environments = q
        .get("environments")
        .map(|value| {
            serde_json::from_str::<Vec<String>>(value)
                .ok()
                .filter(|names| {
                    !names.is_empty()
                        && names.len() <= 64
                        && names.iter().all(|name| valid_environment(name))
                })
                .ok_or_else(|| MobileError::Invalid("Invalid usage environments.".into()))
        })
        .transpose()?;
    Ok(MobileUsageQuery {
        days,
        providers,
        environments,
    })
}

fn number(q: &BTreeMap<String, String>, key: &str) -> MobileResult<Option<usize>> {
    q.get(key)
        .map(|s| {
            s.parse()
                .map_err(|_| MobileError::Invalid(format!("Invalid {key}.")))
        })
        .transpose()
}
fn required(q: &BTreeMap<String, String>, key: &str) -> MobileResult<String> {
    q.get(key)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .cloned()
        .ok_or_else(|| MobileError::Invalid(format!("Missing or invalid {key}.")))
}

async fn question_file(
    state: &HttpState,
    lease: MobileLease,
    request: Request,
) -> MobileResult<Response> {
    lease.check(MobileScope::Prompt)?;
    let q = query(
        &request,
        &[
            "thread_id",
            "request_id",
            "turn_generation",
            "review_hash",
            "question",
            "upload_id",
            "name",
        ],
    )?;
    let review_hash = required(&q, "review_hash")?;
    if review_hash.len() != 64 || !review_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(MobileError::Invalid("Invalid question review.".into()));
    }
    let upload = QuestionUpload {
        thread_id: required(&q, "thread_id")?
            .as_str()
            .try_into()
            .map_err(|_| MobileError::Invalid("Invalid conversation.".into()))?,
        request_id: required(&q, "request_id")?,
        question: number(&q, "question")?
            .ok_or_else(|| MobileError::Invalid("Missing question position.".into()))?,
        upload_id: required(&q, "upload_id")?
            .parse()
            .map_err(|_| MobileError::Invalid("Invalid file identifier.".into()))?,
        name: q.get("name").cloned().unwrap_or_default(),
    };
    let turn_generation = required(&q, "turn_generation")?
        .parse()
        .map_err(|_| MobileError::Invalid("Invalid question turn.".into()))?;
    // One buffered file at a time, independently of the JSON command budget.
    let intake = state
        .question_files
        .clone()
        .try_acquire_owned()
        .map_err(|_| MobileError::Unavailable)?;
    let bytes = if request.method() == Method::POST {
        if upload.name.trim().is_empty()
            || one_header(request.headers(), "content-type")? != Some("application/octet-stream")
        {
            return Err(MobileError::Invalid(
                "Provide a named file as application/octet-stream.".into(),
            ));
        }
        Some(
            tokio::time::timeout(
                Duration::from_secs(180),
                to_bytes(
                    request.into_body(),
                    usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX),
                ),
            )
            .await
            .map_err(|_| MobileError::Unavailable)?
            .map_err(|_| {
                MobileError::Invalid("The file could not be read within the 50 MiB limit.".into())
            })?,
        )
    } else {
        None
    };
    state
        .broker
        .question_file(
            lease,
            MobileQuestionFile {
                upload,
                turn_generation,
                review_hash,
                bytes,
                _intake: intake,
            },
        )
        .await?;
    json(&serde_json::json!({ "ok": true }))
}

async fn handle(state: &HttpState, request: Request) -> MobileResult<Response> {
    check_origin(state, &request)?;
    let path = request.uri().path();
    if request.method() == Method::GET {
        match path {
            "/" => {
                return Ok((
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    include_str!("web/index.html"),
                )
                    .into_response())
            }
            "/mobile.js" => {
                return Ok((
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("web/mobile.js"),
                )
                    .into_response())
            }
            "/mobile.css" => {
                return Ok((
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("web/mobile.css"),
                )
                    .into_response())
            }
            _ => {}
        }
    }
    if path == "/api/mobile/pair" && request.method() == Method::POST {
        let mut issued = state.authority.pair(body(request).await?).await?;
        issued.relay_token = state
            .relay_token
            .as_deref()
            .map(|token| token.as_str().to_owned());
        return json(&issued);
    }
    let lease = lease(state, &request)?;
    match (request.method(), path) {
        (&Method::POST | &Method::DELETE, "/api/mobile/question-file") => {
            question_file(state, lease, request).await
        }
        (&Method::GET, "/api/mobile/session") => json(&state.authority.session(&lease)?),
        (&Method::GET, "/api/mobile/events") => {
            lease.check(MobileScope::Read)?;
            Ok(events(lease))
        }
        (&Method::POST, "/api/mobile/disconnect") => {
            state.authority.disconnect(&lease).await?;
            json(&serde_json::json!({"disconnected":true}))
        }
        (&Method::POST, "/api/mobile/command") => {
            json(&state.broker.command(lease, body(request).await?).await?)
        }
        (&Method::GET, "/api/mobile/linked-draft") => {
            let q = query(&request, &["link_id"])?;
            let link_id = required(&q, "link_id")?.parse().map_err(|_| {
                MobileError::Invalid("Use an existing linked draft identifier.".into())
            })?;
            json(
                &state
                    .broker
                    .read(lease, MobileRead::LinkedDraft { link_id })
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/models") => {
            let q = query(&request, &["thread_id", "project_id"])?;
            let thread_id = q
                .get("thread_id")
                .map(|_| required(&q, "thread_id"))
                .transpose()?;
            let project_id = q
                .get("project_id")
                .map(|raw| {
                    raw.parse()
                        .map_err(|_| MobileError::Invalid("Invalid project.".into()))
                })
                .transpose()?;
            if thread_id.is_some() && project_id.is_some() {
                return Err(MobileError::Invalid("Choose a thread or a project.".into()));
            }
            json(
                &state
                    .broker
                    .read(
                        lease,
                        MobileRead::Models {
                            thread_id,
                            project_id,
                        },
                    )
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/projects") => {
            json(&state.broker.read(lease, MobileRead::Projects).await?)
        }
        (&Method::GET, "/api/mobile/limits") => {
            let q = query(&request, &["environment"])?;
            let environment = q
                .get("environment")
                .filter(|name| !name.is_empty())
                .cloned();
            if environment
                .as_ref()
                .is_some_and(|name| !valid_environment(name))
            {
                return Err(MobileError::Invalid("Invalid usage environment.".into()));
            }
            json(
                &state
                    .broker
                    .read(lease, MobileRead::Limits { environment })
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/history") => {
            let selection = history_query(&request)?;
            json(
                &state
                    .broker
                    .read(lease, MobileRead::History(selection))
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/threads") => {
            let q = query(&request, &["offset"])?;
            json(
                &state
                    .broker
                    .read(
                        lease,
                        MobileRead::Threads {
                            offset: number(&q, "offset")?.unwrap_or(0),
                        },
                    )
                    .await?,
            )
        }
        (
            &Method::GET,
            "/api/mobile/thread/events"
            | "/api/mobile/terminal/events"
            | "/api/mobile/console/events",
        ) => {
            let read = if path == "/api/mobile/console/events" {
                MobileRead::Console
            } else if path == "/api/mobile/terminal/events" {
                MobileRead::Terminal
            } else {
                let q = query(&request, &["thread_id"])?;
                MobileRead::Thread {
                    thread_id: required(&q, "thread_id")?,
                    before: None,
                }
            };
            lease.check(read.scope())?;
            let cursor = request
                .headers()
                .get(bruhs_sync::CURSOR)
                .and_then(|s| s.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            Ok(live::subscribe(state.broker.clone(), lease, read, cursor))
        }
        (&Method::GET, "/api/mobile/thread") => {
            let q = query(&request, &["thread_id", "before"])?;
            json(
                &state
                    .broker
                    .read(
                        lease,
                        MobileRead::Thread {
                            thread_id: required(&q, "thread_id")?,
                            before: number(&q, "before")?,
                        },
                    )
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/message") => {
            let q = query(
                &request,
                &["thread_id", "index", "reference", "offset", "revision"],
            )?;
            json(
                &state
                    .broker
                    .read(
                        lease,
                        MobileRead::Message {
                            thread_id: required(&q, "thread_id")?,
                            index: number(&q, "index")?.ok_or_else(|| {
                                MobileError::Invalid("Missing message index.".into())
                            })?,
                            reference: required(&q, "reference")?,
                            offset: number(&q, "offset")?.unwrap_or(0),
                            revision: q.get("revision").cloned(),
                        },
                    )
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/diff") => {
            let q = query(&request, &["thread_id", "offset", "revision"])?;
            json(
                &state
                    .broker
                    .read(
                        lease,
                        MobileRead::Diff {
                            thread_id: required(&q, "thread_id")?,
                            offset: number(&q, "offset")?.unwrap_or(0),
                            revision: q.get("revision").cloned(),
                        },
                    )
                    .await?,
            )
        }
        (&Method::GET, "/api/mobile/question-link") => {
            let q = query(
                &request,
                &[
                    "thread_id",
                    "request_id",
                    "turn_generation",
                    "review_hash",
                    "link",
                    "offset",
                    "revision",
                ],
            )?;
            let turn_generation = required(&q, "turn_generation")?
                .parse()
                .map_err(|_| MobileError::Invalid("Invalid question turn.".into()))?;
            json(
                &state
                    .broker
                    .read(
                        lease,
                        MobileRead::QuestionLink(MobileQuestionLink {
                            thread_id: required(&q, "thread_id")?,
                            request_id: required(&q, "request_id")?,
                            turn_generation,
                            review_hash: required(&q, "review_hash")?,
                            link: required(&q, "link")?,
                            offset: number(&q, "offset")?.unwrap_or(0),
                            revision: q.get("revision").cloned(),
                        }),
                    )
                    .await?,
            )
        }
        _ => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}
fn events(lease: MobileLease) -> Response {
    let changes = lease.changes();
    let failures = lease.failures();
    let deadline = tokio::time::Instant::now() + lease.remaining().unwrap_or_default();
    let interval = tokio::time::interval(Duration::from_millis(REFRESH_MS));
    let events = stream::unfold(
        (lease, changes, failures, deadline, interval, false),
        |(lease, mut changes, mut failures, deadline, mut interval, closed)| async move {
            if closed {
                return None;
            }
            loop {
                if lease.check(MobileScope::Read).is_err() {
                    return Some((
                        Ok::<_, Infallible>(Event::default().event("revoked").data("{}")),
                        (lease, changes, failures, deadline, interval, true),
                    ));
                }
                tokio::select! {
                    _ = interval.tick() => return Some((Ok(Event::default().event("refresh").data("{}")), (lease, changes, failures, deadline, interval, false))),
                    _ = changes.changed() => {},
                    _ = failures.changed() => {},
                    _ = tokio::time::sleep_until(deadline) => {},
                }
            }
        },
    );
    Sse::new(events)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("awake"),
        )
        .into_response()
}
