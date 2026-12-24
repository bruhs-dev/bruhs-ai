use super::*;
use bruhs_models::remote_hosts::{RemoteHost, RemoteHostProfile, RemoteHostState};
use serde_json::json;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const GRANT: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn request(address: Address, token: &str) -> LinkRequest {
    LinkRequest {
        address,
        token: token.into(),
    }
}

fn tunnel(socket: Option<PathBuf>) -> (Uuid, RemoteHostSnapshot) {
    let id = Uuid::new_v4();
    let snapshot = RemoteHostSnapshot {
        hosts: vec![RemoteHost {
            profile: RemoteHostProfile {
                id,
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
            forwarding_socket: socket,
        }],
        ..Default::default()
    };
    (id, snapshot)
}

/// Answer each request on a private socket, checking the path and the token.
fn serve(runtime: &tokio::runtime::Runtime, path: PathBuf, replies: Vec<(u16, &str, &str)>) {
    let replies: Vec<_> = replies
        .into_iter()
        .map(|(status, headers, body)| {
            format!(
                "HTTP/1.1 {status} Fixture\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        })
        .collect();
    let mock = runtime
        .block_on(async { tokio::net::UnixListener::bind(path) })
        .expect("fixture socket");
    runtime.spawn(async move {
        for reply in replies {
            let (mut client, _) = mock.accept().await.expect("connection");
            let mut lines = BufReader::new(&mut client).lines();
            let mut head = Vec::new();
            while let Some(line) = lines.next_line().await.expect("header") {
                if line.is_empty() {
                    break;
                }
                head.push(line);
            }
            assert_eq!(head[0], "GET /api/projects HTTP/1.1");
            let bearer = format!("authorization: Bearer {GRANT}");
            assert!(head.iter().any(|line| line.eq_ignore_ascii_case(&bearer)));
            client.write_all(reply.as_bytes()).await.expect("reply");
        }
    });
}

type Tokens = Mutex<Vec<(Uuid, Destination, String)>>;

fn keep(tokens: &Tokens) -> impl FnOnce(Uuid, &Destination, &str) -> Result<(), String> + '_ {
    |id, destination, token| {
        tokens
            .lock()
            .expect("tokens")
            .push((id, destination.clone(), token.to_owned()));
        Ok(())
    }
}

#[test]
fn linking_saves_the_token_only_after_the_other_computer_accepts_it() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let temp = bruhs_os::temp::tempdir().expect("fixture");
    let path = temp.path().join("mock");
    let projects = json!([{"path":"/fixture","name":"Orchard"}]).to_string();
    serve(
        &runtime,
        path.clone(),
        vec![
            (403, "", ""),
            (200, "", "{}"),
            (
                200,
                "x-bruhs-read-usage: true\r\nx-bruhs-edit-usage-prices: true\r\n",
                &projects,
            ),
            (200, "", &projects),
            (200, "", &projects),
        ],
    );
    let (id, mut tunnels) = tunnel(Some(path));
    let sources = Sources::restore(None);
    let tokens = Tokens::default();
    let owner = Arc::new(());
    let link = |tunnels: &RemoteHostSnapshot, pending| {
        sources.link_with(
            runtime.handle(),
            request(Address::Tunnel(id), GRANT),
            Some(tunnels),
            pending,
            keep(&tokens),
        )
    };
    assert_eq!(
        link(&tunnels, Arc::downgrade(&owner)).err(),
        Some(DENIED.into())
    );
    assert_eq!(
        link(&tunnels, Arc::downgrade(&owner)).err(),
        Some(INVALID.into())
    );
    assert!(tokens.lock().expect("tokens").is_empty());
    assert!(sources.displayed().is_empty());

    let first = link(&tunnels, Arc::downgrade(&owner)).expect("linked");
    assert_eq!(first.replaced, None);
    assert_eq!(first.record["usage"], true);
    assert_eq!(
        first.record.get("edit_usage_prices"),
        None,
        "prices need the history grant"
    );
    assert!(!first.record.to_string().contains(GRANT));
    let shown = sources.displayed();
    assert_eq!(shown[0].title, "Orchard");
    assert_eq!(first.record["credential"], json!(shown[0].id));
    assert_eq!(tokens.lock().expect("tokens")[0].2, GRANT);

    assert_eq!(link(&tunnels, Weak::new()).err(), Some(LEFT.into()));
    assert_eq!(tokens.lock().expect("tokens").len(), 1);

    tunnels.hosts[0].profile.host = "me@moved.invalid".into();
    let moved = link(&tunnels, Arc::downgrade(&owner)).expect("linked again");
    assert_eq!(
        moved.replaced,
        Some(shown[0].id),
        "a new destination is a new identity"
    );
    let shown = sources.displayed();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].address, "SSH · me@moved.invalid:22");
}

#[test]
fn linking_refuses_bad_tokens_and_addresses_before_connecting() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let sources = Sources::restore(None);
    let owner = Arc::new(());
    let https = |origin: &str| Address::Https(origin.into());
    let (id, offline) = tunnel(None);
    for (address, token) in [
        (https("https://orchard.invalid"), "short"),
        (https("https://orchard.invalid"), &"z".repeat(64)),
        (https("http://orchard.invalid"), GRANT),
        (https("https://me:pass@orchard.invalid"), GRANT),
        (https("https://orchard.invalid/path"), GRANT),
        (Address::Tunnel(id), GRANT),
        (Address::Tunnel(Uuid::new_v4()), GRANT),
    ] {
        let refused = sources.link_with(
            runtime.handle(),
            request(address, token),
            Some(&offline),
            Arc::downgrade(&owner),
            |_, _, _| unreachable!("no token is saved"),
        );
        assert!(refused.is_err());
    }
    assert!(sources.displayed().is_empty());
}

#[test]
fn relinking_the_same_destination_keeps_its_identity() {
    let host = SavedHost {
        usage: false,
        usage_history: false,
        edit_usage_prices: false,
        credential: Uuid::new_v4(),
        destination: Destination::Https("https://orchard.invalid".into()),
        name: "Orchard".into(),
    };
    let hosts = [host.clone()];
    assert_eq!(identity(&hosts, &host.destination), (host.credential, None));
    let other = Destination::Https("https://other.invalid".into());
    let (id, replaced) = identity(&hosts, &other);
    assert!(id != host.credential && replaced.is_none());
}
