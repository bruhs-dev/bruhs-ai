use super::*;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

async fn fixture(body: Value) -> (String, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let count = socket.read(&mut buffer).await.unwrap();
            assert!(count > 0);
            bytes.extend_from_slice(&buffer[..count]);
            if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..end]);
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if bytes.len() >= end + 4 + length {
                    break;
                }
            }
        }
        let body = body.to_string();
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes()).await.unwrap();
        String::from_utf8(bytes).unwrap()
    });
    (format!("http://{address}"), task)
}

#[tokio::test]
async fn linear_http_contract_uses_graphql_variables_and_redacts_reflected_credentials() {
    let token = "fixture-key-do-not-export";
    let (origin, request) = fixture(json!({"data":{"issue":{"identifier":"ENG-42","number":42,"title":"Read an issue","description":format!("Reflected {token}"),"url":"https://linear.app/team/issue/ENG-42/read"}}})).await;
    let store = SecretStore::in_memory();
    store
        .save("/fixture", "linear", Zeroizing::new(token.into()))
        .await
        .unwrap();
    let client = crate::http_client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let config = TrackerConfig {
        provider: TrackerProvider::Linear,
        origin,
        email: String::new(),
        oauth: false,
    };
    let issue = store
        .read_tracker_issue(&client, "/fixture", &config, "linear", "ENG-42")
        .await
        .unwrap();
    assert_eq!(issue.body, "Reflected [redacted]");
    let request = request.await.unwrap();
    assert!(request.starts_with("POST /graphql HTTP/1.1"));
    assert!(request
        .to_ascii_lowercase()
        .contains(&format!("authorization: {token}")));
    let json: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(json["variables"]["id"], "ENG-42");
    assert!(!serde_json::to_string(&issue).unwrap().contains(token));
}

#[test]
fn linear_graphql_errors_are_not_silently_dropped() {
    assert!(decode_issue(
        "ENG-42",
        &json!({"data":{"issue":{}},"errors":[{"message":"denied"}]})
    )
    .is_err());
}
