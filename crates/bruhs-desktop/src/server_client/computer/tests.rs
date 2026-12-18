use super::{screencast_url, ScreencastEvent, ServerClient, ServerError};
use bruhs_models::crew::{LIVE_VIEW_NEEDS_HTTP, LIVE_VIEW_UNREACHABLE};
use bruhs_models::local_tools::{
    ComputerInput, ComputerRequest, ComputerState, Control, ScreencastClientMessage,
    ScreencastMessage, FRAME_ACK,
};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::{
    handshake::server::{Request, Response},
    Message,
};

#[tokio::test(flavor = "current_thread")]
async fn overflow_disconnects_without_sending_queued_input() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let peer = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        socket.next().await
    });
    let client = ServerClient::new(&base, &base).unwrap();
    let view = client.screencast("s").await.unwrap();
    // No yield on this single-threaded runtime until both the queue and
    // cancellation signal are ready for the socket task's first poll.
    for _ in 0..super::INPUT_QUEUE {
        view.send(ComputerInput::Text { text: "a".into() });
    }
    assert!(!view.events.is_closed());
    view.ack();
    assert!(view.events.is_closed());
    let first = tokio::time::timeout(super::REQUEST_TIMEOUT, peer)
        .await
        .expect("overflow must disconnect the peer")
        .unwrap();
    assert!(
        matches!(first, Some(Ok(Message::Close(_)) | Err(_)) | None),
        "peer received stale input: {first:?}"
    );
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn screencast_urls_swap_the_scheme_and_encode_the_session() {
    assert_eq!(
        screencast_url("http://127.0.0.1:3001/", "s 1"),
        "ws://127.0.0.1:3001/api/local-tools/browser/s%201/screencast"
    );
    assert_eq!(
        screencast_url("https://bruhs.localhost", "s"),
        "wss://bruhs.localhost/api/local-tools/browser/s/screencast"
    );
}

/// Answer one HTTP request with `status` and `body`, and hand back what
/// was asked.
async fn serve_once(
    status: &'static str,
    body: &'static str,
) -> (String, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0; 16 * 1024];
        let read = socket.read(&mut buffer).await.unwrap();
        let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        socket.write_all(reply.as_bytes()).await.unwrap();
        String::from_utf8_lossy(&buffer[..read]).into_owned()
    });
    (base, asked)
}

