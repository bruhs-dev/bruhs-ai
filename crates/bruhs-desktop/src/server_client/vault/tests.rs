use super::{vault_check_path, vault_entry_path, ServerClient};
use bruhs_models::vault::{
    CredentialScope, VaultCreate, VaultSecretInput, DUPLICATE_NAME, VAULT_FAILED, VAULT_UNREACHABLE,
};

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
fn vault_paths_escape_ids() {
    assert_eq!(vault_entry_path("v1 a"), "/api/vault/v1%20a");
    assert_eq!(vault_entry_path("a/b?c"), "/api/vault/a%2Fb%3Fc");
    assert_eq!(vault_check_path("x"), "/api/vault/x/check");
}

#[test]
fn an_older_server_answers_not_found() {
    runtime().block_on(async {
        let (base, _server) = serve(vec![("404 Not Found", String::new())]).await;
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.vault_listing().await.unwrap_err();
        assert!(error.is_not_found(), "{error:?}");
    });
}

#[test]
fn calls_send_their_routes_and_show_only_the_servers_sentence() {
    let canary = format!("canary-{}", bruhs_models::Uuid::new_v4());
    let refused = serde_json::json!({ "error": DUPLICATE_NAME }).to_string();
    let gone = r#"<html>proxy page</html>"#.to_string();
    let requests = runtime().block_on(async {
        let (base, server) = serve(vec![
            ("400 Bad Request", refused),
            ("204 No Content", String::new()),
            ("500 Internal Server Error", gone),
        ])
        .await;
        let client = ServerClient::new(&base, &base).unwrap();
        let create = VaultCreate {
            name: "Deploy".into(),
            scope: CredentialScope::Global,
            secret: VaultSecretInput::Value {
                value: Some(canary.clone()),
            },
        };
        let error = client.create_vault_entry(&create).await.unwrap_err();
        drop(create);
        assert_eq!(error.vault_message(), DUPLICATE_NAME);
        assert!(!format!("{error} {error:?}").contains(&canary));
        client.delete_vault_entry("v1-a b").await.unwrap();
        let error = client.check_vault_entry("v1-a").await.unwrap_err();
        assert_eq!(error.vault_message(), VAULT_FAILED);
        server.await.unwrap()
    });
    assert!(
        requests[0].starts_with("POST /api/vault HTTP/1.1"),
        "{}",
        requests[0]
    );
    assert!(!requests[0].to_lowercase().contains("\r\norigin:"));
    assert!(requests[1].starts_with("DELETE /api/vault/v1-a%20b HTTP/1.1"));
    assert!(requests[2].starts_with("POST /api/vault/v1-a/check HTTP/1.1"));
}

#[test]
fn only_the_vault_routes_fixed_refusals_are_shown() {
    let status = |code: u16, body: &str| super::ServerError::Status {
        request: "GET /api/vault".into(),
        code: reqwest::StatusCode::from_u16(code).unwrap(),
        body: body.into(),
    };
    let sentence = |text: &str| serde_json::json!({ "error": text }).to_string();
    assert_eq!(
        status(409, &sentence(DUPLICATE_NAME)).vault_message(),
        DUPLICATE_NAME
    );
    let keychain = "Could not access the OS credential store. Unlock it and retry.";
    assert_eq!(status(503, &sentence(keychain)).vault_message(), keychain);
    // A 500 can carry any internal text; it never reaches the page.
    assert_eq!(
        status(500, &sentence("snapshot failed: /private/path")).vault_message(),
        VAULT_FAILED
    );
    assert_eq!(
        status(413, "length limit exceeded").vault_message(),
        VAULT_FAILED
    );
    runtime().block_on(async {
        let client = ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap();
        let error = client.vault_listing().await.unwrap_err();
        assert!(error.is_transport());
        assert_eq!(error.vault_message(), VAULT_UNREACHABLE);
        // Rereview M5: a change with no answer may still have landed.
        assert!(error.vault_may_have_landed());
    });
    // An answered failure changed nothing.
    assert!(!status(409, &sentence(DUPLICATE_NAME)).vault_may_have_landed());
    assert!(!status(503, "").vault_may_have_landed());
}
