/// The desktop talks to the capture daemon directly, so it must send the
/// daemon's per-launch bearer token, read from the token file.
#[test]
fn capture_requests_carry_the_daemon_token() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let token_file = std::env::temp_dir().join(format!(
        "bruhs-desktop-token-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let token = "d".repeat(64);
    std::fs::write(&token_file, &token).unwrap();
    let heads = runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let daemon = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let mut heads = Vec::new();
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0; 16 * 1024];
                let read = socket.read(&mut buffer).await.unwrap();
                heads.push(String::from_utf8_lossy(&buffer[..read]).to_lowercase());
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
                    )
                    .await
                    .unwrap();
            }
            heads
        });
        let client = super::ServerClient::new("http://127.0.0.1:9", &daemon)
            .unwrap()
            .with_capture_token_file(Some(token_file.clone()));
        client
            .capture_start(super::CaptureStartBody {
                audio_mode: None,
                transcription: None,
                meeting_id: "m-1".parse().unwrap(),
                started_at_ms: bruhs_models::time::EpochMs::new(1).unwrap(),
                model: None,
                live_model: None,
                subspeaker_enabled: None,
                cross_meeting_linking_auto: None,
                cross_meeting_linking_threshold: None,
                max_speakers: None,
                video_ocr_enabled: None,
            })
            .await
            .unwrap();
        client.capture_stop().await.unwrap();
        server.await.unwrap()
    });
    std::fs::remove_file(&token_file).unwrap();
    assert!(heads[0].starts_with("post /capture/start "), "{}", heads[0]);
    assert!(heads[1].starts_with("post /capture/stop "), "{}", heads[1]);
    for head in heads {
        assert!(
            head.contains(&format!("authorization: bearer {token}")),
            "{head}"
        );
    }
}

#[test]
fn local_focus_never_uses_remote_dns_credentials_or_base_paths() {
    for base in [
        "https://remote.test",
        "http://localhost:3001",
        "http://127.0.0.1:3001/private",
        "http://user@127.0.0.1:3001",
        "http://127.0.0.1:3001?token=x",
    ] {
        let client = super::ServerClient::new(base, "http://127.0.0.1:9").unwrap();
        assert!(client.local_context_url("meeting").is_err(), "{base}");
    }
    for base in ["http://127.0.0.1:3001", "http://[::1]:3001"] {
        let client = super::ServerClient::new(base, "http://127.0.0.1:9").unwrap();
        assert_eq!(
            client.local_context_url("private/id").unwrap().path(),
            "/api/meetings/private%2Fid/local-focus"
        );
    }
}

#[test]
fn local_focus_does_not_follow_redirects_or_expose_the_status_body() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    runtime().block_on(async {
            let canary = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let destination = format!("http://{}/private-sentinel", canary.local_addr().unwrap());
            let (stop, stopped) = tokio::sync::oneshot::channel();
            let canary_task = tokio::spawn(async move {
                tokio::select! {
                    _ = stopped => false,
                    accepted = canary.accept() => {
                        let (mut socket, _) = accepted.unwrap();
                        socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]").await.unwrap();
                        true
                    }
                }
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let origin = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let mut reader = tokio::io::BufReader::new(socket);
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).await.unwrap() > 0);
                    let end = line == "\r\n";
                    head.push_str(&line);
                    if end { break; }
                }
                let head = head.to_ascii_lowercase();
                assert!(head.starts_with("get /api/meetings/private%2fid/local-focus http/1.1\r\n"));
                assert!(head.contains("\r\nx-bruhs-local-context: 1\r\n"));
                assert!(!head.contains("\r\norigin:"));
                assert!(!head.contains("\r\nauthorization:"));
                reader.into_inner().write_all(format!("HTTP/1.1 302 Found\r\nlocation: {destination}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes()).await.unwrap();
            });
            let client = ServerClient::new(&base, &base).unwrap();
            let error = client.list_local_focus("private/id").await.unwrap_err();
            assert_eq!(error.to_string(), "Local context request → 302");
            assert!(matches!(error, ServerError::Status { code, body, .. } if code.as_u16() == 302 && body.is_empty()));
            origin.await.unwrap();
            stop.send(()).unwrap();
            assert!(!canary_task.await.unwrap(), "private redirect target was reached");
        });
}

