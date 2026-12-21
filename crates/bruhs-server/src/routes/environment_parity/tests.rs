use super::*;
use axum::{
    http::StatusCode,
    routing::{delete, post, put},
    Router,
};
use bruhs_models::environment_parity::{
    DeviceAccessPolicy, HoldWebhookRequest, SimlockLeaseRequest,
};
use bruhs_models::local_tools::DevicePlatform;

async fn start_server(
    mailbox: RelayMailbox,
    pool: SimlockPool,
) -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/api/relay", put(relay_update))
        .route("/api/relay/webhooks/flush", post(relay_flush_webhooks))
        .route("/api/local-tools/devices/policy", put(simlock_set_policy))
        .route(
            "/api/local-tools/devices/simlock/hosts",
            post(simlock_upsert_host),
        )
        .route(
            "/api/local-tools/devices/simlock/hosts/{id}",
            delete(simlock_remove_host),
        )
        .route(
            "/api/local-tools/devices/simlock/hosts/{id}/probe",
            post(simlock_probe_host),
        )
        .route(
            "/api/local-tools/devices/simlock/leases/{id}",
            delete(simlock_release_lease),
        )
        .layer(Extension(mailbox))
        .layer(Extension(pool));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn relay_and_simlock_http_routes_work_end_to_end() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mailbox = RelayMailbox::open(dir.path().join("relay.json"))
        .await
        .unwrap();
    let pool = SimlockPool::open(dir.path().join("simlock.json"))
        .await
        .unwrap();
    let (base, server) = start_server(mailbox.clone(), pool.clone()).await;
    let client = bruhs_core::http_client::builder()
        .no_proxy()
        .build()
        .unwrap();

    // 1. Relay config, then a held webhook flushes.
    let resp = client
        .put(format!("{base}/api/relay"))
        .json(&serde_json::json!({
            "enabled": true,
            "relay_url": "https://relay.bruhs.example",
            "environment_label": "Studio",
            "publish_agent_activity": true,
            "preview_tunnel": true,
            "require_device_approval": true,
            "hold_webhooks_while_offline": true,
            "max_hold_hours": 12
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let held = mailbox
        .hold_webhook(
            HoldWebhookRequest {
                task_id: "t-1".into(),
                delivery_key: "gh-123".into(),
                uri: "/api/reactive/tasks/t-1/hook".into(),
                headers: Default::default(),
                query: Default::default(),
                body: "{\"event\":\"push\"}".into(),
            },
            now_ms(),
        )
        .await
        .unwrap();
    assert_eq!(held.delivery_key, "gh-123");

    let resp = client
        .post(format!("{base}/api/relay/webhooks/flush"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let flushed: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(flushed["flushed"], 1);
    assert_eq!(flushed["remaining"], 0);

    // 2. Simlock durable policy + host, then a live lease's release.
    let resp = client
        .put(format!("{base}/api/local-tools/devices/policy"))
        .json(&serde_json::json!({ "policy": DeviceAccessPolicy::Persistent }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let host_id = Uuid::new_v4();
    let resp = client
        .post(format!("{base}/api/local-tools/devices/simlock/hosts"))
        .json(&serde_json::json!({
            "id": host_id,
            "label": "Mac Mini Pool",
            "origin": "http://127.0.0.1:4700",
            "max_devices": 2,
            "lease_minutes": 30
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let snap: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(snap["hosts"].as_array().unwrap().len(), 1);

    let lease = pool
        .acquire_lease(
            SimlockLeaseRequest {
                host_id,
                device_id: "sim-iphone-16".into(),
                platform: DevicePlatform::Ios,
                thread_id: "thread-42".into(),
            },
            now_ms(),
        )
        .await
        .unwrap();

    let resp = client
        .delete(format!(
            "{base}/api/local-tools/devices/simlock/leases/{}",
            lease.lease_id
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let rel: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(rel["released"], true);

    server.abort();
}

#[tokio::test]
async fn apple_devices_reads_the_simlock_pool_only_for_the_local_owner() {
    use std::sync::Arc;
    let directory = bruhs_os::temp::tempdir().unwrap();
    let pool = SimlockPool::open(directory.path().join("simlock.json"))
        .await
        .unwrap();
    let spec = SimlockHostSpec {
        label: "Orchard".into(),
        origin: "https://orchard.invalid".into(),
        ..Default::default()
    };
    let snapshot = pool.upsert_host(spec, now_ms()).await.unwrap();
    let config =
        crate::config::Config::from_settings(crate::config::Settings { port: Some("0") }).unwrap();
    let headers = config.access.owner_headers();
    let app = crate::router(crate::config::ServerState {
        app: Arc::new(
            bruhs_core::AppState::builder()
                .secret_store(bruhs_core::secrets::SecretStore::in_memory())
                .connections(bruhs_core::connections::Connections::in_memory())
                .build(),
        ),
        config: Arc::new(config),
        updates: bruhs_core::updates::UpdateChecker::new(bruhs_core::updates::BuildInfo::new(
            "", "", "unused",
        )),
    })
    .layer(Extension(pool));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/api/local-tools/devices/policy",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = bruhs_core::http_client::builder()
        .no_proxy()
        .build()
        .unwrap();
    let owner = client
        .get(&url)
        .headers(headers.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(
        owner.status(),
        StatusCode::OK,
        "missing owner device snapshot"
    );
    assert_eq!(owner.headers()["cache-control"], "no-store");
    assert_eq!(owner.json::<SimlockPoolSnapshot>().await.unwrap(), snapshot);
    for denied in [
        client.get(&url),
        client
            .get(&url)
            .headers(headers.clone())
            .header("origin", "http://localhost:3000"),
        client
            .get(&url)
            .headers(headers)
            .header("x-bruhs-verification-browser", "1"),
    ] {
        let reply = denied.send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::FORBIDDEN);
        assert!(!reply.text().await.unwrap().contains("Orchard"));
    }
    server.abort();
}
