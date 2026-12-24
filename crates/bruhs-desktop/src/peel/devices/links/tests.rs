use super::*;
use bruhs_models::{ids::ThreadId, reactive::ScheduledThreadLink};
use serde_json::json;

fn orchard() -> SavedHost {
    SavedHost {
        name: "Orchard".into(),
        destination: Destination::Https("https://orchard.invalid".into()),
        credential: Uuid::new_v4(),
        usage: false,
        usage_history: false,
        edit_usage_prices: false,
    }
}

#[test]
fn saved_sources_filter_insecure_origins_and_ambiguous_credential_ids() {
    let good = orchard();
    let other = orchard();
    let insecure = SavedHost {
        destination: Destination::Https("http://orchard.invalid".into()),
        ..orchard()
    };
    let embedded = SavedHost {
        destination: Destination::Https("https://user:pass@orchard.invalid".into()),
        ..orchard()
    };
    let saved =
        json!({"hosts": [other, good, insecure, embedded, other], "selected": other.credential});
    let sources = Sources::restore(Some(saved));
    let shown = sources.displayed();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, good.credential);
    assert_eq!(shown[0].address, "https://orchard.invalid");
    assert!(Sources::restore(None).displayed().is_empty());
}

#[test]
fn profile_must_still_be_a_regular_file_with_one_matching_destination() {
    let temp = bruhs_os::temp::tempdir().expect("fixture");
    let file = temp.path().join("desktop.json");
    let host = orchard();
    let write = |hosts| {
        std::fs::write(&file, json!({"project_links":{"hosts":hosts}}).to_string())
            .expect("profile")
    };
    assert!(ensure_current_at(&file, &host).is_err());
    write(json!([host]));
    assert_eq!(ensure_current_at(&file, &host), Ok(()));
    let link = temp.path().join("alias");
    std::os::unix::fs::symlink(&file, &link).expect("symlink");
    assert!(ensure_current_at(&link, &host).is_err());
    write(json!([host, host]));
    assert!(ensure_current_at(&file, &host).is_err());
    write(json!([SavedHost {
        destination: Destination::Https("https://elsewhere.invalid".into()),
        ..host.clone()
    }]));
    assert!(ensure_current_at(&file, &host).is_err());
    write(json!([]));
    assert!(ensure_current_at(&file, &host).is_err());
}

#[tokio::test]
async fn task_history_rechecks_read_access_and_identity_on_a_private_fixture_socket() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let temp = bruhs_os::temp::tempdir().expect("fixture");
    let path = temp.path().join("mock");
    let mock = tokio::net::UnixListener::bind(&path).expect("fixture socket");
    let connection = Session {
        base: endpoint("", true).expect("base"),
        client: client(Some(("Orchard", Some(path)))).expect("local client"),
        token: "synthetic-grant",
    };
    let thread = ScheduledThreadLink {
        id: ThreadId::new_v4(),
        title: "Review".into(),
    };
    let expected = format!(
        "/api/projects/scheduled-tasks/task-01/thread/{}?before=a%2Fb",
        thread.id
    );
    let projects = json!([{"path":"/fixture","name":"Orchard"}]).to_string();
    let tasks = json!([ScheduledTaskSummary {
        id: "task-01".into(),
        title: "Nightly".into(),
        project_path: "/fixture".into(),
        schedule: bruhs_models::reactive::SourceKind::Webhook,
        next_run_at: None,
        enabled: true,
        thread: Some(thread.clone())
    }])
    .to_string();
    let page = json!({"thread":thread,"messages":[]}).to_string();
    let other =
        json!({"thread":{"title":"Other","id":ThreadId::new_v4()},"messages":[]}).to_string();
    let mock = tokio::spawn(async move {
        let permitted = "x-bruhs-start-project-threads: true\r\nx-bruhs-read-scheduled-tasks: true\r\nx-bruhs-read-task-threads: true\r\n";
        for (url, access, body) in [
            ("/api/projects", permitted, &projects),
            ("/api/projects/scheduled-tasks", "", &tasks),
            (expected.as_str(), "", &page),
            ("/api/projects", permitted, &projects),
            ("/api/projects/scheduled-tasks", "", &tasks),
            (expected.as_str(), "", &other),
            (
                "/api/projects",
                "x-bruhs-read-scheduled-tasks: true\r\n",
                &projects,
            ),
        ] {
            let (mut client, _) = mock.accept().await.expect("connection");
            let mut lines = BufReader::new(&mut client).lines();
            let request = lines.next_line().await.expect("request");
            let mut bearer = false;
            while let Some(line) = lines.next_line().await.expect("header") {
                if line.is_empty() {
                    break;
                }
                bearer |= line.eq_ignore_ascii_case("authorization: Bearer synthetic-grant");
            }
            assert!(bearer);
            if request.as_deref() == Some("GET /api/projects/threads HTTP/1.1") {
                let unavailable = b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                client
                    .write_all(unavailable)
                    .await
                    .expect("project list unavailable");
                return;
            }
            assert_eq!(request, Some(format!("GET {url} HTTP/1.1")));
            let response = format!(
                "HTTP/1.1 200 OK\r\n{access}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            client.write_all(response.as_bytes()).await.expect("reply");
        }
    });
    let request = || Request::Open {
        path: "/fixture".into(),
        thread: Thread::Scheduled {
            task: "task-01".into(),
            title: "Nightly".into(),
            thread: thread.clone(),
        },
        before: Some("a/b".into()),
    };
    assert!(
        matches!(connection.fetch(request()).await, Ok(Content::Scheduled(_))),
        "Opening a scheduled conversation must not depend on the project thread list"
    );
    assert_eq!(
        connection.fetch(request()).await.err().as_deref(),
        Some(STALE)
    );
    assert_eq!(
        connection.fetch(request()).await.err().as_deref(),
        Some(STALE)
    );
    mock.await.expect("fixture finished");
}

#[test]
fn only_exact_shared_checkout_paths_receive_threads_and_duplicate_ids_are_rejected() {
    let checkout = || Checkout {
        path: "/shared".into(),
        name: "Lab".into(),
        title: Some("Orchard".into()),
        identity: None,
    };
    let summary = |path: &str| LinkedThreadSummary {
        id: ThreadId::new_v4(),
        title: "Build".into(),
        checkout: bruhs_models::coordination::linked_thread::CheckoutContext {
            path: path.into(),
            branch: None,
            model: "fixture".into(),
        },
        updated_at: bruhs_models::EpochMs::UNIX_EPOCH,
    };
    let allowed = summary("/shared");
    let inventory = projects(
        vec![checkout()],
        vec![summary("/shared/private"), allowed.clone()],
        vec![],
    )
    .expect("project inventory");
    assert_eq!(inventory.projects.len(), 1);
    assert_eq!(inventory.projects[0].title, "Orchard");
    assert!(
        matches!(inventory.projects[0].threads.as_slice(),[Thread::Project(entry)] if entry.id == allowed.id)
    );
    assert!(projects(vec![checkout(), checkout()], vec![], vec![]).is_err());
    assert!(projects(vec![checkout()], vec![allowed.clone(), allowed], vec![]).is_err());
}
