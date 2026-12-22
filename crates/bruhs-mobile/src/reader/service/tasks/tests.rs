use super::super::command_tests::Memory;
use super::*;
use bruhs_mobile_client::{
    transport::{WireRequest, WireResponse},
    ClientResult,
};
use serde_json::json;

#[derive(Default)]
struct Server {
    host: Option<Host>,
    owner: bool,
    posts: Vec<String>,
    status: Option<u16>,
    fail_read: bool,
    replace: bool,
    changed_approval: bool,
    gate: Option<(
        std::sync::mpsc::SyncSender<Uuid>,
        std::sync::mpsc::Receiver<()>,
    )>,
}

#[derive(Default, Clone)]
struct Fake {
    server: Arc<Mutex<Server>>,
    memory: Memory,
}

impl Fake {
    fn vault(&self) -> Vault<Memory> {
        Vault::new(self.memory.clone(), DEVELOPMENT)
    }

    fn connect(owner: bool) -> (Self, Host, Connection) {
        let fake = Self::default();
        fake.server.lock().unwrap().owner = owner;
        let host = add_with(
            "https://tasks.invalid",
            "private",
            fake.clone(),
            fake.vault(),
        )
        .unwrap();
        fake.server.lock().unwrap().host = Some(host.clone());
        let connection = fake.reopen(&host);
        (fake, host, connection)
    }

    fn reopen(&self, host: &Host) -> Connection {
        connect_with(host, self.clone(), self.vault()).unwrap()
    }
}

