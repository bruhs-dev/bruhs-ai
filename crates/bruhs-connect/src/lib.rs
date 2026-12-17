//! A private route for already pinned Bruhs HTTPS requests. Never accepts
//! HTTP destinations from peers. The caller must still authenticate TLS,
//! validate the device lease and check every operation's scope.
use iroh::{
    endpoint::{presets, Connection, RecvStream, SendStream},
    Endpoint, EndpointAddr, EndpointId, RelayConfig, RelayMode, SecretKey,
};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::Join,
    sync::{mpsc, Mutex},
    task::{JoinHandle, JoinSet},
};

pub type Channel = Join<RecvStream, SendStream>;
pub const BRUHS_RELAY: &str = "https://relay.bruhs.ai/";
const MOBILE: &[u8] = b"bruhs/mobile-https/1";
const MAX_CONNECTIONS: usize = 16;

/// A peer cannot select an external service for the local device. Any
/// relay must be explicitly configured by this operator on each end.
fn relay() -> io::Result<Option<RelayConfig>> {
    let Ok(s) = std::env::var("BRUHS_CONNECT_RELAY") else {
        return Ok(None);
    };
    relay_config(&s, std::env::var("BRUHS_CONNECT_RELAY_TOKEN").ok()).map(Some)
}

fn relay_config(s: &str, token: Option<String>) -> io::Result<RelayConfig> {
    let url = url::Url::parse(s).map_err(io::Error::other)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(io::Error::other("Expected an HTTPS relay origin"));
    }
    let mut config = RelayConfig::new(s.parse().map_err(io::Error::other)?, None);
    if let Some(token) = token {
        if !(32..=512).contains(&token.len())
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(io::Error::other("Invalid relay admission token"));
        }
        config = config.with_auth_token(token);
    }
    Ok(config)
}
fn builder(relay: Option<RelayConfig>) -> iroh::endpoint::Builder {
    let builder = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .relay_mode(match relay {
            None => RelayMode::Disabled,
            Some(config) => RelayMode::Custom(config.into()),
        });
    #[cfg(test)]
    if let Ok(path) = std::env::var("BRUHS_TEST_RELAY_CA") {
        let ca = std::fs::read(path).expect("local relay test CA");
        return builder.ca_tls_config(iroh::tls::CaTlsConfig::custom_roots([ca.into()]));
    }
    builder
}

#[derive(Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Route {
    id: EndpointId,
    port: std::num::NonZeroU16,
    #[serde(default)]
    remote: bool,
    // Only serialized as part of the phone's secure host record. The public
    // pairing string and Debug output never include the admission credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    admission: Option<String>,
}
impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl Route {
    pub fn remote(&self) -> bool {
        self.remote
    }
    pub fn paired(mut self, token: Option<String>) -> io::Result<Self> {
        if self.remote != token.is_some() {
            return Err(io::Error::other("Relay pairing mismatch"));
        }
        if let Some(value) = &token {
            relay_config(BRUHS_RELAY, Some(value.clone()))?;
        }
        self.admission = token;
        Ok(self)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let raw = s.strip_prefix("r1.");
        let (id, port) = raw.unwrap_or(s).split_once(':')?;
        let route = Self {
            remote: raw.is_some(),
            admission: None,
            id: id.parse().ok()?,
            port: port.parse().ok()?,
        };
        (route.to_string() == s).then_some(route)
    }
}
impl std::fmt::Display for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.remote {
            f.write_str("r1.")?;
        }
        write!(f, "{}:{}", self.id, self.port)
    }
}

