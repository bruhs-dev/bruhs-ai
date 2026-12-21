use super::*;
use bruhs_models::{
    coordination::linked_thread::CheckoutContext,
    ids::ThreadId,
    reactive::{LinkedThreadReply, ScheduledThreadLink, SourceKind},
    remote_hosts::{RemoteHost, RemoteHostProfile},
    EpochMs,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[test]
fn linked_projects_reconnect_only_the_verified_profile_once() {
    let profile = RemoteHostProfile {
        id: Uuid::new_v4(),
        name: "Orchard".into(),
        host: "orchard.invalid".into(),
        ssh_port: 22,
        remote_port: 8888,
        local_port: 8888,
        connect_timeout_seconds: 4,
    };
    let dest = Destination::from_profile(&profile);
    let mut snapshot = RemoteHostSnapshot {
        hosts: vec![RemoteHost {
            profile: profile.clone(),
            state: RemoteHostState::Disconnected,
            error: None,
            updated_at_ms: 0,
            local_url: String::new(),
            connection_id: None,
            forwarding_socket: None,
        }],
        error: None,
    };
    let mut deadline = None;
    assert_eq!(
        reconnect_step(&dest, &snapshot, false, &mut deadline),
        Ok(Step::Start(profile.id))
    );
    assert_eq!(
        reconnect_step(&dest, &snapshot, true, &mut deadline),
        Err(OFFLINE.into())
    );
    snapshot.hosts[0].state = RemoteHostState::Connecting;
    assert_eq!(
        reconnect_step(&dest, &snapshot, true, &mut deadline),
        Ok(Step::Wait)
    );
    assert_eq!(
        reconnect_step(&dest, &snapshot, true, &mut Some(Instant::now())),
        Err(OFFLINE.into())
    );
    snapshot.hosts[0].state = RemoteHostState::Disconnecting;
    assert!(reconnect_step(&dest, &snapshot, false, &mut deadline).is_err());
    snapshot.hosts[0].state = RemoteHostState::Connected;
    snapshot.hosts[0].forwarding_socket = Some("/fixture/absent".into());
    assert_eq!(
        reconnect_step(&dest, &snapshot, true, &mut deadline),
        Ok(Step::Done)
    );
    snapshot.hosts.push(snapshot.hosts[0].clone());
    assert_eq!(
        reconnect_step(&dest, &snapshot, false, &mut deadline),
        Err(STALE.into())
    );
    snapshot.hosts.pop();
    snapshot.hosts[0].profile.host = "other.invalid".into();
    assert_eq!(
        reconnect_step(&dest, &snapshot, false, &mut deadline),
        Err(STALE.into())
    );
}

pub(in super::super) struct Exchange {
    pub(in super::super) request: String,
    pub(in super::super) access: &'static str,
    pub(in super::super) body: Value,
    pub(in super::super) post: Option<Value>,
}

pub(in super::super) async fn serve(listener: tokio::net::UnixListener, exchanges: Vec<Exchange>) {
    for Exchange {
        request,
        access,
        body,
        post,
    } in exchanges
    {
        let (socket, _) = listener.accept().await.expect("fixture");
        let mut client = BufReader::new(socket);
        let mut line = String::new();
        client.read_line(&mut line).await.expect("request");
        assert_eq!(line, format!("{request} HTTP/1.1\r\n"));
        let mut length = 0;
        let mut bearer = false;
        loop {
            line.clear();
            assert_ne!(client.read_line(&mut line).await.expect("header"), 0);
            if line == "\r\n" {
                break;
            }
            bearer |= line.eq_ignore_ascii_case("authorization: Bearer synthetic-grant\r\n");
            if let Some(s) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
                length = s.trim().parse().expect("length")
            }
        }
        assert!(bearer);
        if let Some(payload) = post {
            let mut bytes = vec![0; length];
            client.read_exact(&mut bytes).await.expect("request body");
            if let Some(raw) = payload.as_str() {
                assert_eq!(raw.as_bytes(), bytes)
            } else {
                assert_eq!(
                    serde_json::from_slice::<Value>(&bytes).expect("fixture"),
                    payload
                )
            }
        } else {
            assert_eq!(length, 0)
        }
        let body = body.to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\n{access}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        client
            .get_mut()
            .write_all(response.as_bytes())
            .await
            .expect("response");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Confirmed,
    WrongReceipt,
    Revoked,
    Changed,
    Running,
}

async fn exercise(scheduled: bool, case: Case) {
    let temp = bruhs_os::temp::tempdir().expect("fixture");
    let path = temp.path().join("fixture");
    let listener = tokio::net::UnixListener::bind(&path).expect("fixture");
    let session = Session {
        base: endpoint("", true).expect("fixture"),
        client: client(Some(("Orchard", Some(path)))).expect("fixture"),
        token: "synthetic-grant",
    };
    let id = ThreadId::new_v4();
    let request_id = Uuid::new_v4();
    let payload = LinkedThreadReply {
        request_id,
        message: "Confirm the Mac build".into(),
    };
    let (access, thread, list, history, entries, page) = if scheduled {
        let task = ScheduledThreadLink {
            id: id.clone(),
            title: "Review".into(),
        };
        let tasks = json!([ScheduledTaskSummary {
            id: "nightly".into(),
            title: "Nightly".into(),
            project_path: "/fixture".into(),
            schedule: SourceKind::Webhook,
            enabled: true,
            next_run_at: None,
            thread: Some(task.clone())
        }]);
        let grant = if case == Case::Revoked {
            "x-bruhs-read-scheduled-tasks: true\r\nx-bruhs-read-task-threads: true\r\n"
        } else {
            "x-bruhs-read-scheduled-tasks: true\r\nx-bruhs-read-task-threads: true\r\nx-bruhs-reply-task-threads: true\r\n"
        };
        (
            grant,
            Thread::Scheduled {
                task: "nightly".into(),
                title: "Nightly".into(),
                thread: task.clone(),
            },
            "scheduled-tasks",
            format!("scheduled-tasks/nightly/thread/{id}"),
            tasks,
            json!({"thread":task,"messages":[]}),
        )
    } else {
        let checkout = CheckoutContext {
            path: "/fixture".into(),
            branch: Some("main".into()),
            model: "model".into(),
        };
        let summary = LinkedThreadSummary {
            id: id.clone(),
            title: "Review".into(),
            checkout: checkout.clone(),
            updated_at: EpochMs::UNIX_EPOCH,
        };
        let state = if case == Case::Running {
            TaskState::Running
        } else {
            TaskState::Completed
        };
        let page = json!(LinkedThread {
            id: id.clone(),
            title: "Review".into(),
            checkout,
            state,
            messages: vec![],
            live_output: String::new(),
            error: None,
            approvals: vec![],
            options: Default::default()
        });
        (
            "x-bruhs-start-project-threads: true\r\n",
            Thread::Project(summary.clone()),
            "threads",
            format!("threads/{id}"),
            json!([summary]),
            page,
        )
    };
    let mut exchanges = vec![
        Exchange {
            request: "GET /api/projects".into(),
            access,
            body: json!([{"name":"Orchard","path":"/fixture"}]),
            post: None,
        },
        Exchange {
            request: format!("GET /api/projects/{list}"),
            access: "",
            body: entries,
            post: None,
        },
        Exchange {
            request: format!("GET /api/projects/{history}"),
            access: "",
            body: page,
            post: None,
        },
    ];
    if matches!(case, Case::Confirmed | Case::WrongReceipt) {
        let receipt = if case == Case::Confirmed {
            request_id
        } else {
            Uuid::new_v4()
        };
        exchanges.push(Exchange {
            request: format!("POST /api/projects/{history}"),
            access: "",
            body: json!(receipt),
            post: Some(json!(payload)),
        });
    }
    let fixture = tokio::spawn(serve(listener, exchanges));
    let reply = Reply {
        path: "/fixture".into(),
        thread,
        payload,
        retry: false,
        start: None,
        attachments: vec![],
    };
    let result = session
        .reply(reply, || {
            if case == Case::Changed {
                Err(STALE.into())
            } else {
                Ok(())
            }
        })
        .await;
    match case {
        Case::Confirmed => assert_eq!(result, Ok(request_id)),
        Case::WrongReceipt => {
            assert_eq!(result, Err("The host did not confirm this reply.".into()))
        }
        Case::Changed => assert_eq!(result, Err(STALE.into())),
        Case::Revoked => assert_eq!(result, Err(DENIED.into())),
        Case::Running => assert_eq!(result, Err("Wait for the host to finish this turn.".into())),
    }
    fixture.await.expect("fixture")
}

#[tokio::test]
async fn linked_projects_scheduled_reply_requires_a_fresh_grant_and_matching_receipt() {
    for case in [
        Case::Confirmed,
        Case::Revoked,
        Case::Changed,
        Case::WrongReceipt,
    ] {
        exercise(true, case).await
    }
}

#[tokio::test]
async fn linked_projects_existing_project_reply_requires_a_current_idle_thread() {
    for case in [
        Case::Confirmed,
        Case::Running,
        Case::Changed,
        Case::WrongReceipt,
    ] {
        exercise(false, case).await
    }
}