#[test]
fn computer_requests_go_to_the_agents_computer_route() {
    runtime().block_on(async {
        let (base, asked) = serve_once(
            "200 OK",
            r#"{"agent_id":"a b","session_id":"s","control":"owner"}"#,
        )
        .await;
        let client = ServerClient::new(&base, &base).unwrap();
        let state = client
            .computer_request("a b", &ComputerRequest::TakeControl)
            .await
            .unwrap();
        assert_eq!(state.control, Control::Owner);
        assert_eq!(state.session_id.as_deref(), Some("s"));
        let asked = asked.await.unwrap();
        assert!(
            asked.starts_with("POST /api/reactive/agents/a%20b/computer HTTP/1.1"),
            "{asked}"
        );
        assert!(asked.ends_with(r#"{"action":"take_control"}"#), "{asked}");

        let (base, asked) = serve_once("200 OK", r#"{"agent_id":"a"}"#).await;
        let client = ServerClient::new(&base, &base).unwrap();
        let state = client.computer_state("a").await.unwrap();
        assert_eq!(state.session_id, None);
        let asked = asked.await.unwrap();
        assert!(asked.starts_with("GET /api/reactive/agents/a/computer HTTP/1.1"));
    });
}

#[test]
fn the_live_view_needs_a_plain_local_address() {
    runtime().block_on(async {
        let client = ServerClient::new("https://bruhs.localhost", "http://127.0.0.1:9").unwrap();
        let error = client.screencast("s").await.err().unwrap();
        assert_eq!(error.to_string(), LIVE_VIEW_NEEDS_HTTP);
        // Nothing listens here.
        let reservation = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", reservation.local_addr().unwrap());
        drop(reservation);
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.screencast("s").await.err().unwrap();
        assert_eq!(error.to_string(), LIVE_VIEW_UNREACHABLE);
    });
}

/// A refused upgrade keeps the server's reason, as other requests do.
#[test]
fn a_refused_live_view_says_why() {
    runtime().block_on(async {
        let (base, _asked) =
            serve_once("403 Forbidden", r#"{"error":"Four live views are open."}"#).await;
        let client = ServerClient::new(&base, &base).unwrap();
        let error = client.screencast("s").await.err().unwrap();
        assert!(
            matches!(
                &error,
                ServerError::Status { code, body, .. }
                    if code.as_u16() == 403 && body.contains("Four live views")
            ),
            "{error:?}"
        );
    });
}

#[test]
fn the_live_view_reads_frames_writes_acks_and_input_and_closes_on_drop() {
    runtime().block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (path_tx, path_rx) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            #[expect(
                clippy::result_large_err,
                reason = "tungstenite's handshake callback returns its own error response"
            )]
            let heard = |request: &Request, response: Response| {
                let origin = request.headers().get("origin").cloned();
                let _ = path_tx.send((request.uri().path().to_string(), origin));
                Ok(response)
            };
            let mut socket = tokio_tungstenite::accept_hdr_async(stream, heard)
                .await
                .unwrap();
            let state = ComputerState {
                agent_id: "a".into(),
                session_id: Some("s 1".into()),
                ..ComputerState::default()
            };
            let text = serde_json::to_string(&ScreencastMessage::State(state)).unwrap();
            socket.send(Message::text(text)).await.unwrap();
            socket
                .send(Message::text(r#"{"type":"newer_message"}"#))
                .await
                .unwrap();
            socket.send(Message::binary(vec![1, 2, 3])).await.unwrap();
            let error = ScreencastMessage::Error {
                error: "Take control to use the page.".into(),
            };
            let text = serde_json::to_string(&error).unwrap();
            socket.send(Message::text(text)).await.unwrap();
            let mut heard = Vec::new();
            while let Some(Ok(message)) = socket.next().await {
                match message {
                    Message::Text(text) => heard.push(text.to_string()),
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            heard
        });
        let client = ServerClient::new(&base, &base).unwrap();
        let screencast = client.screencast("s 1").await.unwrap();
        let (path, origin) = path_rx.await.unwrap();
        assert_eq!(path, "/api/local-tools/browser/s%201/screencast");
        assert_eq!(origin, None, "a native client sends no Origin");
        let ScreencastEvent::State(state) = screencast.events.recv().await.unwrap() else {
            panic!("the state comes first");
        };
        assert_eq!(state.session_id.as_deref(), Some("s 1"));
        assert_eq!(
            screencast.events.recv().await.unwrap(),
            ScreencastEvent::Frame(vec![1, 2, 3]),
            "an unknown message is skipped"
        );
        assert_eq!(
            screencast.events.recv().await.unwrap(),
            ScreencastEvent::Error("Take control to use the page.".into())
        );
        screencast.ack();
        let input = ComputerInput::Text { text: "hi".into() };
        screencast.send(input.clone());
        drop(screencast);
        let heard = server.await.unwrap();
        let sent = serde_json::to_string(&ScreencastClientMessage::Input { input }).unwrap();
        assert_eq!(heard, [FRAME_ACK.to_string(), sent], "then it closed");
    });
}

/// The server closing ends the view with `Closed`.
#[test]
fn a_closed_live_view_says_so() {
    runtime().block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            socket.close(None).await.unwrap();
        });
        let client = ServerClient::new(&base, &base).unwrap();
        let screencast = client.screencast("s").await.unwrap();
        assert_eq!(
            screencast.events.recv().await.unwrap(),
            ScreencastEvent::Closed
        );
    });
}
