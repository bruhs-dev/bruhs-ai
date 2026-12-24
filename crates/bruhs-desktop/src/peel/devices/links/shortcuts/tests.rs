use super::*;
use bruhs_models::{
    logic::keybindings::{Keybinding, KeybindingEdit},
    remote_hosts::{RemoteHost, RemoteHostProfile, RemoteHostState},
};
use serde_json::json;
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const GRANT: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<Stored>>);

#[derive(Default)]
struct Stored {
    tokens: HashMap<Uuid, (Destination, String)>,
    asked: usize,
}

impl Vault for Memory {
    fn token(&self, id: Uuid, destination: &Destination) -> Result<Token, String> {
        let mut stored = self.0.lock().expect("vault");
        stored.asked += 1;
        match stored.tokens.get(&id) {
            Some((saved, token)) if saved == destination => Ok(token.clone().into()),
            _ => Err("Link this environment again.".into()),
        }
    }
    fn save(&self, id: Uuid, destination: &Destination, token: &str) -> Result<(), String> {
        let entry = (destination.clone(), token.to_owned());
        self.0.lock().expect("vault").tokens.insert(id, entry);
        Ok(())
    }
    fn remove(&self, id: Uuid) -> Result<(), String> {
        self.0.lock().expect("vault").tokens.remove(&id);
        Ok(())
    }
}

struct Fixture {
    runtime: tokio::runtime::Runtime,
    profile: Uuid,
    tunnels: RemoteHostSnapshot,
    requests: Arc<Mutex<Vec<String>>>,
    vault: Memory,
    links: Shortcuts,
    _directory: bruhs_os::temp::TempDir,
}

fn rule(key: &str) -> Keybinding {
    Keybinding {
        key: key.into(),
        command: "branch.menu".into(),
        when: None,
    }
}

fn rules(editable: bool) -> (u16, String) {
    let body = json!({"editable": editable, "rules": [rule("alt+8")]});
    (200, body.to_string())
}

fn serve(
    runtime: &tokio::runtime::Runtime,
    socket: PathBuf,
    replies: Vec<(u16, String)>,
) -> Arc<Mutex<Vec<String>>> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let listener = runtime
        .block_on(async { tokio::net::UnixListener::bind(socket) })
        .expect("fixture socket");
    runtime.spawn(async move {
        for (status, body) in replies {
            let (mut client, _) = listener.accept().await.expect("connection");
            let mut received = [0; 8192];
            let read = client.read(&mut received).await.expect("request");
            let text = String::from_utf8_lossy(&received[..read]).into_owned();
            assert!(text.contains(&format!("Bearer {GRANT}")));
            let line = text.lines().next().expect("request line").to_owned();
            log.lock().expect("log").push(line.replace(" HTTP/1.1", ""));
            let reply = format!(
                "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            client.write_all(reply.as_bytes()).await.expect("reply");
        }
    });
    requests
}

impl Fixture {
    fn new(replies: Vec<(u16, String)>) -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let directory = bruhs_os::temp::tempdir_in("/tmp").expect("fixture");
        let socket = directory.path().join("api");
        let requests = serve(&runtime, socket.clone(), replies);
        let profile = Uuid::new_v4();
        let tunnels = RemoteHostSnapshot {
            hosts: vec![RemoteHost {
                profile: RemoteHostProfile {
                    id: profile,
                    name: "Orchard".into(),
                    host: "me@orchard.invalid".into(),
                    ssh_port: 22,
                    local_port: 45001,
                    remote_port: 45000,
                    connect_timeout_seconds: 15,
                },
                state: RemoteHostState::Connected,
                updated_at_ms: 0,
                connection_id: None,
                error: None,
                local_url: String::new(),
                forwarding_socket: Some(socket),
            }],
            ..Default::default()
        };
        let vault = Memory::default();
        Self {
            runtime,
            profile,
            tunnels,
            requests,
            links: Shortcuts::with_vault(None, Box::new(vault.clone())),
            vault,
            _directory: directory,
        }
    }

    fn link(&self, token: &str, pending: Weak<()>) -> Result<Linked, String> {
        let request = LinkRequest {
            address: Address::Tunnel(self.profile),
            token: token.into(),
        };
        let runtime = self.runtime.handle();
        self.links
            .link_with(runtime, &request, Some(&self.tunnels), pending)
    }

    fn read(&self, links: &Shortcuts, manual: bool) -> EnvironmentReply {
        let runtime = self.runtime.handle();
        let mut replies = links.read_with(runtime, &links.hosts(), Some(&self.tunnels), manual);
        assert_eq!(replies.len(), 1);
        replies.remove(0)
    }

    fn requests(&self) -> Vec<String> {
        std::mem::take(&mut self.requests.lock().expect("log"))
    }

    fn stored(&self) -> usize {
        self.vault.0.lock().expect("vault").tokens.len()
    }
}

