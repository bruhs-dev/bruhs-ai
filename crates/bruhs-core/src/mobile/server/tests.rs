use super::*;
use bruhs_models::Uuid;
use futures_util::StreamExt;
use reqwest::Client;

struct Fixture {
    _root: bruhs_os::temp::TempDir,
    host: MobileHost,
    client: Client,
    url: String,
}
impl Fixture {
    async fn new() -> Self {
        let root = bruhs_os::temp::tempdir().unwrap();
        let authority = MobileAuthority::open(
            root.path().join("private/devices.json"),
            MobileLaunch::isolated(),
        )
        .await
        .unwrap();
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mobile");
        let (host, _) = MobileHost::start(
            MobileHostConfig {
                bind: "127.0.0.1:0".parse().unwrap(),
                origin: Url::parse("https://localhost:0/").unwrap(),
                transport: MobileTransport::DirectTls {
                    certificate: fixtures.join("localhost.pem"),
                    private_key: fixtures.join("localhost-test-key.pem"),
                },
            },
            authority,
        )
        .await
        .unwrap();
        let ca =
            reqwest::Certificate::from_pem(include_bytes!("../../../tests/fixtures/mobile/ca.pem"))
                .unwrap();
        let client = Client::builder()
            .no_proxy()
            .tls_built_in_root_certs(false)
            .add_root_certificate(ca)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap();
        let url = host.origin().to_string().trim_end_matches('/').to_owned();
        Self {
            _root: root,
            host,
            client,
            url,
        }
    }
    fn offer(&self, scopes: MobileScopes, lifetime: Duration) -> String {
        let offer = self
            .host
            .authority()
            .begin_pairing(self.host.origin(), scopes, lifetime)
            .unwrap();
        Url::parse(&offer.url)
            .unwrap()
            .fragment()
            .unwrap()
            .strip_prefix("pair=")
            .unwrap()
            .into()
    }
    async fn pair(&self, scopes: MobileScopes, lifetime: Duration) -> MobilePairResult {
        self.client
            .post(format!("{}/api/mobile/pair", self.url))
            .json(&MobilePairInput {
                secret: self.offer(scopes, lifetime),
                name: "Isolated HTTPS phone".into(),
            })
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}
#[tokio::test]
async fn fixed_port_restart_handles_only_temporary_contention() {
    let busy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = busy.local_addr().unwrap();
    let restart = bind_listener(address);
    tokio::pin!(restart);
    assert!(futures_util::poll!(&mut restart).is_pending());
    drop(busy);
    let listener = restart.await.unwrap();
    assert_eq!(listener.local_addr().unwrap(), address);

    // A persistent conflict must fail instead of quietly picking another port.
    let error = bind_listener(address).await.unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
}

async fn rebind_after_shutdown(contend: bool) -> std::io::Result<std::net::TcpListener> {
    let f = Fixture::new().await;
    let address = f.host.address();
    let worker = f.host.worker.abort_handle();
    f.host.shutdown().await;
    // Check the actual task before another turn of the executor. Port
    // availability alone cannot tell us whether this worker has exited.
    assert!(worker.is_finished(), "the listener task is still live");
    let _competitor = contend
        .then(|| std::net::TcpListener::bind(address))
        .transpose()?;
    std::net::TcpListener::bind(address)
}

#[tokio::test]
async fn shutdown_releases_the_phone_listener_before_returning() {
    // Also exercise the case where another process claims the released port.
    // An address collision gets one fresh fixture. Never wait on the old port.
    for contend in [false, true] {
        let result = rebind_after_shutdown(contend).await;
        if contend {
            assert_eq!(
                result.as_ref().unwrap_err().kind(),
                std::io::ErrorKind::AddrInUse
            );
        }
        if let Err(error) = result {
            assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
            rebind_after_shutdown(false)
                .await
                .expect("fresh phone listener failed to restart");
        }
    }
}

#[tokio::test]
async fn mobile_real_https_trust_pairing_headers_and_isolated_routes() {
    let f = Fixture::new().await;
    assert!(
        Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(&f.url)
            .send()
            .await
            .is_err(),
        "the test CA must be explicitly trusted"
    );
    let root = f.client.get(&f.url).send().await.unwrap();
    assert_eq!(root.status(), StatusCode::OK);
    assert_eq!(root.headers()["cache-control"], "no-store");
    assert!(root.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("frame-ancestors 'none'"));
    assert!(root
        .text()
        .await
        .unwrap()
        .contains("The laptop must stay awake"));
    let secret = f.offer([MobileScope::Read].into(), Duration::from_secs(60));
    let (a, b) = tokio::join!(
        f.client
            .post(format!("{}/api/mobile/pair", f.url))
            .json(&MobilePairInput {
                secret: secret.clone(),
                name: "First phone".into()
            })
            .send(),
        f.client
            .post(format!("{}/api/mobile/pair", f.url))
            .json(&MobilePairInput {
                secret,
                name: "Second phone".into()
            })
            .send()
    );
    let a = a.unwrap();
    let b = b.unwrap();
    assert_eq!(
        usize::from(a.status().is_success()) + usize::from(b.status().is_success()),
        1
    );
    let issued: MobilePairResult = if a.status().is_success() {
        a.json().await.unwrap()
    } else {
        b.json().await.unwrap()
    };
    assert_eq!(
        f.client
            .get(format!("{}/api/mobile/session", f.url))
            .bearer_auth(&issued.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    for route in [
        "/api/mobile/session",
        "/api/threads",
        "/api/secrets",
        "/api/database/query",
    ] {
        assert_eq!(
            f.client
                .get(format!("{}{route}", f.url))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        f.client
            .get(format!("{}/api/threads", f.url))
            .bearer_auth(&issued.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    for (header, value) in [
        ("host", "attacker.invalid"),
        ("origin", "https://attacker.invalid"),
    ] {
        assert_eq!(
            f.client
                .get(format!("{}/api/mobile/session", f.url))
                .bearer_auth(&issued.token)
                .header(header, value)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let mut headers = reqwest::header::HeaderMap::new();
    headers.append(
        "authorization",
        format!("Bearer {}", issued.token).parse().unwrap(),
    );
    headers.append("authorization", "Bearer duplicate".parse().unwrap());
    assert_eq!(
        f.client
            .get(format!("{}/api/mobile/session", f.url))
            .headers(headers)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let oversized = MobilePairInput {
        secret: "x".repeat(REQUEST_BYTES),
        name: "not paired".into(),
    };
    assert_eq!(
        f.client
            .post(format!("{}/api/mobile/pair", f.url))
            .json(&oversized)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    f.host.shutdown().await;
}
#[tokio::test]
async fn mobile_scopes_apply_before_broker_and_revocation_closes_idle_sse() {
    let f = Fixture::new().await;
    let issued = f
        .pair([MobileScope::Read].into(), Duration::from_secs(60))
        .await;
    assert_eq!(
        f.client
            .get(format!("{}/api/mobile/terminal/events", f.url))
            .bearer_auth(&issued.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let observer = f
        .pair(
            [MobileScope::Read, MobileScope::Terminal].into(),
            Duration::from_secs(60),
        )
        .await;
    assert_eq!(
        f.client
            .get(format!("{}/api/mobile/console/events", f.url))
            .bearer_auth(&observer.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let input = MobileCommand {
        id: Uuid::new_v4(),
        sequence: 1,
        action: MobileAction::TerminalInput {
            session: Uuid::new_v4(),
            input: TerminalInput::Enter,
        },
    };
    assert_eq!(
        f.client
            .post(format!("{}/api/mobile/command", f.url))
            .bearer_auth(&observer.token)
            .json(&input)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let command = MobileCommand {
        id: Uuid::new_v4(),
        sequence: 1,
        action: MobileAction::Prompt {
            thread_id: "fixture".into(),
            text: "No write grant".into(),
        },
    };
    assert_eq!(
        f.client
            .post(format!("{}/api/mobile/command", f.url))
            .bearer_auth(&issued.token)
            .json(&command)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        f.client
            .get(format!("{}/api/mobile/diff?thread_id=fixture", f.url))
            .bearer_auth(&issued.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let lease = f.host.authority().authenticate(&issued.token).unwrap();
    assert_eq!(f.host.authority().session(&lease).unwrap().next_sequence, 1);
    let mut events = f
        .client
        .get(format!("{}/api/mobile/events", f.url))
        .bearer_auth(&issued.token)
        .send()
        .await
        .unwrap()
        .bytes_stream();
    assert!(String::from_utf8_lossy(&events.next().await.unwrap().unwrap()).contains("refresh"));
    f.host.authority().revoke_now(issued.device.id).unwrap();
    f.host.authority().persist_revocation().await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(1), async {
        let mut result = String::new();
        while let Some(chunk) = events.next().await {
            result.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
        result
    })
    .await
    .unwrap();
    assert!(closed.contains("revoked"));
    assert_eq!(
        f.client
            .get(format!("{}/api/mobile/session", f.url))
            .bearer_auth(&issued.token)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    f.host.shutdown().await;
}
#[tokio::test]
async fn mobile_sse_expires_without_any_followup_request() {
    let f = Fixture::new().await;
    let issued = f
        .pair([MobileScope::Read].into(), Duration::from_millis(500))
        .await;
    let response = f
        .client
        .get(format!("{}/api/mobile/events", f.url))
        .bearer_auth(&issued.token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let events = tokio::time::timeout(Duration::from_secs(2), response.text())
        .await
        .unwrap()
        .unwrap();
    assert!(events.contains("refresh"));
    assert!(events.contains("revoked"));
    f.host.shutdown().await;
}
#[test]
fn mobile_plain_proxy_cannot_listen_on_the_network() {
    let config = MobileHostConfig {
        bind: "0.0.0.0:7411".parse().unwrap(),
        origin: Url::parse("https://phone.example/").unwrap(),
        transport: MobileTransport::HttpsProxy,
    };
    assert!(validate_config(&config).is_err());
}

/// Bruhs Connect end to end over real TLS: the phone's own transport pins the
/// desktop's raw public key from the pairing link, a wrong pin or an ordinary
/// trust store cannot connect, and the device survives a desktop restart.
#[tokio::test]
async fn bruhs_connect_pins_the_raw_key_and_keeps_devices_across_restarts() {
    use bruhs_mobile_client::{
        client::{pair_desktop, HostClient},
        host::{parse_pairing, Authority, Host},
        transport::HttpsTransport,
        FailureKind,
    };
    let root = bruhs_os::temp::tempdir().unwrap();
    let identity_path = root.path().join("private/identity.json");
    let devices = root.path().join("private/devices.json");
    let start = |identity: super::super::MobileIdentity, port: u16| {
        let devices = devices.clone();
        async move {
            let authority =
                MobileAuthority::open(devices, MobileLaunch::persistent(identity.owner()))
                    .await
                    .unwrap();
            let (host, requests) = MobileHost::start(
                MobileHostConfig {
                    bind: SocketAddr::from(([127, 0, 0, 1], port)),
                    origin: Url::parse(&format!("https://localhost:{port}/")).unwrap(),
                    transport: MobileTransport::Pinned(identity),
                },
                authority,
            )
            .await
            .unwrap();
            (host, requests)
        }
    };
    let identity = super::super::MobileIdentity::load_or_create(&identity_path).unwrap();
    let (host, _requests) = start(identity.clone(), 0).await;
    assert_eq!(host.pin(), Some(identity.pin()));
    let port = host.address().port();
    let offer = host
        .begin_pairing([MobileScope::Read].into(), Duration::from_secs(60 * 60))
        .unwrap();
    let pairing = parse_pairing(&offer.url, false).unwrap();
    assert_eq!(pairing.pin, Some(identity.pin()));

    let phone = HttpsTransport::new().unwrap();
    // A phone that trusts only its system store cannot reach the raw-key listener.
    let unpinned = bruhs_mobile_client::host::Pairing {
        origin: pairing.origin.clone(),
        secret: pairing.secret.clone(),
        pin: None,
        addresses: Vec::new(),
        peer: None,
    };
    let refused = pair_desktop(&phone, &unpinned, "Phone", false)
        .await
        .err()
        .expect("the listener must refuse this phone");
    assert_eq!(refused.kind, FailureKind::Network);
    // Nor can one holding a different desktop's pin.
    let stranger =
        super::super::MobileIdentity::load_or_create(&root.path().join("other/identity.json"))
            .unwrap();
    let wrong = bruhs_mobile_client::host::Pairing {
        origin: pairing.origin.clone(),
        secret: pairing.secret.clone(),
        pin: Some(stranger.pin()),
        addresses: Vec::new(),
        peer: None,
    };
    let refused = pair_desktop(&phone, &wrong, "Phone", false)
        .await
        .err()
        .expect("the listener must refuse this phone");
    assert_eq!(refused.kind, FailureKind::Network);
    // Neither attempt reached the desktop, so the one-use offer is still open.
    assert!(host.authority().pairing_pending(offer.id));

    let paired = pair_desktop(&phone, &pairing, "Phone", false)
        .await
        .unwrap();
    let saved = Host {
        id: paired.device.id,
        name: "Laptop".into(),
        origin: pairing.origin.clone(),
        authority: Authority::Desktop,
        token: paired.token.clone(),
        expires_at_ms: Some(paired.device.expires_at_ms),
        pin: Some(identity.pin().to_string()),
        addresses: pairing.addresses.clone(),
        peer: pairing.peer.clone(),
    };
    let client = HostClient::new(saved.clone(), phone.clone(), false).unwrap();
    assert_eq!(client.session().await.unwrap().device.id, paired.device.id);

    // Restart the desktop: same key from disk, same port, same device.
    host.shutdown().await;
    let reloaded = super::super::MobileIdentity::load_or_create(&identity_path).unwrap();
    assert_eq!(reloaded.pin(), identity.pin());
    let (host, _requests) = start(reloaded, port).await;
    let client = HostClient::new(saved, HttpsTransport::new().unwrap(), false).unwrap();
    assert_eq!(client.session().await.unwrap().device.id, paired.device.id);
    host.shutdown().await;

    // A new identity (Reset Bruhs Connect) signs the device out.
    super::super::MobileIdentity::reset(&identity_path).unwrap();
    let fresh = super::super::MobileIdentity::load_or_create(&identity_path).unwrap();
    let authority = MobileAuthority::open(devices.clone(), MobileLaunch::persistent(fresh.owner()))
        .await
        .unwrap();
    assert!(authority.authenticate(&paired.token).is_err());
    authority.release().await;
}

/// When the host's name does not resolve (multicast DNS blocked), the phone falls back
/// to the pairing link's address hints, keeps the name for the Host check, and the
/// pinned key still decides trust.
#[tokio::test]
async fn bruhs_connect_falls_back_to_address_hints_when_the_name_does_not_resolve() {
    use bruhs_mobile_client::{
        client::pair_desktop, host::parse_pairing, transport::HttpsTransport,
    };
    let root = bruhs_os::temp::tempdir().unwrap();
    let identity =
        super::super::MobileIdentity::load_or_create(&root.path().join("private/identity.json"))
            .unwrap();
    let authority = MobileAuthority::open(
        root.path().join("private/devices.json"),
        MobileLaunch::persistent(identity.owner()),
    )
    .await
    .unwrap();
    let (host, _requests) = MobileHost::start(
        MobileHostConfig {
            bind: "127.0.0.1:0".parse().unwrap(),
            // `.invalid` never resolves (RFC 6761), like a `.local` name on a network
            // that blocks multicast.
            origin: Url::parse("https://bruhs-connect.invalid:0/").unwrap(),
            transport: MobileTransport::Pinned(identity.clone()),
        },
        authority,
    )
    .await
    .unwrap();
    let offer = host
        .authority()
        .begin_pairing_with(
            host.origin(),
            [MobileScope::Read].into(),
            Duration::from_secs(60),
            Some(&identity.pin()),
            &["127.0.0.1".parse().unwrap()],
        )
        .unwrap();
    assert!(
        parse_pairing(&offer.url, false).is_err(),
        "loopback hints are for development"
    );
    let pairing = parse_pairing(&offer.url, true).unwrap();
    assert_eq!(
        pairing.addresses,
        vec!["127.0.0.1".parse::<std::net::IpAddr>().unwrap()]
    );
    let started = std::time::Instant::now();
    let Ok(paired) = pair_desktop(&HttpsTransport::new().unwrap(), &pairing, "Phone", true).await
    else {
        panic!("the address hint must reach the host");
    };
    assert!(!paired.token.is_empty());
    assert!(started.elapsed() < Duration::from_secs(5));
    host.shutdown().await;
}

#[test]
fn mobile_history_query_accepts_combined_filters_and_bounds_the_request() {
    let parse = |query: &str| {
        let request = Request::builder()
            .uri(format!("/api/mobile/history?{query}"))
            .body(Body::empty())
            .unwrap();
        history_query(&request)
    };
    assert_eq!(parse("").unwrap(), MobileUsageQuery::default());
    let q = parse("providers=3&days=0&environments=%5B%22This+computer%22%2C%22Mac%22%5D").unwrap();
    assert_eq!(q.days, 0);
    assert_eq!(q.providers, 3);
    assert_eq!(q.environments.unwrap(), ["This computer", "Mac"]);
    for invalid in [
        "days=91",
        "days=7&days=30",
        "providers=0",
        "providers=128",
        "environments=bad",
        "environments=%5B%5D",
        "environments=%5B%22%5Cn%22%5D",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}

#[tokio::test]
async fn bruhs_connect_peer_pair_stream_and_revoke() {
    exercise_peer(None).await;
}

#[tokio::test]
#[ignore = "requires authorized access to relay.bruhs.ai"]
async fn remote_sync_deployed_phone() {
    assert!(std::env::var_os("BRUHS_CONNECT_RELAY").is_none());
    exercise_peer(Some(std::env::var("BRUHS_TEST_ADMISSION").unwrap())).await;
}

async fn exercise_peer(admission: Option<String>) {
    use bruhs_mobile_client::{
        client::{pair_desktop, FeedError, HostClient},
        host::{parse_pairing, Authority, Host},
        transport::HttpsTransport,
    };
    let root = bruhs_os::temp::tempdir().unwrap();
    let identity =
        super::super::MobileIdentity::load_or_create(&root.path().join("private/identity.json"))
            .unwrap();
    let authority = MobileAuthority::open(
        root.path().join("private/devices.json"),
        MobileLaunch::isolated(),
    )
    .await
    .unwrap();
    // The advertised TCP origin has no Bruhs listener. Only QUIC can reach this host.
    let config = MobileHostConfig {
        bind: "127.0.0.1:0".parse().unwrap(),
        origin: Url::parse("https://127.0.0.1:1/").unwrap(),
        transport: MobileTransport::Pinned(identity.clone()),
    };
    let (host, mut requests) = if let Some(token) = &admission {
        MobileHost::start_remote(config, authority, token.clone()).await
    } else {
        MobileHost::start_with_peer(config, authority, Some(0), None).await
    }
    .unwrap();
    assert!(host
        .begin_pairing(
            [MobileScope::Read, MobileScope::TerminalInput].into(),
            Duration::from_secs(600)
        )
        .is_err());
    let controller = [
        MobileScope::Read,
        MobileScope::Terminal,
        MobileScope::TerminalInput,
    ];
    let offer = host
        .begin_pairing(controller.into(), Duration::from_secs(600))
        .unwrap();
    let pairing = parse_pairing(&offer.url, false).unwrap();
    assert_eq!(pairing.peer.as_ref().unwrap().remote(), admission.is_some());
    if let Some(secret) = &admission {
        assert!(!offer.url.contains(secret));
    }
    assert!(parse_pairing(
        &format!(
            "{}&peer={}",
            offer.url.as_str(),
            pairing.peer.as_ref().unwrap()
        ),
        false
    )
    .is_err());
    let transport = HttpsTransport::new().unwrap();
    let pair = pair_desktop(&transport, &pairing, "Test phone", false)
        .await
        .unwrap();
    let second = host
        .begin_pairing(controller.into(), Duration::from_secs(600))
        .unwrap();
    let second = parse_pairing(&second.url, false).unwrap();
    assert!(
        pair_desktop(&transport, &second, "Another controller", false)
            .await
            .is_err()
    );
    assert!(pair.relay_token == admission);
    let mut peer = pairing.paired_peer(pair.relay_token).unwrap();
    if admission.is_some() {
        // Simulate a different network after pairing. No valid direct UDP
        // hint or TCP listener remains. Rendezvous must use the relay.
        let unused = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut saved = serde_json::to_value(&peer).unwrap();
        saved["port"] = unused.local_addr().unwrap().port().into();
        peer = serde_json::from_value(saved).unwrap();
    }
    let saved = Host {
        id: pair.device.id,
        name: "Laptop".into(),
        origin: pairing.origin,
        authority: Authority::Desktop,
        token: pair.token,
        expires_at_ms: Some(pair.device.expires_at_ms),
        pin: Some(identity.pin().to_string()),
        addresses: vec![],
        peer,
    };
    let client = HostClient::new(saved, transport, false).unwrap();
    assert_eq!(client.session().await.unwrap().device.id, pair.device.id);
    tokio::time::timeout(Duration::from_secs(8), async {
        let session = Uuid::new_v4();
        let (tx, mut rx) = mpsc::channel(1);
        let console = MobileConsole {
            session,
            text: "ready ☕".into(),
        };
        let watch = client.watch_terminal(true, tx);
        let show = async {
            let Some(MobilePending::Read {
                read: MobileRead::Console,
                mut respond,
                ..
            }) = requests.recv().await
            else {
                panic!("expected controller view")
            };
            let changed = respond.take_changes().unwrap();
            respond
                .send(Ok(MobileReadReply::Console(Some(console.clone()))))
                .unwrap();
            let Some(Ok(Some(bruhs_mobile_client::client::TerminalDisplay::Controller(view)))) =
                rx.recv().await
            else {
                panic!("missing controller view")
            };
            assert_eq!(view, console);
            drop(rx);
            changed.closed().await;
        };
        tokio::join!(watch, show);
        let command = |text: &str| MobileCommand {
            id: Uuid::new_v4(),
            sequence: 1,
            action: MobileAction::TerminalInput {
                session,
                input: TerminalInput::Text(text.into()),
            },
        };
        assert!(client.command(&command("bad\r")).await.is_err());
        let key = command("hello ☕");
        let verify = async {
            let Some(MobilePending::Command {
                lease,
                ticket,
                respond,
            }) = requests.recv().await
            else {
                panic!("expected input")
            };
            let result = lease.authority().commit(&lease, &ticket, |action| {
                assert_eq!(action, &key.action);
                Ok(MobileCommandOutcome::Accepted { queued: true })
            });
            respond.send(result).unwrap();
        };
        let (receipt, ()) = tokio::join!(client.command(&key), verify);
        assert_eq!(receipt.unwrap(), client.command(&key).await.unwrap());
        assert!(requests.try_recv().is_err());
        assert_eq!(client.session().await.unwrap().next_sequence, 2);
    })
    .await
    .unwrap();
    // The read-only projection remains available to a controller.
    tokio::time::timeout(Duration::from_secs(5), async {
        let (tx, mut rx) = mpsc::channel(1);
        let follow = client.follow_terminal(tx);
        let verify = async {
            let Some(MobilePending::Read {
                read: MobileRead::Terminal,
                mut respond,
                ..
            }) = requests.recv().await
            else {
                panic!("expected terminal read")
            };
            let changed = respond.take_changes().unwrap();
            let screen = Some("ready\n你好".to_string());
            respond
                .send(Ok(MobileReadReply::Terminal(screen.clone())))
                .unwrap();
            assert_eq!(rx.recv().await, Some(Ok(screen)));
            changed.send_replace(());
            let Some(MobilePending::Read {
                read: MobileRead::Terminal,
                respond,
                ..
            }) = requests.recv().await
            else {
                panic!("expected a terminal update")
            };
            respond.send(Ok(MobileReadReply::Terminal(None))).unwrap();
            assert_eq!(rx.recv().await, Some(Ok(None)));
            drop(rx);
            changed.closed().await;
        };
        tokio::join!(follow, verify);
    })
    .await
    .unwrap();
    let mut snapshot = MobileThreadSnapshot {
        thread: MobileThread {
            id: "one".into(),
            title: "☕".repeat(75),
            context: None,
            last_turn: None,
            model: String::new(),
            branch: String::new(),
            project: "project".into(),
            updated_at_ms: 0,
            state: MobileThreadState::Running,
            needs_answer: false,
        },
        model: String::new(),
        messages: vec![],
        next_before: None,
        permission: None,
        question: None,
        queued_prompts: 0,
        laptop_action_required: false,
    };
    let (tx, mut rx) = mpsc::channel(1);
    let first = snapshot.clone();
    let job = tokio::spawn(async move {
        client.follow_thread(first, tx).await;
    });
    tokio::time::timeout(Duration::from_secs(8), async {
        let Some(MobilePending::Read { mut respond, .. }) = requests.recv().await else {
            panic!("expected a page")
        };
        let changes = respond.take_changes().unwrap();
        respond
            .send(Ok(MobileReadReply::Thread(Box::new(snapshot.clone()))))
            .unwrap();
        changes.send(()).unwrap();
        let Some(MobilePending::Read { respond, .. }) = requests.recv().await else {
            panic!("expected a change")
        };
        snapshot.thread.title.push('🍒');
        respond
            .send(Ok(MobileReadReply::Thread(Box::new(snapshot.clone()))))
            .unwrap();
        assert_eq!(rx.recv().await.unwrap().unwrap(), snapshot);
        host.authority().revoke_now(pair.device.id).unwrap();
        assert_eq!(rx.recv().await, Some(Err(FeedError::Revoked)));
        job.await.unwrap();
        changes.closed().await;
    })
    .await
    .unwrap();
    host.shutdown().await;
}