impl Transport for Fake {
    async fn send(&self, wire: WireRequest) -> ClientResult<WireResponse> {
        assert_eq!(wire.url.host_str(), Some("tasks.invalid"));
        assert_eq!(wire.token.as_deref(), Some("private"));
        let mut state = self.server.lock().unwrap();
        let mut status = 200u16;
        let mut body = json!({"can_control":state.owner,"tasks":[
            {"id":"one","title":"Check","project_path":"","working_path":"","model":"m",
            "permission_mode":"default","state":"waiting_approval","messages":[],"live_output":"",
            "approvals":[{"id":"request","tool":"Read","input":{"changed":state.changed_approval}}]}
        ]});
        match wire.url.path() {
            "/api/tasks" => {
                assert_eq!(wire.method.as_str(), "GET");
                if state.fail_read {
                    status = 503;
                }
            }
            path => {
                assert_eq!(wire.method.as_str(), "POST");
                let host = state.host.clone().unwrap();
                let mut vault = self.vault();
                let marker = vault
                    .task_pending(&host)
                    .unwrap()
                    .expect("missing pre-send task marker");
                assert!(!marker.id.is_nil());
                assert_eq!(marker.description, "Send");
                assert!(marker.at > 0);
                let input: serde_json::Value = serde_json::from_slice(&wire.body.unwrap()).unwrap();
                match path {
                    "/api/commands" => assert!(state.owner),
                    "/api/proposals" => {
                        assert!(!state.owner);
                        assert_eq!(input, json!({"text":"Hello"}));
                        body = json!({"id":"p","task_id":"one","text":"Hello","at":0});
                    }
                    _ => panic!("wrong endpoint"),
                }
                state.posts.push(path.to_owned());
                if let Some((tx, wait)) = state.gate.take() {
                    tx.send(marker.id).unwrap();
                    wait.recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
                status = state.status.unwrap_or(200);
                if state.replace {
                    vault
                        .save_task_pending(
                            &host,
                            Some(&UncertainTask {
                                id: Uuid::new_v4(),
                                ..marker
                            }),
                        )
                        .unwrap();
                }
            }
        }
        Ok(WireResponse {
            status: status.try_into().unwrap(),
            body: serde_json::to_vec(&body).unwrap(),
        })
    }
}

fn send(owner: bool) -> Request {
    Request::Submit(
        if owner {
            Write::Command(Box::new(Command::Send {
                id: "one".try_into().unwrap(),
                prompt: "Hello".into(),
            }))
        } else {
            Write::Proposal("Hello".into())
        },
        "Send",
    )
}

#[test]
fn task_add_validates_origin_token_and_snapshot_before_saving() {
    let fake = Fake::default();
    for (origin, token) in [
        ("https://tasks.invalid/path", "private"),
        ("https://tasks.invalid", "private secret"),
        ("https://tasks.invalid", ""),
    ] {
        assert!(add_with(origin, token, fake.clone(), fake.vault()).is_err());
    }
    fake.server.lock().unwrap().fail_read = true;
    assert!(add_with(
        "https://tasks.invalid",
        "private",
        fake.clone(),
        fake.vault()
    )
    .is_err());
    assert!(fake.vault().hosts().unwrap().is_empty());
}

#[test]
fn task_owner_and_guest_persist_before_send_and_settle_only_definite_delivery() {
    for owner in [false, true] {
        let (fake, host, c) = Fake::connect(owner);
        assert!(matches!((c.perform)(send(!owner)), Err(Failure::Access)));
        assert!(matches!((c.perform)(send(owner)), Ok(Outcome::Accepted(_))));
        assert!(fake.vault().task_pending(&host).unwrap().is_none());
        fake.server.lock().unwrap().status = Some(422);
        assert!(matches!((c.perform)(send(owner)), Ok(Outcome::Rejected)));
        assert!(fake.vault().task_pending(&host).unwrap().is_none());
        assert_eq!(fake.server.lock().unwrap().posts.len(), 2);
    }
}

#[test]
fn task_uncertain_delivery_requires_fresh_snapshot_and_exact_marker_without_retry() {
    for owner in [true, false] {
        let (fake, host, c) = Fake::connect(owner);
        fake.server.lock().unwrap().status = Some(503);
        let Ok(Outcome::Uncertain(marker)) = (c.perform)(send(owner)) else {
            panic!("missing uncertainty")
        };
        assert!(matches!(
            (c.perform)(Request::Acknowledge(marker.id)),
            Err(Failure::Storage)
        ));
        let _ = (c.perform)(send(owner));
        assert_eq!(fake.server.lock().unwrap().posts.len(), 1);
        let restarted = fake.reopen(&host);
        assert_eq!(restarted.initial.pending.as_ref().unwrap().id, marker.id);
        let _ = (restarted.perform)(Request::Acknowledge(Uuid::new_v4()));
        assert_eq!(
            fake.vault().task_pending(&host).unwrap().unwrap().id,
            marker.id
        );
        assert!(matches!(
            (restarted.perform)(Request::Acknowledge(marker.id)),
            Ok(Outcome::Loaded(State { pending: None, .. }))
        ));
        assert!(fake.vault().task_pending(&host).unwrap().is_none());
        assert_eq!(fake.server.lock().unwrap().posts.len(), 1);
    }
}

#[test]
fn task_connection_rejects_a_desktop_pairing_or_expired_host_before_loading_credentials() {
    let (_, mut host, _) = Fake::connect(true);
    host.authority = Authority::Desktop;
    assert!(matches!(connect(&host), Err(Failure::Access)));
    host.authority = Authority::Tasks;
    host.expires_at_ms = Some(0);
    assert!(matches!(connect(&host), Err(Failure::Access)));
}

#[test]
fn task_role_and_approval_changes_refuse_a_stale_write() {
    let (fake, host, c) = Fake::connect(true);
    fake.server.lock().unwrap().changed_approval = true;
    let approval = Request::Submit(
        Write::Command(Box::new(Command::Approval {
            id: "one".try_into().unwrap(),
            request_id: "request".into(),
            allow: true,
        })),
        "Send",
    );
    assert!(matches!((c.perform)(approval), Ok(Outcome::Rejected)));
    fake.server.lock().unwrap().owner = false;
    assert!(matches!((c.perform)(send(true)), Err(Failure::Access)));
    assert!(fake.server.lock().unwrap().posts.is_empty());
    fake.vault().remove_host(host.id).unwrap();
    assert!(matches!(
        (c.perform)(Request::Refresh),
        Err(Failure::Access)
    ));
    assert!(matches!(
        (c.save_draft)("one", "text"),
        Err(Failure::Access)
    ));
}

#[test]
fn task_replaced_receipt_and_stale_drafts_do_not_clobber_newer_storage() {
    let (fake, host, c) = Fake::connect(true);
    let other = fake.reopen(&host);
    (c.save_draft)("one", "preserve").unwrap();
    assert!((other.save_draft)("one", "overwrite").is_err());
    (other.save_draft)("two", "different").unwrap();
    (other.save_draft)("two", "").unwrap();
    assert_eq!(fake.vault().drafts(&host).unwrap()["one"], "preserve");
    fake.server.lock().unwrap().replace = true;
    assert!(!matches!((c.perform)(send(true)), Ok(Outcome::Accepted(_))));
    assert!(fake.vault().task_pending(&host).unwrap().is_some());
}

#[test]
fn task_readding_same_credentials_preserves_pending_marker_and_drafts() {
    let (fake, host, c) = Fake::connect(true);
    (c.save_draft)("one", "Keep").unwrap();
    fake.server.lock().unwrap().status = Some(503);
    let Ok(Outcome::Uncertain(marker)) = (c.perform)(send(true)) else {
        panic!("expected unresolved operation")
    };
    let same = add_with(
        "https://tasks.invalid/",
        "private",
        fake.clone(),
        fake.vault(),
    )
    .unwrap();
    assert_eq!(same.id, host.id, "duplicate host hides pending writes");
    let reconnected = fake.reopen(&same);
    assert_eq!(reconnected.drafts["one"], "Keep");
    assert_eq!(reconnected.initial.pending.unwrap().id, marker.id);
    assert_eq!(fake.vault().hosts().unwrap().len(), 1);
}

#[test]
fn task_storage_cleanup_failure_requires_review_and_does_not_repeat_command() {
    let (fake, host, c) = Fake::connect(true);
    fake.memory
        .fail_remove
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!((c.perform)(send(true)), Err(Failure::Storage)));
    let pending = fake.vault().task_pending(&host).unwrap().unwrap();
    assert!(matches!((c.perform)(send(true)), Ok(Outcome::Uncertain(_))));
    let Ok(Outcome::Loaded(latest)) = (c.perform)(Request::Refresh) else {
        panic!("expected refreshed snapshot")
    };
    assert_eq!(latest.pending.unwrap().id, pending.id);
    assert!(matches!(
        (c.perform)(Request::Acknowledge(pending.id)),
        Ok(Outcome::Loaded(_))
    ));
    assert_eq!(fake.server.lock().unwrap().posts.len(), 1);
}

