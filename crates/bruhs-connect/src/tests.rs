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
