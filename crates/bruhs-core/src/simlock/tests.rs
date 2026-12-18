use super::*;
use bruhs_models::local_tools::DevicePlatform;

#[tokio::test]
async fn simlock_pool_enforces_policy_capacity_conflicts_and_ttl() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("simlock.json");
    let pool = SimlockPool::open(path.clone()).await.unwrap();

    let host_id = Uuid::new_v4();
    pool.upsert_host(
        SimlockHostSpec {
            id: host_id,
            label: "Mac Studio Lab".into(),
            origin: "http://127.0.0.1:4700".into(),
            max_devices: 1,
            lease_minutes: 10,
        },
        1_000,
    )
    .await
    .unwrap();

    // Off policy refuses leases
    pool.set_policy(DeviceAccessPolicy::Off, 1_000)
        .await
        .unwrap();
    assert!(matches!(
        pool.acquire_lease(
            SimlockLeaseRequest {
                host_id,
                device_id: "iphone-16".into(),
                platform: DevicePlatform::Ios,
                thread_id: "t1".into(),
            },
            1_000
        )
        .await,
        Err(SimlockError::Refused(_))
    ));

    // Persistent policy allows lease, rejects competing thread and exceeding max_devices
    pool.set_policy(DeviceAccessPolicy::Persistent, 1_000)
        .await
        .unwrap();
    let lease = pool
        .acquire_lease(
            SimlockLeaseRequest {
                host_id,
                device_id: "iphone-16".into(),
                platform: DevicePlatform::Ios,
                thread_id: "t1".into(),
            },
            1_000,
        )
        .await
        .unwrap();
    assert_eq!(lease.expires_at_ms, 1_000 + 10 * 60_000);

    assert!(matches!(
        pool.acquire_lease(
            SimlockLeaseRequest {
                host_id,
                device_id: "iphone-16".into(),
                platform: DevicePlatform::Ios,
                thread_id: "t2".into(),
            },
            2_000
        )
        .await,
        Err(SimlockError::Conflict(_))
    ));

    // Capacity of 1 blocks a second device while first is active
    assert!(matches!(
        pool.acquire_lease(
            SimlockLeaseRequest {
                host_id,
                device_id: "pixel-9".into(),
                platform: DevicePlatform::Android,
                thread_id: "t2".into(),
            },
            2_000
        )
        .await,
        Err(SimlockError::Conflict(_))
    ));

    // After 11 minutes, first lease expires and second succeeds
    let next = pool
        .acquire_lease(
            SimlockLeaseRequest {
                host_id,
                device_id: "pixel-9".into(),
                platform: DevicePlatform::Android,
                thread_id: "t2".into(),
            },
            1_000 + 11 * 60_000,
        )
        .await
        .unwrap();
    assert_eq!(next.device_id, "pixel-9");

    // Reopen from disk retains policy, host, and active lease
    let reopened = SimlockPool::open(path).await.unwrap();
    let snap = reopened.snapshot(1_000 + 12 * 60_000).await;
    assert_eq!(snap.policy, DeviceAccessPolicy::Persistent);
    assert_eq!(snap.hosts.len(), 1);
    assert_eq!(snap.active_leases.len(), 1);
    assert_eq!(snap.active_leases[0].lease_id, next.lease_id);
}

#[tokio::test]
async fn simlock_probe_checks_live_health_endpoint() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await;
        }
    });

    let dir = bruhs_os::temp::tempdir().unwrap();
    let pool = SimlockPool::open(dir.path().join("simlock.json"))
        .await
        .unwrap();
    let host_id = Uuid::new_v4();
    pool.upsert_host(
        SimlockHostSpec {
            id: host_id,
            label: "Local Simlock".into(),
            origin: format!("http://{addr}"),
            max_devices: 2,
            lease_minutes: 30,
        },
        1_000,
    )
    .await
    .unwrap();

    let probe = pool.probe_host(host_id).await.unwrap();
    assert!(probe.reachable);
    assert_eq!(probe.status_code, Some(200));
    server.await.unwrap();
}