#[test]
fn local_focus_can_retry_after_status_decode_and_connection_close_errors() {
    runtime().block_on(async {
            let base = serve(vec![("503 Unavailable", "private body sentinel"), ("200 OK", "{}"), ("200 OK", "[]")]).await;
            let client = ServerClient::new(&base, &base).unwrap();
            let error = client.list_local_focus("private/id").await.unwrap_err();
            assert_eq!(error.to_string(), "Local context request → 503");
            assert!(matches!(error, ServerError::Status { code, body, .. } if code.as_u16() == 503 && body.is_empty()));
            let error = client.list_local_focus("private/id").await.unwrap_err();
            assert_eq!(error.to_string(), "Local context request: unexpected response");
            assert!(matches!(error, ServerError::Decode { source, .. } if source.url().is_none()));
            assert!(client.list_local_focus("private/id").await.unwrap().is_empty());
        });
}

#[test]
fn local_focus_can_retry_after_a_redacted_transport_failure() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    runtime().block_on(async {
            let reservation = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = reservation.local_addr().unwrap();
            drop(reservation);
            let base = format!("http://{address}");
            let client = ServerClient::new(&base, &base).unwrap();
            let error = client.list_local_focus("private/id").await.unwrap_err();
            assert!(matches!(error, ServerError::Transport { request, source } if request == "Local context request" && source.url().is_none()));
            let listener = tokio::net::TcpListener::bind(address).await.unwrap();
            let server = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let mut reader = tokio::io::BufReader::new(socket);
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).await.unwrap() > 0);
                    if line == "\r\n" { break; }
                }
                reader.into_inner().write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]").await.unwrap();
            });
            assert!(client.list_local_focus("private/id").await.unwrap().is_empty());
            server.await.unwrap();
        });
}
use super::{normalize_base, ServerClient, ServerError, SseParser, SSE_MAX_EVENT_BYTES};

/// Serve one canned HTTP reply per connection, `replies` times.
async fn serve(replies: Vec<(&'static str, &'static str)>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        for (status, body) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0; 16 * 1024];
            let _read = socket.read(&mut buffer).await.unwrap();
            let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    base
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn project_run_status_uses_the_latest_started_handoff_for_the_exact_task() {
    runtime().block_on(async {
            let base = serve(vec![
                ("200 OK", r#"[
                    {"id":"unrelated","item_id":"another","title":"Check","created_at":5,"task_id":"other"},
                    {"id":"draft","item_id":"mine","title":"Check","created_at":4,"task_id":null},
                    {"id":"latest","item_id":"mine","title":"Check","created_at":3,"task_id":"run"},
                    {"id":"old","item_id":"mine","title":"Check","created_at":1,"task_id":"prior"}
                ]"#),
                ("200 OK", r#"{"revision":1,"cards":[{
                    "id":"run","title":"Check","lane":"building",
                    "status":{"label":"Working","tone":"info","busy":true},
                    "project_path":"/repo","pulls":[],"model":"test","model_label":"Test",
                    "relationship":"root","children":0,"active_children":0,
                    "verifications":0,"approvals":0,"archived":false,"updated_at":3
                }]}"#),
                ("200 OK", "[]"),
            ]).await;
            let client = ServerClient::new(&base, &base).unwrap();
            let (id, label) = client.latest_work_item_run("mine").await.unwrap().unwrap();
            assert_eq!(id.to_string(), "latest");
            assert_eq!(label, "Working · /repo");
            assert_eq!(client.latest_work_item_run("mine").await.unwrap(), None);
        });
}

#[test]
fn a_failure_status_is_typed_and_never_shows_the_body() {
    runtime().block_on(async {
        let base = serve(vec![(
            "500 Internal Server Error",
            "secret stack trace /Users/me/private",
        )])
        .await;
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.fetch_meetings().await.unwrap_err();
        assert!(!error.is_transport());
        assert!(matches!(
            &error,
            ServerError::Status { code, body, .. }
                if code.as_u16() == 500 && body.contains("stack trace")
        ));
        assert_eq!(error.to_string(), "GET /api/meetings → 500");
    });
}

/// `/api/capture/status` is 502 when the daemon refused the server's
/// token; the hub tells that apart from a stopped daemon.
#[test]
fn a_capture_status_bad_gateway_is_recognized() {
    runtime().block_on(async {
        let base = serve(vec![(
            "502 Bad Gateway",
            r#"{"error":"capture daemon rejected the server's token"}"#,
        )])
        .await;
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.fetch_capture_status().await.unwrap_err();
        assert!(error.is_bad_gateway(), "{error:?}");
        assert!(!error.is_transport());
        assert!(!error.is_not_found());
    });
}

#[test]
fn not_found_means_missing_not_failed() {
    runtime().block_on(async {
        let base = serve(vec![("404 Not Found", "{}"), ("404 Not Found", "{}")]).await;
        let client = ServerClient::new(&base, &base).unwrap();
        assert!(client.get_meeting("gone").await.unwrap().is_none());
        assert!(client
            .summary_generation("gone", "request")
            .await
            .unwrap()
            .is_none());
    });
}

