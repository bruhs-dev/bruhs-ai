use super::*;

async fn read(socket: &mut WebSocketStream<tokio::net::TcpStream>) -> Value {
    serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap()
}

async fn write(socket: &mut WebSocketStream<tokio::net::TcpStream>, value: Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

#[tokio::test]
async fn protects_descendants_before_resume_and_kills_browser_on_disconnect() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (configured_tx, configured_rx) = oneshot::channel();
    let (close_tx, close_rx) = oneshot::channel();
    let fixture = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let root = read(&mut socket).await;
        assert_eq!(root["method"], "Target.setAutoAttach");
        assert_eq!(root["params"]["waitForDebuggerOnStart"], true);
        write(&mut socket, json!({"method":"Target.attachedToTarget","params":{"sessionId":"page-session","targetInfo":{"targetId":"initial","type":"page"},"waitingForDebugger":false}})).await;
        write(&mut socket, json!({"id":root["id"],"result":{}})).await;
        write(&mut socket, json!({"method":"Target.attachedToTarget","params":{"sessionId":"service-session","targetInfo":{"targetId":"service","type":"service_worker"},"waitingForDebugger":true}})).await;
        let mut commands: HashMap<String, Vec<String>> = HashMap::new();
        let mut deferred = Vec::new();
        for _ in 0..11 {
            let request = read(&mut socket).await;
            let session = request["sessionId"].as_str().unwrap();
            let method = request["method"].as_str().unwrap();
            commands
                .entry(session.into())
                .or_default()
                .push(method.into());
            if method == "Network.setExtraHTTPHeaders" {
                assert_eq!(
                    request["params"]["headers"]["x-bruhs-verification-browser"],
                    "1"
                );
            }
            if method == "Target.setAutoAttach" {
                assert_eq!(request["params"]["waitForDebuggerOnStart"], true);
                if session == "page-session" {
                    write(&mut socket, json!({"sessionId":"page-session","method":"Target.attachedToTarget","params":{"sessionId":"worker-session","targetInfo":{"targetId":"child","type":"worker"},"waitingForDebugger":true}})).await;
                }
            }
            if session == "service-session" {
                if method != "Runtime.runIfWaitingForDebugger" {
                    deferred.push(request);
                    continue;
                }
                for request in deferred.drain(..) {
                    write(
                        &mut socket,
                        json!({"id":request["id"],"sessionId":"service-session","result":{}}),
                    )
                    .await;
                }
            }
            write(
                &mut socket,
                json!({"id":request["id"],"sessionId":request["sessionId"],"result":{}}),
            )
            .await;
        }
        for session in ["page-session", "worker-session"] {
            assert_eq!(
                commands[session],
                [
                    "Network.enable",
                    "Network.setExtraHTTPHeaders",
                    "Target.setAutoAttach",
                    "Runtime.runIfWaitingForDebugger"
                ]
            );
        }
        assert_eq!(
            commands["service-session"],
            [
                "Network.enable",
                "Network.setExtraHTTPHeaders",
                "Runtime.runIfWaitingForDebugger"
            ]
        );
        configured_tx.send(()).unwrap();
        close_rx.await.unwrap();
        socket.close(None).await.unwrap();
    });
    let child = Arc::new(Mutex::new(
        tokio::process::Command::new("/bin/sleep")
            .arg("60")
            .kill_on_drop(true)
            .spawn()
            .unwrap(),
    ));
    let mut guard = BrowserGuard::start(
        &format!("ws://{address}"),
        "initial",
        child.clone(),
        ProcessPolicy::default(),
        false,
    )
    .await
    .unwrap();
    configured_rx.await.unwrap();
    guard.check().unwrap();
    assert!(child.lock().await.try_wait().unwrap().is_none());
    close_tx.send(()).unwrap();
    guard.failure.changed().await.unwrap();
    assert!(guard.check().is_err());
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while child.lock().await.try_wait().unwrap().is_none() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    fixture.await.unwrap();
}

#[tokio::test]
async fn rejected_protection_never_resumes_a_target() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let root = read(&mut socket).await;
        write(&mut socket, json!({"method":"Target.attachedToTarget","params":{"sessionId":"page-session","targetInfo":{"targetId":"initial","type":"page"},"waitingForDebugger":false}})).await;
        write(&mut socket, json!({"id":root["id"],"result":{}})).await;
        let request = read(&mut socket).await;
        assert_eq!(request["method"], "Network.enable");
        write(&mut socket, json!({"id":request["id"],"sessionId":"page-session","error":{"code":-32601,"message":"Unsupported domain"}})).await;
        while let Some(Ok(Message::Text(message))) = socket.next().await {
            let value: Value = serde_json::from_str(&message).unwrap();
            assert_ne!(value["method"], "Runtime.runIfWaitingForDebugger");
        }
    });
    let child = Arc::new(Mutex::new(
        tokio::process::Command::new("/bin/sleep")
            .arg("60")
            .kill_on_drop(true)
            .spawn()
            .unwrap(),
    ));
    assert!(BrowserGuard::start(
        &format!("ws://{address}"),
        "initial",
        child.clone(),
        ProcessPolicy::default(),
        false
    )
    .await
    .is_err());
    assert!(child.lock().await.try_wait().unwrap().is_some());
    fixture.await.unwrap();
}

#[tokio::test]
async fn a_bruh_browser_denies_downloads_before_any_target_resumes() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut methods = Vec::new();
        loop {
            let request = read(&mut socket).await;
            let method = request["method"].as_str().unwrap().to_owned();
            if method == "Browser.setDownloadBehavior" {
                assert!(
                    request.get("sessionId").is_none(),
                    "the browser-level session"
                );
                assert_eq!(request["params"], json!({"behavior":"deny"}));
            }
            if method == "Target.setAutoAttach" && request.get("sessionId").is_none() {
                write(&mut socket, json!({"method":"Target.attachedToTarget","params":{"sessionId":"page-session","targetInfo":{"targetId":"initial","type":"page"},"waitingForDebugger":true}})).await;
            }
            write(
                &mut socket,
                json!({"id":request["id"],"sessionId":request["sessionId"],"result":{}}),
            )
            .await;
            methods.push(method.clone());
            if method == "Runtime.runIfWaitingForDebugger" {
                break;
            }
        }
        assert_eq!(methods[0], "Browser.setDownloadBehavior");
        assert_eq!(methods[1], "Target.setAutoAttach");
        while socket.next().await.is_some() {}
    });
    let child = Arc::new(Mutex::new(
        tokio::process::Command::new("/bin/sleep")
            .arg("60")
            .kill_on_drop(true)
            .spawn()
            .unwrap(),
    ));
    let mut guard = BrowserGuard::start(
        &format!("ws://{address}"),
        "initial",
        child.clone(),
        ProcessPolicy::default(),
        true,
    )
    .await
    .unwrap();
    guard.check().unwrap();
    guard.disarm().await;
    drop(guard);
    child.lock().await.kill().await.unwrap();
    fixture.await.unwrap();
}
