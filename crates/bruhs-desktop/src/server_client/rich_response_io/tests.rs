use super::ServerClient;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn mock_client(body: &'static str) -> (ServerClient, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = vec![0; 8192];
        let read = socket.read(&mut bytes).await.unwrap();
        let response=format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",body.len(),body);
        socket.write_all(response.as_bytes()).await.unwrap();
        String::from_utf8(bytes[..read].to_vec()).unwrap()
    });
    (
        ServerClient::new(base, "http://127.0.0.1:9").unwrap(),
        server,
    )
}

#[tokio::test]
async fn widget_state_uses_bound_key_and_typed_snapshot() {
    let (client, request) = mock_client(r#"{"custom":{"count":7}}"#).await;
    let state = client.widget_state("thread/widget").await.unwrap();
    assert_eq!(state.custom["count"], 7);
    assert!(request
        .await
        .unwrap()
        .starts_with("GET /api/agent/rich-response/state?key=thread%2Fwidget "));
    let (client, request) = mock_client("{}").await;
    client.save_widget_state("bound-key", &state).await.unwrap();
    let request = request.await.unwrap();
    assert!(request.starts_with("PUT /api/agent/rich-response/state?key=bound-key "));
    assert!(request.contains(r#""custom":{"count":7}"#));
}

#[tokio::test]
async fn explicit_remote_download_uses_the_public_download_proxy() {
    let (client, request) = mock_client("image bytes").await;
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("image.png");
    client
        .save_rich_media("https://example.com/image.png", "/project", &path)
        .await
        .unwrap();
    let request = request.await.unwrap();
    assert!(request.starts_with("POST /api/agent/rich-response/download "));
    assert!(request.contains("https://example.com/image.png"));
    assert_eq!(std::fs::read(path).unwrap(), b"image bytes");
}

#[tokio::test]
async fn reply_export_explicitly_controls_widget_state() {
    let (client, request) = mock_client("zip bytes").await;
    let directory = bruhs_os::temp::tempdir().unwrap();
    client
        .export_rich_reply(
            "Reply",
            "/project",
            &["widget-key".into()],
            true,
            false,
            &directory.path().join("response.zip"),
        )
        .await
        .unwrap();
    let request = request.await.unwrap();
    assert!(request.contains(r#""include_state":true"#));
    assert!(request.contains(r#""state_keys":["widget-key"]"#));
}

#[tokio::test]
async fn failed_download_preserves_an_existing_selected_file() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = [0; 4096];
        assert!(socket.read(&mut bytes).await.unwrap() > 0);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\nconnection: close\r\n\r\nx")
            .await
            .unwrap();
    });
    let client = ServerClient::new(base, "http://127.0.0.1:9").unwrap();
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("existing.png");
    std::fs::write(&path, b"keep existing").unwrap();
    assert!(client
        .save_rich_media("/project/image.png", "/project", &path)
        .await
        .is_err());
    server.await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"keep existing");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}