#[test]
fn an_unexpected_body_is_a_decode_error_and_no_answer_is_transport() {
    runtime().block_on(async {
        let base = serve(vec![("200 OK", "{\"not\": \"a list\"}")]).await;
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.fetch_meetings().await.unwrap_err();
        assert!(matches!(error, ServerError::Decode { .. }), "{error:?}");

        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let client = ServerClient::new(&closed, &closed).unwrap();
        let error = client.fetch_meetings().await.unwrap_err();
        assert!(error.is_transport(), "{error:?}");
    });
}

#[test]
fn an_unavailable_client_fails_every_request_without_sending() {
    let error = ServerError::Client(std::sync::Arc::new(
        runtime().block_on(reqwest::get("not a url")).unwrap_err(),
    ));
    let client = ServerClient::unavailable(&error);
    let result = runtime().block_on(client.fetch_meetings());
    assert!(matches!(result, Err(ServerError::Client(_))));
}

#[test]
fn undecodable_stream_events_are_reported_once_per_connection() {
    use super::SseMessage;
    #[derive(serde::Deserialize, Debug, PartialEq)]
    struct Event {
        kind: String,
    }
    runtime().block_on(async {
        let base = serve(vec![(
            "200 OK",
            "data: {\"kind\":\"a\"}\n\ndata: not json\n\ndata: [1]\n\ndata: {\"kind\":\"b\"}\n\n",
        )])
        .await;
        let client = ServerClient::new(&base, &base).unwrap();
        let resp = client.http().unwrap().get(&base).send().await.unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SseMessage<Event>>();
        let tx = tx.into();
        let mut backoff = 0;
        ServerClient::read_sse(resp, "/stream", &tx, &mut backoff)
            .await
            .unwrap();
        drop(tx);
        let mut seen = Vec::new();
        while let Some(message) = rx.recv().await {
            seen.push(match message {
                SseMessage::Event(event) => event.kind,
                SseMessage::Undecodable => "undecodable".into(),
                SseMessage::Disconnected => "disconnected".into(),
            });
        }
        assert_eq!(seen, ["a", "undecodable", "b"]);
    });
}

#[test]
fn sse_parser_refuses_an_unbounded_line_or_event() {
    let mut parser = SseParser::default();
    let long_line = vec![b'x'; SSE_MAX_EVENT_BYTES + 1];
    assert!(parser.push(&long_line).is_err());

    let mut parser = SseParser::default();
    let chunk = format!("data: {}\n", "y".repeat(SSE_MAX_EVENT_BYTES / 2 + 1));
    assert!(parser.push(chunk.as_bytes()).is_ok());
    assert!(
        parser.push(chunk.as_bytes()).is_err(),
        "one event's data lines add up"
    );
}

#[test]
fn sse_parser_splits_events_and_joins_multiline_data() {
    let mut parser = SseParser::default();
    let first = parser
        .push(b": heartbeat\ndata: {\"kind\":\"a\"}\n\nevent: x\ndata: 1\ndata: 2\n\ndata: partial")
        .unwrap();
    assert_eq!(
        first,
        vec!["{\"kind\":\"a\"}".to_string(), "1\n2".to_string()]
    );
    let second = parser.push(b" tail\r\n\r\n").unwrap();
    assert_eq!(second, vec!["partial tail".to_string()]);
    assert!(parser.push(b"\n\n").unwrap().is_empty());
}

#[test]
fn base_urls_drop_trailing_slashes() {
    assert_eq!(normalize_base("http://x:1/ "), "http://x:1");
    assert_eq!(normalize_base("http://x:1"), "http://x:1");
}

#[test]
fn sse_parser_preserves_unicode_at_every_network_split() {
    let frame = "data: {\"text\":\"café 🦀 — 你好\"}\r\n\r\n";
    for split in 0..=frame.len() {
        let mut parser = SseParser::default();
        let mut events = parser.push(&frame.as_bytes()[..split]).unwrap();
        events.extend(parser.push(&frame.as_bytes()[split..]).unwrap());
        assert_eq!(
            events,
            ["{\"text\":\"café 🦀 — 你好\"}"],
            "split at byte {split}"
        );
    }
}

#[test]
fn sse_parser_preserves_multiline_unicode_received_one_byte_at_a_time() {
    let mut parser = SseParser::default();
    let mut events = Vec::new();
    for byte in ": heartbeat\ndata: 日本語\ndata: 👩🏽‍💻\n\n".as_bytes() {
        events.extend(parser.push(std::slice::from_ref(byte)).unwrap());
    }
    assert_eq!(events, ["日本語\n👩🏽‍💻"]);
}
