use super::*;
use bruhs_models::logic::keybindings::Keybinding;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Host {
    connection: Connection,
    requests: Arc<Mutex<Vec<String>>>,
    _directory: bruhs_os::temp::TempDir,
}

fn reply(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn rules(editable: bool) -> String {
    serde_json::json!({"editable": editable, "rules": [rule("alt+8")]}).to_string()
}

fn rule(key: &str) -> Keybinding {
    Keybinding {
        key: key.into(),
        command: "branch.menu".into(),
        when: None,
    }
}

impl Host {
    fn new(name: &str, replies: Vec<String>) -> Self {
        let directory = bruhs_os::temp::tempdir_in("/tmp").expect("directory");
        let socket = directory.path().join("api");
        let listener = tokio::net::UnixListener::bind(&socket).expect("listener");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        tokio::spawn(async move {
            for reply in replies {
                let (mut stream, _) = listener.accept().await.expect("accept");
                let mut received = Vec::new();
                loop {
                    let mut chunk = [0; 4096];
                    let read = stream.read(&mut chunk).await.expect("request");
                    received.extend_from_slice(&chunk[..read]);
                    let text = String::from_utf8_lossy(&received);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                        .map_or(0, |(_, value)| value.trim().parse().expect("length"));
                    if body.len() >= length {
                        break;
                    }
                }
                let text = String::from_utf8(received).expect("request text");
                assert!(text.contains(&format!("Bearer {TOKEN}")));
                let line = text.lines().next().expect("request line");
                log.lock().expect("log").push(line.replace(" HTTP/1.1", ""));
                stream.write_all(reply.as_bytes()).await.expect("reply");
            }
        });
        Self {
            connection: Connection {
                name: name.into(),
                endpoint: connection::endpoint("", true).expect("endpoint"),
                token: TOKEN.to_owned().into(),
                tunnel: Some(Some(socket)),
            },
            requests,
            _directory: directory,
        }
    }

    fn requests(&self) -> Vec<String> {
        std::mem::take(&mut self.requests.lock().expect("log"))
    }
}

const READ: &str = "GET /api/keybindings";
const WRITE: &str = "POST /api/keybindings";

fn pending(count: u128) -> PendingEdit {
    PendingEdit::new(
        KeybindingEdit::Upsert {
            rule: rule("alt+9"),
            replace: None,
        },
        (1..=count).map(Uuid::from_u128).collect(),
    )
}

fn targets(hosts: &[&Host]) -> Vec<(Uuid, Connection)> {
    (1..)
        .zip(hosts)
        .map(|(id, host)| (Uuid::from_u128(id), host.connection.clone()))
        .collect()
}

#[tokio::test]
async fn a_retry_writes_only_where_the_edit_is_still_missing() {
    let ok = || reply(200, &rules(true));
    let first = Host::new("Orchard", vec![ok(), ok(), ok()]);
    let second = Host::new("Meadow", vec![ok(), reply(500, ""), ok(), ok()]);
    let sent = deliver(targets(&[&first, &second]), pending(2)).await;
    let error = sent.error.expect("one computer failed");
    assert!(error.starts_with("1 of 2 linked environments saved this edit."));
    assert!(error.contains("Meadow") && !error.contains(TOKEN));
    assert_eq!(
        sent.pending.acknowledged,
        BTreeSet::from([Uuid::from_u128(1)])
    );
    assert_eq!(first.requests(), [READ, WRITE]);
    assert_eq!(second.requests(), [READ, WRITE]);

    let sent = deliver(targets(&[&first, &second]), sent.pending).await;
    assert_eq!(sent.error, None);
    assert_eq!(sent.pending.acknowledged.len(), 2);
    assert_eq!(first.requests(), [READ], "a confirmed edit is not repeated");
    assert_eq!(second.requests(), [READ, WRITE]);
    assert!(sent.replies.iter().all(|(_, reply)| reply.is_ok()));
}

#[tokio::test]
async fn nothing_is_written_unless_every_computer_allows_it() {
    for refusal in [reply(200, &rules(false)), reply(403, "")] {
        let first = Host::new("Orchard", vec![reply(200, &rules(true))]);
        let second = Host::new("Meadow", vec![refusal]);
        let sent = deliver(targets(&[&first, &second]), pending(2)).await;
        assert!(sent.error.expect("refused").contains("Meadow"));
        assert!(sent.pending.acknowledged.is_empty());
        assert_eq!(first.requests(), [READ]);
        assert_eq!(second.requests(), [READ]);
    }
}

#[tokio::test]
async fn an_unreadable_or_oversized_reply_is_refused() {
    let many: Vec<_> = (0..257).map(|_| rule("alt+8")).collect();
    let many = serde_json::json!({"editable": true, "rules": many}).to_string();
    for body in ["{}", &" ".repeat(REPLY_BYTES + 1), &many] {
        let host = Host::new("Orchard", vec![reply(200, body)]);
        assert!(host.connection.request(None).await.is_err());
    }
}

#[tokio::test]
async fn a_disconnected_tunnel_and_a_redirect_send_the_token_nowhere() {
    let mut host = Host::new(
        "Orchard",
        vec!["HTTP/1.1 302 Found\r\nLocation: https://elsewhere.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()],
    );
    assert!(host.connection.request(None).await.is_err());
    assert_eq!(host.requests(), [READ]);
    host.connection.tunnel = Some(None);
    let error = host.connection.request(None).await.expect_err("offline");
    assert_eq!(error, "Reconnect Orchard in Environments.");
    assert!(host.connection.open_file().await.is_err());
    assert!(host.requests().is_empty());
}

#[tokio::test]
async fn opening_the_file_needs_a_confirmation() {
    let host = Host::new("Orchard", vec![reply(204, ""), reply(200, "")]);
    assert_eq!(host.connection.open_file().await, Ok(()));
    assert!(host.connection.open_file().await.is_err());
    assert_eq!(host.requests(), ["POST /api/keybindings/open"; 2]);
}
