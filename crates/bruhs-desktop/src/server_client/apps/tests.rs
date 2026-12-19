use super::{app_account_path, app_test_path, ServerClient};
use bruhs_models::apps::AppConnect;
use bruhs_models::crew::{AppGrant, CREW_PROTOCOL};
use bruhs_models::vault::{CredentialScope, VAULT_FAILED};

/// Serve one canned reply per connection and hand back each request.
async fn serve(
    replies: Vec<(&'static str, String)>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (status, body) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0; 16 * 1024];
            let read = socket.read(&mut buffer).await.unwrap();
            requests.push(String::from_utf8_lossy(&buffer[..read]).into_owned());
            let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
        requests
    });
    (base, server)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn app_paths_escape_ids() {
    assert_eq!(app_account_path("v1 a"), "/api/apps/accounts/v1%20a");
    assert_eq!(app_account_path("a/b?c"), "/api/apps/accounts/a%2Fb%3Fc");
    assert_eq!(app_test_path("x"), "/api/apps/accounts/x/test");
}

#[test]
fn an_older_server_answers_not_found() {
    runtime().block_on(async {
        let (base, _server) = serve(vec![("404 Not Found", String::new())]).await;
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.apps_listing().await.unwrap_err();
        assert!(error.is_not_found(), "{error:?}");
    });
}

/// Each call sends its route; a refused token's test is a 200 with
/// `ok: false`; the token never appears in an error.
#[test]
fn calls_send_their_routes_and_never_echo_the_token() {
    let canary = format!("canary-{}", bruhs_models::Uuid::new_v4());
    let listing = serde_json::json!({ "accounts": [], "protocol": CREW_PROTOCOL }).to_string();
    let refused =
        serde_json::json!({ "ok": false, "message": "GitHub refused the token." }).to_string();
    let requests = runtime().block_on(async {
        let (base, server) = serve(vec![
            ("200 OK", listing),
            ("500 Internal Server Error", format!("echo {canary}")),
            ("200 OK", refused),
            ("200 OK", "{}".into()),
        ])
        .await;
        let client = ServerClient::new(&base, &base).unwrap();
        let listing = client.apps_listing().await.unwrap();
        assert_eq!(listing.protocol, CREW_PROTOCOL);
        let connect = AppConnect {
            app: "github".into(),
            name: None,
            scope: CredentialScope::Global,
            params: std::collections::BTreeMap::new(),
            token: canary.clone(),
            key: None,
        };
        let error = client.connect_app(&connect).await.unwrap_err();
        drop(connect);
        assert_eq!(error.vault_message(), VAULT_FAILED);
        assert!(!error.vault_message().contains(&canary));
        assert!(!error.to_string().contains(&canary));
        let tested = client.test_app_account("v1-a").await.unwrap();
        assert!(!tested.ok);
        let grant = AppGrant::Token {
            entry_id: "v1-a".into(),
        };
        client.set_app_grant("ash", &grant, true).await.unwrap();
        server.await.unwrap()
    });
    assert!(requests[0].starts_with("GET /api/apps HTTP/1.1"));
    assert!(requests[1].starts_with("POST /api/apps/accounts HTTP/1.1"));
    assert!(!requests[1].to_lowercase().contains("\r\norigin:"));
    assert!(requests[2].starts_with("POST /api/apps/accounts/v1-a/test HTTP/1.1"));
    assert!(requests[3].starts_with("POST /api/reactive/commands HTTP/1.1"));
    assert!(
        requests[3].contains(r#""action":"set_app_grant""#),
        "{}",
        requests[3]
    );
}