#[test]
fn task_connections_cannot_submit_or_acknowledge_while_a_post_is_in_flight() {
    let (fake, host, first) = Fake::connect(true);
    let second = fake.reopen(&host);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let (release, wait) = std::sync::mpsc::sync_channel(1);
    fake.server.lock().unwrap().gate = Some((tx, wait));
    let worker = std::thread::spawn(move || (first.perform)(send(true)));
    let id = rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
    assert!(matches!(
        (second.perform)(send(true)),
        Err(Failure::Unavailable)
    ));
    assert!(matches!(
        (second.perform)(Request::Refresh),
        Err(Failure::Unavailable)
    ));
    assert!(matches!(
        (second.perform)(Request::Acknowledge(id)),
        Err(Failure::Unavailable)
    ));
    (second.save_draft)("one", "While sending").unwrap();
    release.send(()).unwrap();
    assert!(matches!(worker.join().unwrap(), Ok(Outcome::Accepted(_))));
    assert_eq!(fake.server.lock().unwrap().posts.len(), 1);
    assert_eq!(fake.vault().drafts(&host).unwrap()["one"], "While sending");
}

#[test]
fn task_denied_post_revalidates_access_without_replay_or_draft_loss() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Denied {
        fake: Fake,
        recheck: Option<u16>,
        reads: Arc<AtomicUsize>,
    }

    impl Transport for Denied {
        async fn send(&self, wire: WireRequest) -> ClientResult<WireResponse> {
            let read = wire.method.as_str() == "GET";
            let mut result = self.fake.send(wire).await?;
            if read && self.reads.fetch_add(1, Ordering::Relaxed) >= 2 {
                if let Some(status) = self.recheck {
                    result.status = status.try_into().unwrap();
                } else {
                    let mut body: serde_json::Value = serde_json::from_slice(&result.body).unwrap();
                    body["can_control"] = json!(!body["can_control"].as_bool().unwrap());
                    result.body = serde_json::to_vec(&body).unwrap();
                }
            }
            Ok(result)
        }
    }

    for owner in [true, false] {
        for (denial, recheck) in [
            (401, Some(200)),
            (403, Some(403)),
            (403, None),
            (403, Some(503)),
            (403, Some(200)),
            (422, Some(200)),
        ] {
            let (fake, host, _) = Fake::connect(owner);
            fake.server.lock().unwrap().status = Some(denial);
            let reads = Arc::new(AtomicUsize::new(0));
            let channel = connect_with(
                &host,
                Denied {
                    fake: fake.clone(),
                    recheck,
                    reads: reads.clone(),
                },
                fake.vault(),
            )
            .unwrap();
            (channel.save_draft)("one", "Hello").unwrap();

            let result = (channel.perform)(send(owner));
            match (denial, recheck) {
                (401, _) | (403, Some(403) | None) => assert!(
                    matches!(result, Err(Failure::Access)),
                    "task write denial left the old access active"
                ),
                (403, Some(503)) => assert!(matches!(result, Err(Failure::Unavailable))),
                _ => assert!(matches!(result, Ok(Outcome::Rejected))),
            }
            assert_eq!(
                reads.load(Ordering::Relaxed),
                2 + usize::from(denial == 403)
            );
            assert!(fake.vault().task_pending(&host).unwrap().is_none());
            assert_eq!(fake.vault().drafts(&host).unwrap()["one"], "Hello");
            assert_eq!(fake.server.lock().unwrap().posts.len(), 1);
        }
    }
}