pub struct Listener {
    pub route: Route,
    incoming: mpsc::Receiver<Channel>,
    worker: JoinHandle<()>,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.worker.abort()
    }
}
impl Listener {
    pub async fn bind(addr: SocketAddr, key: &[u8; 32]) -> io::Result<Self> {
        Self::start(addr, key, relay()?).await
    }
    /// Remote pairing is available only after the relay authenticates the host.
    pub async fn bind_remote(addr: SocketAddr, key: &[u8; 32], token: &str) -> io::Result<Self> {
        let config = relay_config(BRUHS_RELAY, Some(token.to_owned()))?;
        Self::start_inner(addr, key, Some(config), true).await
    }
    async fn start(
        addr: SocketAddr,
        key: &[u8; 32],
        service: Option<RelayConfig>,
    ) -> io::Result<Self> {
        Self::start_inner(addr, key, service, false).await
    }
    async fn start_inner(
        addr: SocketAddr,
        key: &[u8; 32],
        service: Option<RelayConfig>,
        remote: bool,
    ) -> io::Result<Self> {
        let endpoint = builder(service)
            .secret_key(SecretKey::from_bytes(key))
            .alpns(vec![MOBILE.to_vec()])
            .clear_ip_transports()
            .bind_addr(addr)
            .map_err(io::Error::other)?
            .bind()
            .await
            .map_err(io::Error::other)?;
        let port = endpoint
            .bound_sockets()
            .into_iter()
            .find_map(|s| std::num::NonZeroU16::new(s.port()))
            .ok_or_else(|| io::Error::other("Missing bound UDP port"))?;
        if remote {
            tokio::time::timeout(Duration::from_secs(12), endpoint.online())
                .await
                .map_err(|_| io::Error::other("Relay sign-in timed out"))?;
        }
        let route = Route {
            remote,
            admission: None,
            id: endpoint.id(),
            port,
        };
        let (tx, incoming) = mpsc::channel(16);
        let worker = tokio::spawn(async move {
            let mut jobs = JoinSet::new();
            loop {
                tokio::select! {
                    _=jobs.join_next(),if !jobs.is_empty()=>{},
                    next=endpoint.accept()=>{
                        let Some(incoming)=next else{break};
                        if jobs.len()>=MAX_CONNECTIONS{incoming.refuse();continue}
                        let tx=tx.clone();
                        jobs.spawn(async move{
                            let Ok(Ok(peer))=tokio::time::timeout(Duration::from_secs(8),async{incoming.await}).await else{return};
                            while let Ok((send,recv))=peer.accept_bi().await{
                                if tx.try_send(tokio::io::join(recv,send)).is_err(){break}
                            }
                        });
                    }
                }
            }
        });
        Ok(Self {
            route,
            incoming,
            worker,
        })
    }
    pub async fn accept(&mut self) -> Option<Channel> {
        self.incoming.recv().await
    }
}

#[derive(Default)]
pub struct Dialer {
    active: Mutex<Option<(Route, Endpoint, Connection)>>,
    private: Option<RelayConfig>,
}
impl Dialer {
    /// Only accept operator-entered relay settings. Never derive these from a peer.
    pub fn with_relay(origin: &str, token: &str) -> io::Result<Self> {
        Ok(Self {
            active: Mutex::default(),
            private: Some(relay_config(origin, Some(token.to_owned()))?),
        })
    }

