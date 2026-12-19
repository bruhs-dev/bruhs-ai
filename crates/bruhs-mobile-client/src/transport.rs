use crate::{ClientResult, Failure, FailureKind};
use bruhs_models::mobile::HostPin;
use reqwest::{Method, StatusCode, Url};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{verify_tls13_signature_with_raw_key, WebPkiSupportedAlgorithms},
    pki_types::{CertificateDer, ServerName, SubjectPublicKeyInfoDer, UnixTime},
    CertificateError, DigitallySignedStruct, Error as TlsError, SignatureScheme,
};
use rustls_platform_verifier::BuilderVerifierExt;
use std::{
    collections::HashMap,
    fmt,
    future::Future,
    sync::{Arc, Mutex},
    time::Duration,
};

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(16);
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(200);
pub const TASK_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

pub struct WireRequest {
    pub url: Url,
    pub method: Method,
    pub token: Option<String>,
    pub body: Option<Vec<u8>>,
    pub content_type: Option<&'static str>,
    pub max_bytes: usize,
    pub deadline: Duration,
    /// Bruhs Connect: trust only the host key with this hash, not the device's trust store.
    pub pin: Option<PinnedHost>,
}
/// A Bruhs Connect host: the key it must present and where it was last seen.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PinnedHost {
    pub peer: Option<bruhs_connect::Route>,
    pub pin: HostPin,
    /// Tried when the host's name does not resolve (multicast DNS is often blocked).
    pub addresses: Vec<std::net::IpAddr>,
}
impl fmt::Debug for WireRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WireRequest")
            .field("method", &self.method)
            .field("token", &"[redacted]")
            .finish_non_exhaustive()
    }
}
pub struct WireResponse {
    pub status: StatusCode,
    pub body: Vec<u8>,
}
pub trait Transport: Send + Sync {
    fn send(&self, request: WireRequest)
        -> impl Future<Output = ClientResult<WireResponse>> + Send;
}
/// Pinned clients kept at once; a phone pairs with a handful of desktops.
const PINNED_CLIENTS: usize = 8;
#[derive(Clone)]
pub struct HttpsTransport {
    dialer: Arc<bruhs_connect::Dialer>,
    trusted: reqwest::Client,
    pinned: Arc<Mutex<HashMap<PinnedHost, reqwest::Client>>>,
}
impl HttpsTransport {
    pub fn new() -> ClientResult<Self> {
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .and_then(|b| b.with_platform_verifier())
        .map_err(|_| {
            Failure::new(
                FailureKind::Network,
                "Could not load device trust settings.",
            )
        })?
        .with_no_client_auth();
        Ok(Self {
            trusted: client(config)?,
            dialer: Arc::default(),
            pinned: Arc::default(),
        })
    }
    pub fn with_relay(profile: &crate::vault::PrivateRelay) -> ClientResult<Self> {
        let mut transport = Self::new()?;
        transport.dialer = Arc::new(profile.dialer()?);
        Ok(transport)
    }
    fn for_pin(&self, pin: Option<PinnedHost>) -> ClientResult<reqwest::Client> {
        let Some(pin) = pin else {
            return Ok(self.trusted.clone());
        };
        let mut pinned = self
            .pinned
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(client) = pinned.get(&pin) {
            return Ok(client.clone());
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "a pinned rustls config replaces the native roots"
        )]
        let built = reqwest::Client::builder()
            .use_preconfigured_tls(pinned_config(pin.pin)?)
            .dns_resolver(Arc::new(HintedResolver(Arc::new(Hints {
                addresses: pin.addresses.clone(),
                name_fails_until: Mutex::new(None),
            }))))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(network_error)?;
        if pinned.len() >= PINNED_CLIENTS {
            pinned.clear();
        }
        pinned.insert(pin, built.clone());
        drop(pinned);
        Ok(built)
    }
}
#[expect(
    clippy::disallowed_methods,
    reason = "a pinned rustls config replaces the native roots"
)]
fn client(config: rustls::ClientConfig) -> ClientResult<reqwest::Client> {
    reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(network_error)
}
/// How long a Bruhs Connect name lookup may take before the address hints are used.
const NAME_LOOKUP: Duration = Duration::from_millis(1500);
/// After a lookup times out, go straight to the hints for this long.
const NAME_RETRY: Duration = Duration::from_secs(5 * 60);
/// Resolves a Bruhs Connect host's `.local` name, falling back to the pairing link's
/// address hints. The URL keeps the name, so the host's Host check still applies, and
/// the pinned key still decides trust whatever address answers.
struct HintedResolver(Arc<Hints>);
struct Hints {
    addresses: Vec<std::net::IpAddr>,
    name_fails_until: Mutex<Option<std::time::Instant>>,
}
impl Hints {
    fn skip_name(&self) -> bool {
        self.name_fails_until
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|until| std::time::Instant::now() < until)
    }
}
impl reqwest::dns::Resolve for HintedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let this = self.0.clone();
        let name = name.as_str().to_owned();
        Box::pin(async move {
            let hints = this
                .addresses
                .iter()
                .map(|ip| std::net::SocketAddr::new(*ip, 0));
            let found = if this.addresses.is_empty() || !this.skip_name() {
                let wait = if this.addresses.is_empty() {
                    REQUEST_TIMEOUT
                } else {
                    NAME_LOOKUP
                };
                match tokio::time::timeout(wait, tokio::net::lookup_host((name, 0))).await {
                    Ok(Ok(found)) => found.collect(),
                    _ => {
                        *this
                            .name_fails_until
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(std::time::Instant::now() + NAME_RETRY);
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            };
            let mut all: Vec<std::net::SocketAddr> = found;
            for hint in hints {
                if !all.iter().any(|a| a.ip() == hint.ip()) {
                    all.push(hint);
                }
            }
            if all.is_empty() {
                return Err("The host's local network name did not resolve.".into());
            }
            Ok(Box::new(all.into_iter()) as reqwest::dns::Addrs)
        })
    }
}
/// TLS 1.3 only, raw public keys only (RFC 7250), and only the pinned key.
pub fn pinned_config(pin: HostPin) -> ClientResult<rustls::ClientConfig> {
    let provider = rustls::crypto::ring::default_provider();
    let verifier = PinnedKey {
        pin,
        algorithms: provider.signature_verification_algorithms,
    };
    Ok(
        rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| {
                Failure::new(
                    FailureKind::Network,
                    "Could not set up a private connection.",
                )
            })?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth(),
    )
}
#[derive(Debug)]
struct PinnedKey {
    pin: HostPin,
    algorithms: WebPkiSupportedAlgorithms,
}
impl ServerCertVerifier for PinnedKey {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        // With raw public keys the "certificate" is the host's SubjectPublicKeyInfo.
        if intermediates.is_empty() && self.pin.matches(end_entity.as_ref()) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(TlsError::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }
    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        if !self.pin.matches(cert.as_ref()) {
            return Err(TlsError::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}
fn network_error(e: reqwest::Error) -> Failure {
    Failure::new(
        FailureKind::Network,
        if e.is_timeout() {
            "The host did not answer before its delivery deadline. Reconnect and check the current state."
        } else {
            "Could not reach the paired host. Check the connection and trusted host address. For a same-network pairing, the phone and computer must be on the same Wi-Fi."
        },
    )
}
impl HttpsTransport {
    // Select a route before sending ANY HTTP bytes. A dropped response after
    // submission is uncertain, never a reason to silently resend a command.
    async fn peer(
        &self,
        r: &WireRequest,
    ) -> Option<tokio_rustls::client::TlsStream<bruhs_connect::Channel>> {
        let pin = r.pin.as_ref()?;
        let route = pin.peer.as_ref()?;
        let mut hints = pin.addresses.clone();
        let name = r.url.host_str()?.trim_matches(['[', ']']).to_owned();
        if let Ok(ip) = name.parse() {
            hints.push(ip);
        }
        let channel = self.dialer.open(route, &hints).await.ok()?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(pinned_config(pin.pin).ok()?));
        connector
            .connect(ServerName::try_from(name).ok()?, channel)
            .await
            .ok()
    }
    pub(crate) async fn response(
        &self,
        r: WireRequest,
        cursor: Option<&str>,
    ) -> ClientResult<reqwest::Response> {
        use http_body_util::BodyExt as _;
        use url::Position;
        let mut req = self
            .for_pin(r.pin.clone())?
            .request(r.method.clone(), r.url.clone())
            .header("Cache-Control", "no-store");
        if let Some(cursor) = cursor {
            req = req.header(bruhs_sync::CURSOR, cursor);
        }
        if let Some(token) = &r.token {
            req = req.bearer_auth(token);
        }
        if let Some(content) = r.content_type {
            req = req.header("Content-Type", content);
        }
        let timeout = if r
            .pin
            .as_ref()
            .and_then(|p| p.peer.as_ref())
            .is_some_and(|peer| peer.remote())
            && r.token.is_some()
        {
            8
        } else {
            3
        };
        if let Ok(Some(tls)) =
            tokio::time::timeout(Duration::from_secs(timeout), self.peer(&r)).await
        {
            let failed = |_| {
                Failure::new(
                    FailureKind::Network,
                    "The private connection was interrupted.",
                )
            };
            let (mut sender, driver) =
                hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
                    .await
                    .map_err(failed)?;
            tokio::spawn(async move {
                let _ = driver.await;
            });
            let mut message = hyper::Request::builder()
                .method(r.method)
                .uri(&r.url[Position::BeforePath..])
                .header("Host", &r.url[Position::BeforeHost..Position::AfterPort])
                .body(reqwest::Body::from(r.body.unwrap_or_default()))
                .map_err(|_| Failure::invalid("Invalid request."))?;
            message
                .headers_mut()
                .extend(req.build().map_err(network_error)?.headers().clone());
            let response = sender.send_request(message).await.map_err(failed)?;
            return Ok(response
                .map(|body| reqwest::Body::wrap_stream(body.into_data_stream()))
                .into());
        }
        if let Some(body) = r.body {
            req = req.body(body);
        }
        req.send().await.map_err(network_error)
    }
}
impl Transport for HttpsTransport {
    async fn send(&self, r: WireRequest) -> ClientResult<WireResponse> {
        let max_bytes = r.max_bytes;
        tokio::time::timeout(r.deadline, async {
        let mut res = self.response(r,None).await?;
        let status = res.status();
        if status.is_redirection() {
            return Err(Failure::invalid(
                "The host redirected this request. Use its final trusted HTTPS address.",
            ));
        }
        let oversized = || {
            Failure::invalid("The host response exceeded the mobile page budget. Review large results on your computer.")
        };
        if res
            .content_length()
            .is_some_and(|n| n > u64::try_from(max_bytes).unwrap_or(u64::MAX))
        {
            return Err(oversized());
        }
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(network_error)? {
            if chunk.len() > max_bytes - body.len() {
                return Err(oversized());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(WireResponse { status, body })
        }).await.map_err(|_| Failure::new(FailureKind::Network,"The host did not answer before its delivery deadline. Reconnect and check the current state."))?
    }
}
