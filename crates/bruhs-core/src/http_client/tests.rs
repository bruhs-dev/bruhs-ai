use super::*;

#[test]
fn builders_start_and_reuse_one_root_load() {
    let started = std::time::Instant::now();
    for _ in 0..8 {
        builder().build().unwrap();
    }
    let _ = client();
    #[cfg(target_os = "macos")]
    {
        let first = native_roots().as_ptr();
        assert_eq!(first, native_roots().as_ptr());
        assert!(!native_roots().is_empty());
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_shared_client_reaches_a_local_server() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = [0; 1024];
        let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut request).await;
        tokio::io::AsyncWriteExt::write_all(
            &mut socket,
            b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
        )
        .await
        .unwrap();
    });
    let body = client()
        .get(format!("http://{address}/"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, "ok");
}