    pub async fn open(&self, route: &Route, addresses: &[IpAddr]) -> io::Result<Channel> {
        // The remote marker cannot specify a server. A new pairing uses
        // direct hints only until the host has authenticated over pinned TLS.
        let service = if route.remote {
            route
                .admission
                .as_ref()
                .map(|t| relay_config(BRUHS_RELAY, Some(t.clone())))
                .transpose()?
        } else {
            match &self.private {
                Some(config) => Some(config.clone()),
                None => relay()?,
            }
        };
        self.dial(route, addresses, service).await
    }
    async fn dial(
        &self,
        route: &Route,
        addresses: &[IpAddr],
        service: Option<RelayConfig>,
    ) -> io::Result<Channel> {
        let mut guard = self.active.lock().await;
        if !guard
            .as_ref()
            .is_some_and(|(prev, _, conn)| prev == route && conn.close_reason().is_none())
        {
            let mut addr = EndpointAddr::new(route.id);
            if let Some(config) = &service {
                addr = addr.with_relay_url(config.url.clone())
            }
            for ip in addresses {
                addr = addr.with_ip_addr(SocketAddr::new(*ip, route.port.get()))
            }
            let endpoint = builder(service).bind().await.map_err(io::Error::other)?;
            let connection = endpoint
                .connect(addr, MOBILE)
                .await
                .map_err(io::Error::other)?;
            *guard = Some((route.clone(), endpoint, connection));
        }
        let conn = guard
            .as_ref()
            .ok_or_else(|| io::Error::other("No connection"))?
            .2
            .clone();
        drop(guard);
        let (send, recv) = conn.open_bi().await.map_err(io::Error::other)?;
        Ok(tokio::io::join(recv, send))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    #[ignore = "run deploy/relay/smoke.sh with a local authenticated iroh relay"]
    async fn remote_sync_authenticated_relay() {
        assert!(std::env::var_os("BRUHS_TEST_RELAY_CA").is_some());
        let config = relay().unwrap().unwrap();
        assert_eq!(config.url.host_str(), Some("localhost"));
        check_relay(config.clone(), false).await;
        check_relay(config, true).await;
    }

    #[tokio::test]
    #[ignore = "requires authorized Bruhs relay access"]
    async fn remote_sync_deployed_relay() {
        assert!(std::env::var_os("BRUHS_TEST_RELAY_CA").is_none());
        let config = relay().unwrap().unwrap();
        assert_eq!(config.url.to_string(), BRUHS_RELAY);
        check_relay(config, false).await;
    }

    async fn check_relay(config: RelayConfig, remote: bool) {
        let mut host = Listener::start_inner(
            "127.0.0.1:0".parse().unwrap(),
            &SecretKey::generate().to_bytes(),
            Some(config.clone()),
            remote,
        )
        .await
        .unwrap();
        assert_eq!(host.route.remote(), remote);
        assert_eq!(
            Route::parse(&host.route.to_string()).unwrap().remote(),
            remote
        );
        let address = EndpointAddr::new(host.route.id).with_relay_url(config.url.clone());
        // Remove all IP transports. This connection cannot succeed by direct dial.
        let endpoint = builder(Some(config.clone()))
            .clear_ip_transports()
            .bind()
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(12), async {
            endpoint.online().await;
            let conn = endpoint.connect(address.clone(), MOBILE).await.unwrap();
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            send.write_all(b"hello").await.unwrap();
            let mut stream = host.accept().await.unwrap();
            let mut buf = [0; 5];
            stream.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"hello");
            stream.write_all(b"world").await.unwrap();
            recv.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"world");
        })
        .await
        .unwrap();
        let denied = builder(Some(config.with_auth_token("incorrect")))
            .clear_ip_transports()
            .bind()
            .await
            .unwrap();
        use iroh::Watcher as _;
        tokio::time::timeout(Duration::from_secs(8), async {
            let mut watcher = denied.home_relay_status();
            let mut statuses = watcher.get();
            loop {
                assert!(!statuses.iter().any(|status| status.is_connected()));
                if statuses
                    .iter()
                    .any(|status| status.auth_denied_reason().is_some())
                {
                    break;
                }
                statuses = watcher.updated().await.unwrap();
            }
        })
        .await
        .expect("relay must explicitly reject invalid credentials");
    }

    #[test]
    fn remote_sync_remote_marker_never_exports_admission() {
        let id = SecretKey::from_bytes(&[42; 32]).public();
        let public = format!("r1.{id}:8822");
        let token = "hidden".repeat(8);
        let route = Route::parse(&public).unwrap();
        assert!(route.remote());
        assert!(route.clone().paired(None).is_err());
        assert!(route.clone().paired(Some("short".into())).is_err());
        let stored = route.paired(Some(token.clone())).unwrap();
        assert_eq!(stored.to_string(), public);
        assert!(!format!("{stored:?}").contains(&token));
        assert!(Route::parse(&format!("{id}:8822"))
            .unwrap()
            .paired(Some(token))
            .is_err());
    }

    #[tokio::test]
    async fn remote_sync_private_iroh_streams() {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut host = Listener::start("127.0.0.1:0".parse().unwrap(), &[7; 32], None)
                .await
                .unwrap();
            let route = host.route.clone();
            assert_eq!(Route::parse(&route.to_string()), Some(route.clone()));
            assert!(Route::parse("bad:0").is_none());
            let dialer = Dialer::default();
            for n in 0..2 {
                let mut client = dialer
                    .dial(&route, &[IpAddr::from([127, 0, 0, 1])], None)
                    .await
                    .unwrap();
                client.write_u8(n).await.unwrap();
                let mut stream = host.accept().await.unwrap();
                assert_eq!(stream.read_u8().await.unwrap(), n);
                stream.write_u8(42).await.unwrap();
                assert_eq!(client.read_u8().await.unwrap(), 42);
            }
        })
        .await
        .unwrap();
    }
}