const READ: &str = "GET /api/keybindings";
const WRITE: &str = "POST /api/keybindings";

#[test]
fn shortcuts_are_linked_only_after_the_other_computer_accepts_the_token() {
    let host = Fixture::new(vec![
        (403, String::new()),
        rules(true),
        rules(true),
        rules(false),
    ]);
    let owner = Arc::new(());
    let error = host.link("short", Arc::downgrade(&owner)).err();
    assert!(error.expect("refused").contains("access token"));
    assert!(host.requests().is_empty(), "a bad token is never sent");
    let error = host.link(GRANT, Arc::downgrade(&owner)).err();
    assert!(error.expect("refused").contains("denied shortcut access"));
    assert_eq!(host.link(GRANT, Weak::new()).err(), Some(LEFT.into()));
    assert_eq!(host.stored(), 0, "nothing is kept from a refused link");
    assert!(host.links.displayed().is_empty());

    let first = host.link(GRANT, Arc::downgrade(&owner)).expect("linked");
    assert!(!first.record.to_string().contains(GRANT));
    let again = host.link(GRANT, Arc::downgrade(&owner)).expect("linked");
    assert_eq!(again.record, first.record, "one link for each computer");
    assert_eq!((host.links.displayed().len(), host.stored()), (1, 1));
    assert_eq!(host.requests(), [READ; 4]);

    let id = host.links.displayed()[0].id;
    host.links.unlink(id).expect("unlinked");
    assert!(host.links.displayed().is_empty());
    assert_eq!(host.stored(), 0);
}

#[test]
fn restored_shortcuts_ask_the_vault_once_until_refreshed() {
    let host = Fixture::new(vec![rules(true), rules(true), rules(true)]);
    let owner = Arc::new(());
    let linked = host.link(GRANT, Arc::downgrade(&owner)).expect("linked");
    let saved = json!({"hosts": [linked.record], "selected": null});
    let restored = Shortcuts::with_vault(Some(saved), Box::new(host.vault.clone()));
    let id = restored.displayed()[0].id;
    let entry = host.vault.0.lock().expect("vault").tokens.remove(&id);
    let asked = || host.vault.0.lock().expect("vault").asked;
    for _ in 0..3 {
        assert!(host.read(&restored, false).1.is_err());
    }
    assert_eq!(asked(), 1, "polling does not repeat a keychain prompt");
    let entry = entry.expect("the saved token");
    host.vault.0.lock().expect("vault").tokens.insert(id, entry);
    assert!(host.read(&restored, true).1.expect("rules").editable);
    assert!(host.read(&restored, true).1.is_ok());
    assert_eq!(asked(), 2, "a known token is not read again");
}

#[test]
fn a_shortcut_edit_reaches_only_its_targets_and_waits_for_a_tunnel() {
    let host = Fixture::new(vec![rules(true), rules(true), rules(true)]);
    let owner = Arc::new(());
    host.link(GRANT, Arc::downgrade(&owner)).expect("linked");
    host.requests();
    let id = host.links.displayed()[0].id;
    let edit = KeybindingEdit::Upsert {
        rule: rule("alt+9"),
        replace: Some(rule("alt+8")),
    };
    let send = |tunnels| {
        let pending = PendingEdit::new(edit.clone(), [id].into());
        let hosts = host.links.hosts();
        host.links
            .send_with(host.runtime.handle(), &hosts, tunnels, pending)
    };
    let waiting = send(None);
    assert!(waiting.error.expect("offline").contains("Reconnect"));
    assert!(waiting.pending.acknowledged.is_empty());
    assert!(host.requests().is_empty());
    let sent = send(Some(&host.tunnels));
    assert_eq!(sent.error, None);
    assert!(sent.pending.acknowledged.contains(&id));
    assert_eq!(host.requests(), [READ, WRITE]);

    let none = PendingEdit::new(edit.clone(), [Uuid::new_v4()].into());
    let delivery = host.links.send(host.runtime.handle(), none);
    assert!(delivery.error.is_none() && delivery.replies.is_empty());
    assert!(
        host.requests().is_empty(),
        "an unlinked target gets nothing"
    );
}
