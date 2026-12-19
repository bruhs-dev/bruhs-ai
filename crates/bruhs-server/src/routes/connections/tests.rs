use bruhs_core::connections::Connections;
use bruhs_models::connections::{ConnectionState, ServiceProvider};
use std::sync::Arc;

/// Serves the real router with `connections` and returns the desktop's
/// own HTTP client for it.
async fn serve(
    connections: Connections,
) -> (
    crate::desktop_server_client::ServerClient,
    tokio::task::JoinHandle<()>,
) {
    let state = Arc::new(
        bruhs_core::AppState::builder()
            .secret_store(bruhs_core::secrets::SecretStore::in_memory())
            .connections(connections)
            .build(),
    );
    let config =
        crate::config::Config::from_settings(crate::config::Settings { port: Some("0") }).unwrap();
    let app = crate::router(crate::config::ServerState {
        app: state,
        config: Arc::new(config),
        updates: bruhs_core::updates::UpdateChecker::new(bruhs_core::updates::BuildInfo::new(
            "", "", "unused",
        )),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (
        crate::desktop_server_client::ServerClient::new(&base, &base).unwrap(),
        server,
    )
}

#[tokio::test]
async fn lists_every_mail_account_and_finds_each_by_its_mailbox() {
    let provider = ServiceProvider::Gmail;
    let connections = Connections::test_connected(provider, "first-token").await;
    connections
        .test_add_account(
            provider,
            "second-token",
            "second-connection",
            "second-subject",
            "second@example.test",
        )
        .await;
    let (client, server) = serve(connections).await;

    let rows = client.connections().await.unwrap();
    let gmail: Vec<_> = rows.iter().filter(|row| row.provider == provider).collect();
    assert_eq!(gmail.len(), 2);
    assert!(gmail
        .iter()
        .all(|row| row.state == ConnectionState::Connected && row.mailbox_id.is_some()));
    assert!(rows
        .iter()
        .any(|row| row.provider == ServiceProvider::Outlook && row.id.is_none()));
    let public = serde_json::to_string(&rows).unwrap();
    assert!(!public.contains("first-token") && !public.contains("second-token"));

    let second = gmail
        .iter()
        .find(|row| row.id.as_deref() == Some("second-connection"))
        .unwrap();
    let found = client
        .mail_connection(provider, second.mailbox_id.as_deref())
        .await
        .unwrap();
    assert_eq!(found.id.as_deref(), Some("second-connection"));
    assert_eq!(found.account.as_deref(), Some("second@example.test"));
    // Without a mailbox: the provider's first connected account.
    let first = client.mail_connection(provider, None).await.unwrap();
    assert_eq!(first.id.as_deref(), Some("synthetic-connection"));
    // A mailbox no account reads: an empty row.
    let none = client
        .mail_connection(provider, Some("mailbox-v1-unknown"))
        .await
        .unwrap();
    assert_eq!(none.id, None);
    assert_eq!(none.state, ConnectionState::Disconnected);
    server.abort();
}