#[test]
fn task_owner_controls_recheck_state_and_bring_back_destination() {
    let snapshot = |state: &str, parent: &str, answer: &str| -> TaskSnapshot {
        serde_json::from_value(json!({"can_control":true,"tasks":[
            {"id":"one","title":"Report","parent_id":parent,"project_path":"","working_path":"",
            "model":"m","permission_mode":"default","state":state,"live_output":"","approvals":[],
            "messages":[{"role":"assistant","text":answer,"at":7}]},
            {"id":"two","title":"Other","project_path":"","working_path":"","model":"m",
            "permission_mode":"default","state":"running","live_output":"","approvals":[],"messages":[]}
        ]})).unwrap()
    };
    let id = || "one".try_into().unwrap();
    let stop = Write::Command(Box::new(Command::Cancel { id: id() }));
    let resume = Write::Command(Box::new(Command::ScheduleReset { id: id() }));
    let bring_back = Write::Command(Box::new(Command::BringBack { id: id() }));
    let running = snapshot("running", "two", "A");
    let done = snapshot("completed", "two", "A");
    let mut reordered = snapshot("completed", "two", "A");
    reordered.tasks.reverse();

    assert!(
        !current(&stop, &running, &done),
        "completed task still accepted a stale Stop"
    );
    assert!(!current(&resume, &done, &running));
    assert!(!current(&bring_back, &done, &running));
    assert!(!current(
        &bring_back,
        &done,
        &snapshot("completed", "other", "A")
    ));
    assert!(!current(
        &bring_back,
        &done,
        &snapshot("completed", "two", "B")
    ));
    assert!(current(&stop, &running, &running));
    assert!(current(&resume, &done, &reordered));
    assert!(current(&bring_back, &done, &reordered));
}
