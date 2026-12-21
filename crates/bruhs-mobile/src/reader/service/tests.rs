use super::*;
use bruhs_mobile_client::{
    transport::{WireRequest, WireResponse},
    ClientResult,
};
use bruhs_models::{mobile::*, Uuid};
use bruhs_peel::companion::paired::Paired;
use peel::{Control, Input, Session};
use std::sync::{Arc, Mutex};

#[path = "../../../../bruhs-peel/examples/support/catalog.rs"]
mod fixture;
mod recovery;
#[derive(Default)]
struct Server {
    web_links: Vec<String>,
    offline: bool,
    queue: Option<super::command_tests::Memory>,
    posted: Vec<MobileCommand>,
    dropped: Option<MobileCommand>,
    lose_next: bool,
    lose_after_accept: bool,
    requests: Vec<String>,
    revoked: bool,
    wrong_thread: bool,
    no_read: bool,
    usage: bool,
    diff: bool,
    wrong_revision: bool,
    partial: bool,
    approve: bool,
    permission: Option<MobilePermission>,
    question: Option<MobileQuestion>,
    drafts: std::collections::BTreeMap<String, String>,
    commands: Option<Vec<MobileAction>>,
    files: Vec<(usize, Uuid, Option<String>)>,
    fail_file: bool,
    prompts: Vec<String>,
    prompt_error: bool,
    running: bool,
    pins: Option<BTreeSet<String>>,
    pin_error: bool,
    fallback: bool,
    preparing: bool,
    repository_review: Option<MobileLinkStatus>,
    receipt_outcome: Option<MobileCommandOutcome>,
    revoke_on_link: bool,
    linked: bool,
    occupied: bool,
    reordered: bool,
    remove_usage: bool,
    expired: bool,
    removed: bool,
    remove_during_read: bool,
    paged: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Server>>);

impl Transport for Fake {
    async fn send(&self, r: WireRequest) -> ClientResult<WireResponse> {
        if r.url.path() != "/api/mobile/command" {
            assert_eq!(r.method.as_str(), "GET");
            assert!(r.body.is_none());
        }
        assert_eq!(r.url.host_str(), Some("companion.invalid"));
        let path = r
            .url
            .as_str()
            .strip_prefix("https://companion.invalid")
            .unwrap();
        let mut state = self.0.lock().unwrap();
        state.requests.push(path.to_owned());
        if state.offline {
            return Err(bruhs_mobile_client::Failure::new(
                FailureKind::Network,
                "Disconnected",
            ));
        }
        let body = match path {
            "/api/mobile/session" => serde_json::to_vec(&MobileSessionInfo {
                device: MobileDevice {
                    name: "Tablet".into(),
                    id: Uuid::from_u128(1),
                    scopes: if state.no_read {
                        BTreeSet::new()
                    } else {
                        std::iter::once(MobileScope::Read)
                            .chain(state.usage.then_some(MobileScope::Usage))
                            .chain(state.diff.then_some(MobileScope::Diff))
                            .chain(state.diff.then_some(MobileScope::Prompt))
                            .chain(state.approve.then_some(MobileScope::Approve))
                            .chain(
                                (state.commands.is_some() || state.linked)
                                    .then_some(MobileScope::LinkedDrafts),
                            )
                            .collect()
                    },
                    revoked: state.revoked,
                    expires_at_ms: if state.expired { 0 } else { i64::MAX },
                    last_seen_ms: None,
                },
                next_sequence: 1 + state.posted.len() as u64,
                last_command: state.posted.last().map(|command| {
                    let mut receipt = accepted(command);
                    if let Some(outcome) = &state.receipt_outcome {
                        receipt.outcome = outcome.clone();
                    }
                    receipt
                }),
            }),
            "/api/mobile/command" => {
                assert_eq!(r.method.as_str(), "POST");
                let command: MobileCommand = serde_json::from_slice(&r.body.unwrap()).unwrap();
                assert_eq!(command.sequence, 1 + state.posted.len() as u64);
                let vault = Vault::new(state.queue.clone().unwrap(), false);
                assert_eq!(vault.pending(&test_host()).unwrap().as_ref(),Some(&command));
                let receipt = accepted(&command);
                if std::mem::take(&mut state.lose_next) {
                    state.dropped = Some(command.clone());
                    if state.lose_after_accept {
                        state.posted.push(command);
                    }
                    return Err(bruhs_mobile_client::Failure::new(FailureKind::Network, "lost reply"));
                }
                state.posted.push(command);
                serde_json::to_vec(&receipt)
            }
            "/api/mobile/message?thread_id=phone-1&offset=0&index=1&reference=phone-1-1"
            | "/api/mobile/message?thread_id=phone-1&offset=0&revision=v1&index=1&reference=phone-1-1" => {
                serde_json::to_vec(&MobileReadReply::Text(MobileTextPage {
                    text: "🍊abc".into(),
                    revision: "v1".into(),
                    offset: 0,
                    next_offset: Some(7),
                    source_truncated: false,
                }))
            }
            "/api/mobile/message?thread_id=phone-1&offset=7&revision=v1&index=1&reference=phone-1-1" => {
                serde_json::to_vec(&MobileReadReply::Text(MobileTextPage {
                    text: "## Summary".into(),
                    revision: if state.wrong_revision {"v2".into()} else {"v1".into()},
                    offset: 7,
                    next_offset: None,
                    source_truncated: true,
                }))
            }
            route if route.starts_with("/api/mobile/question-link?") => {
                let params=r.url.query_pairs().collect::<std::collections::BTreeMap<_,_>>();
                assert_eq!(params["thread_id"],"phone-1");
                assert_eq!(params["request_id"],"followup");
                assert_eq!(params["review_hash"],"a".repeat(64));
                assert_eq!(params["turn_generation"],"7");
                assert_eq!(params["link"],"d".repeat(64));
                let offset=params["offset"].parse().unwrap();
                if offset!=0 {assert_eq!(params["revision"],"rev");}
                serde_json::to_vec(&MobileReadReply::Text(MobileTextPage{
                    text:if offset==0 {"Café".into()}else{"second".into()},
                    revision:if state.wrong_revision {"stale".into()}else{"rev".into()},
                    offset,next_offset:(offset==0).then_some(5),source_truncated:false,
                }))
            }
            "/api/mobile/diff?thread_id=phone-1&offset=0"
            | "/api/mobile/diff?thread_id=phone-1&offset=0&revision=a" => {
                serde_json::to_vec(&MobileReadReply::Text(MobileTextPage {
                    text: "@@ -1 +1 @@\n-original\n+first\n".into(),
                    revision: "a".into(),
                    offset: 0,
                    next_offset: Some(29),
                    source_truncated: false,
                }))
            }
            "/api/mobile/diff?thread_id=phone-1&offset=29&revision=a" => {
                serde_json::to_vec(&MobileReadReply::Text(MobileTextPage {
                    text: "+second\n".into(),
                    revision: if state.wrong_revision {
                        "b".into()
                    } else {
                        "a".into()
                    },
                    offset: 29,
                    next_offset: None,
                    source_truncated: false,
                }))
            }
            "/api/mobile/limits?environment=" => {
                if state.remove_usage {
                    state.usage = false;
                }
                serde_json::to_vec(&MobileReadReply::Limits(MobileLimits {
                    rows: ["Claude", "Codex"]
                        .into_iter()
                        .map(|provider| MobileLimit {
                            provider: provider.into(),
                            name: "Weekly".into(),
                            used_percent: 24,
                            observed_at: 123,
                            pool_left: 76,
                            pool_refill: 0,
                            pace: None,
                            account_number: 1,
                            resets_at: None,
                        })
                        .collect(),
                    ..Default::default()
                }))
            }
            "/api/mobile/projects" => {
                serde_json::to_vec(&MobileReadReply::Projects(vec![MobileProject {
                    existing_only: false,
                    current: true,
                    id: Uuid::from_u128(11),
                    name: "Atlas".into(),
                    branch: None,
                }]))
            }
            route if route.starts_with("/api/mobile/linked-draft?link_id=") => {
                let id = state.posted.first().map_or(Uuid::from_u128(8), |c| c.id);
                assert_eq!(route, format!("/api/mobile/linked-draft?link_id={id}"));
                if state.revoke_on_link {
                    state.linked = false;
                }
                let status = if let Some(review) = &state.repository_review {
                    review.clone()
                } else if state.preparing {
                    state.preparing = false;
                    MobileLinkStatus::Preparing
                } else {
                    MobileLinkStatus::Ready {
                        thread_id: "created".into(),
                        model: "gpt-5.4".into(),
                        model_fallback: state.fallback,
                        without_project: false,
                    }
                };
                serde_json::to_vec(&MobileReadReply::LinkedDraft(MobileLinkedDraft {
                    link_id: id,
                    state: status,
                }))
            }
            "/api/mobile/thread?thread_id=created" => {
                let mut data = fixture::history(fixture::threads().remove(2));
                data.thread.id = "created".into();
                data.model = if state.reordered {
                    "gpt-5.5"
                } else {
                    "gpt-5.4"
                }
                .into();
                data.thread.model.clone_from(&data.model);
                if !state.occupied {
                    data.messages.clear();
                }
                serde_json::to_vec(&MobileReadReply::Thread(Box::new(data)))
            }
            "/api/mobile/threads?offset=0" => {
                serde_json::to_vec(&MobileReadReply::Threads(MobileThreadPage {
                    threads: fixture::threads()[..2].to_vec(),
                    next_offset: Some(2),
                }))
            }
            "/api/mobile/threads?offset=2" => {
                serde_json::to_vec(&MobileReadReply::Threads(MobileThreadPage {
                    threads: fixture::threads()[1..].to_vec(),
                    next_offset: None,
                }))
            }
            "/api/mobile/thread?thread_id=phone-1" => {
                state.removed |= state.remove_during_read;
                let index = if state.wrong_thread { 2 } else { 1 };
                let mut data = fixture::history(fixture::threads().remove(index));
                data.permission.clone_from(&state.permission);
                data.question.clone_from(&state.question);
                data.thread.needs_answer = data.question.is_some();
                if data.permission.is_some() {
                    data.thread.state = MobileThreadState::NeedsApproval;
                }
                if state.partial {
                    data.messages[1].byte_offset = 7;
                    data.messages[1].full_bytes += 7;
                }
                if state.running {
                    data.thread.state = MobileThreadState::Running;
                }
                if state.paged {
                    data.messages.remove(0);
                    data.next_before = Some(1);
                }
                serde_json::to_vec(&MobileReadReply::Thread(Box::new(data)))
            }
            "/api/mobile/thread?thread_id=phone-1&before=1" if state.paged => {
                let mut data = fixture::history(fixture::threads().remove(1));
                data.messages.truncate(1);
                serde_json::to_vec(&MobileReadReply::Thread(Box::new(data)))
            }
            _ => panic!("unexpected request {path}"),
        };
        drop(state);
        let body = body.unwrap();
        assert!(body.len() <= r.max_bytes);
        Ok(WireResponse {
            status: 200u16.try_into().unwrap(),
            body,
        })
    }
}

fn model(fake: Fake) -> Paired {
    Paired::new(move || {
        let state = fake.clone();
        Ok(vec![Computer::new("Laptop".into(), move || {
            let host = test_host();
            let queue = state.0.lock().unwrap().queue.clone();
            if let Some(memory) = &queue {
                Vault::new(memory.clone(), false).save_host(&host).unwrap();
            }
            let client = HostClient::new(host, state.clone(), false).unwrap();
            let saved = state.clone();
            let pins = state.0.lock().unwrap().pins.clone();
            let mut catalog = catalog(
                client,
                pins.clone().unwrap_or_else(|| ["phone-0".into()].into()),
                move |_| {
                    if saved.0.lock().unwrap().removed {
                        Err(Failure::Access)
                    } else {
                        Ok(())
                    }
                },
                queue
                    .clone()
                    .map(|memory| move || Vault::new(memory.clone(), false)),
            )?;
            if pins.is_some() {
                let source = state.clone();
                catalog.set_pin_writer(Arc::new(move |id, pinned| {
                    let mut server = source.0.lock().unwrap();
                    if server.pin_error {
                        return Err(Failure::Storage);
                    }
                    let pins = server.pins.as_mut().unwrap();
                    if pinned {
                        pins.insert(id.to_owned());
                    } else {
                        pins.remove(id);
                    }
                    drop(server);
                    Ok(())
                }));
            }
            let values = if let Some(memory) = &queue {
                Vault::new(memory.clone(), false)
                    .drafts(&test_host())
                    .unwrap()
            } else {
                state.0.lock().unwrap().drafts.clone()
            };
            let data = state.clone();
            catalog.set_preferences(
                None,
                Arc::new(|_| Ok(())),
                None,
                |_| Ok(()),
                bruhs_peel::companion::pages::Drafts {
                    values,
                    save: Arc::new(move |thread, value| {
                        if let Some(memory) = &queue {
                            let mut vault = Vault::new(memory.clone(), false);
                            let mut drafts = vault.drafts(&test_host()).unwrap();
                            drafts.insert(thread.into(), value.into());
                            return vault.save_drafts(&test_host(), &drafts).map_err(classify);
                        }
                        data.0
                            .lock()
                            .unwrap()
                            .drafts
                            .insert(thread.to_owned(), value.to_owned());
                        Ok(())
                    }),
                },
            );
            let browser = state.clone();
            catalog.set_web_opener(Arc::new(move |url| {
                browser.0.lock().unwrap().web_links.push(url.into());
                true
            }));
            let uploader = state.clone();
            use bruhs_peel::companion::question::files::{File, Files, Kind};
            catalog.set_answer_files(Files {
                pick: |kind| {
                    Box::pin(async move {
                        Ok(Some(File {
                            name: match kind {
                                Kind::Document => "test.txt",
                                Kind::Photo => "photo.jpg",
                            }
                            .into(),
                            bytes: vec![42],
                        }))
                    })
                },
                transfer: Arc::new(move |transfer| {
                    let mut server = uploader.0.lock().unwrap();
                    assert_eq!(transfer.thread, "phone-1");
                    assert_eq!(transfer.review.request_id, "followup");
                    server
                        .files
                        .push((transfer.index, transfer.id, transfer.file.map(|f| f.name)));
                    if server.fail_file {
                        Err(Failure::Unavailable)
                    } else {
                        Ok(())
                    }
                }),
            });
            catalog.set_device_inputs(bruhs_peel::companion::media::Device {
                document: || Box::pin(async { Ok(Some("notes.txt\nOne".to_owned())) }),
                permission: || Box::pin(async { Ok(()) }),
                record: || Ok(Box::new(|| Box::pin(async { Ok("spoken".to_owned()) }))),
            });
            let saved = state.clone();
            catalog.set_prompts(bruhs_peel::companion::prompts::Saved::new(
                state.0.lock().unwrap().prompts.clone(),
                Arc::new(move |previous, next| {
                    let mut target = saved.0.lock().unwrap();
                    assert_eq!(target.prompts, previous);
                    if target.prompt_error {
                        return Err(Failure::Storage);
                    }
                    target.prompts = next.to_vec();
                    drop(target);
                    Ok(())
                }),
            ));
            if state.0.lock().unwrap().commands.is_some() {
                let target = state.clone();
                catalog = catalog.with_commands(Arc::new(move |action| {
                    use bruhs_peel::companion::commands::Outcome;
                    let status = if matches!(action, MobileAction::OpenLinkedDraft { .. }) {
                        Outcome::Opened(Uuid::from_u128(8))
                    } else {
                        Outcome::Accepted
                    };
                    target
                        .0
                        .lock()
                        .unwrap()
                        .commands
                        .as_mut()
                        .unwrap()
                        .push(action);
                    Ok(status)
                }));
            }
            Ok(catalog)
        })])
    })
}

fn finish(ui: &mut Session<Paired>) {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    let ready = pending.pop().unwrap().run().unwrap();
    assert!(ui.complete(ready));
}

fn finish_reconnect_timer(ui: &mut Session<Paired>) {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    let timer = pending.pop().unwrap();
    assert_eq!(timer.delay(), Some(std::time::Duration::from_secs(5)));
    assert!(ui.complete(timer.run().unwrap()));
}

fn finish_session_check(ui: &mut Session<Paired>, fake: &Fake) {
    let before = fake.0.lock().unwrap().requests.len();
    finish(ui);
    assert_eq!(
        &fake.0.lock().unwrap().requests[before..],
        &["/api/mobile/session"]
    );
}

fn connect(fake: &Fake) -> Session<Paired> {
    let initial_requests = fake.0.lock().unwrap().requests.len();
    let mut ui = Session::with_scroll_areas(model(fake.clone()), 390., 844.);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert_eq!(fake.0.lock().unwrap().requests.len(), initial_requests);
    assert!(ui.input("hosts", Input::Open(0)));
    finish(&mut ui);
    ui
}

#[test]
fn reader_combines_pages_and_opens_unicode_history_without_write_controls() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    let expected = Session::new(fixture::sample(), 390., 844.);
    for name in ["working", "results"] {
        let Control::List { rows, .. } = &ui.node(name).unwrap().control else {
            panic!("missing {name}")
        };
        let Control::List {
            rows: reference, ..
        } = &expected.node(name).unwrap().control
        else {
            panic!("missing reference {name}")
        };
        assert_eq!(rows.items(), reference.items());
    }
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.node("pin").is_none());
    assert!(ui.node("view-diff").is_none());
    assert!(ui.node("message").is_none());
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("transcript")
    };
    assert!(text.text().contains("Review café"));
    assert!(text.text().contains("café 👩🏽‍💻"));
    assert_eq!(fake.0.lock().unwrap().requests.len(), 5);
    assert!(ui.input("refresh", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("disconnect", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("history").is_none());
    assert!(ui.node("computers").is_some());
}

#[test]
fn reader_rejects_revoked_expired_and_unscoped_sessions_before_catalog() {
    for server in [
        Server {
            revoked: true,
            ..Default::default()
        },
        Server {
            no_read: true,
            ..Default::default()
        },
        Server {
            expired: true,
            ..Default::default()
        },
    ] {
        let fake = Fake(Arc::new(Mutex::new(server)));
        let ui = connect(&fake);
        assert!(ui.node("error").is_some());
        assert!(ui.node("results").is_none());
        assert_eq!(fake.0.lock().unwrap().requests, ["/api/mobile/session"]);
    }
}

#[test]
fn reader_drops_history_when_pairing_changes_or_snapshot_has_wrong_identity() {
    for removed in [true, false] {
        let fake = Fake::default();
        let mut ui = connect(&fake);
        ui.input("results", Input::Open(1));
        finish(&mut ui);
        assert!(ui.node("history").is_some());
        {
            let mut state = fake.0.lock().unwrap();
            state.removed = removed;
            state.wrong_thread = !removed;
        }
        ui.input("refresh", Input::Activate);
        finish(&mut ui);
        assert!(ui.node("history").is_none());
        assert!(ui.node("error").is_some());
        assert_eq!(
            fake.0.lock().unwrap().requests.len(),
            if removed { 5 } else { 7 }
        );
    }
}

#[test]
fn reader_discards_a_response_if_the_pairing_disappears_in_flight() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    fake.0.lock().unwrap().remove_during_read = true;
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.node("history").is_none());
    assert!(ui.node("error").is_some());
}

#[test]
fn reader_fetches_earlier_messages_with_checked_access_and_discards_late_pages() {
    let fake = Fake::default();
    fake.0.lock().unwrap().paged = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("earlier", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("back", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("earlier", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("earlier").is_none());
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("transcript")
    };
    assert!(text.text().contains("What changed in Review café?"));
    assert!(text.starts_at_top());
    assert!(fake.0.lock().unwrap().requests.ends_with(&[
        "/api/mobile/session".into(),
        "/api/mobile/thread?thread_id=phone-1&before=1".into(),
    ]));
}

#[test]
fn reader_checks_usage_scope_before_and_after_each_read() {
    for (initial, revoke) in [(false, false), (true, true)] {
        let fake = Fake::default();
        {
            let mut state = fake.0.lock().unwrap();
            state.usage = initial;
            state.remove_usage = revoke;
        }
        let mut ui = connect(&fake);
        assert!(ui.node("new-thread").is_none());
        assert!(ui.input("usage", Input::Activate));
        if initial {
            finish(&mut ui);
            assert!(ui.node("error").is_some());
            assert_eq!(fake.0.lock().unwrap().requests.len(), 6);
        } else {
            assert!(ui.node("usage-access").is_some());
            assert!(ui.take_requests().is_empty());
            assert_eq!(fake.0.lock().unwrap().requests.len(), 3);
        }
        assert!(ui.node("usage-data").is_none());
    }
}

#[test]
fn reader_filters_limits_locally_and_cancels_work_after_tab_change() {
    let fake = Fake::default();
    fake.0.lock().unwrap().usage = true;
    let mut ui = connect(&fake);
    assert!(ui.input("usage", Input::Activate));
    finish(&mut ui);
    for (key, count) in [("cancel-filters", 2), ("apply-filters", 1)] {
        assert!(ui.input("edit-filters", Input::Activate));
        assert!(ui.input("filter-options", Input::Open(2)));
        assert!(ui.input(key, Input::Activate));
        let Control::List { rows, .. } = &ui.node("usage-data").unwrap().control else {
            panic!("expected limits");
        };
        assert_eq!(rows.items().len(), count);
        assert_eq!(rows.items()[0].label.as_ref(), "Codex, Weekly, 76% left");
        if count == 2 {
            assert_eq!(rows.items()[1].label.as_ref(), "Claude, Weekly, 76% left");
        }
        assert!(ui.take_requests().is_empty());
    }
    assert!(ui.input("refresh-usage", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("threads", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("usage-data").is_none());
    assert!(ui.node("results").is_some());
}

#[test]
fn reader_pages_changes_by_revision_and_discards_late_diff_without_losing_draft() {
    let fake = Fake::default();
    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("message", Input::Edit("Keep this draft".into())));
    assert!(ui.input("view-diff", Input::Activate));
    finish(&mut ui);
    let text = |ui: &Session<Paired>| {
        let Control::Document { text, .. } = &ui.node("diff").unwrap().control else {
            panic!("diff");
        };
        text.text()
    };
    assert!(text(&ui).contains("1  +first"));
    assert!(ui.input("next", Input::Activate));
    finish(&mut ui);
    assert!(text(&ui).contains("+second"));
    assert!(ui.input("previous", Input::Activate));
    finish(&mut ui);
    fake.0.lock().unwrap().wrong_revision = true;
    assert!(ui.input("next", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("diff-error").is_some());
    assert!(!text(&ui).contains("+second"));
    assert!(ui.input("reload", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("back", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("diff").is_none());
    assert_eq!(fake.0.lock().unwrap().drafts["phone-1"], "Keep this draft");
    assert!(ui.input("disconnect", Input::Activate));
    let mut restored = connect(&fake);
    assert!(restored.input("results", Input::Open(1)));
    finish(&mut restored);
    let Control::Editor { value, .. } = &restored.node("message").unwrap().control else {
        panic!("draft");
    };
    assert_eq!(value, "Keep this draft");
}

fn allow_binding(ui: &Session<Paired>) -> peel::ButtonBinding {
    let Control::Button {
        binding: Some(id), ..
    } = &ui.node("allow").unwrap().control
    else {
        panic!("approval needs a stable binding")
    };
    id.clone()
}

#[test]
fn reader_approval_keeps_the_review_scrolled_when_editing_a_draft() {
    let fake = Fake::default();
    {
        let mut server = fake.0.lock().unwrap();
        server.approve = true;
        server.diff = true;
        server.commands = Some(Vec::new());
        server.permission = Some(MobilePermission {
            request_id: "read".into(),
            turn_generation: 3,
            review_hash: "c".repeat(64),
            tool: "Review file".into(),
            input: "long review\n".repeat(200),
            can_allow: true,
        });
    }
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    let review = |ui: &Session<Paired>| {
        let Control::Document { text, .. } = &ui.node("approval-review").unwrap().control else {
            panic!()
        };
        text.clone()
    };
    let original = review(&ui);
    let button = allow_binding(&ui);
    assert!(original.starts_at_top());
    assert!(ui.input("message", Input::Edit("Keep".into())));
    assert!(review(&ui).appended_since(&original).is_some());
    assert!(button == allow_binding(&ui));
    ui.set_active(false);
    assert!(!ui.input("allow", Input::Activate));
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    assert!(ui.input("allow", Input::Activate));
    finish(&mut ui);
    let server = fake.0.lock().unwrap();
    assert_eq!(server.drafts["phone-1"], "Keep");
    assert!(matches!(
        server.commands.as_deref(),
        Some([MobileAction::Permission {
            decision: MobileDecision::Allow,
            ..
        }])
    ));
    drop(server);
}

#[test]
fn reader_approval_checks_the_visible_request_and_does_not_require_prompt_access() {
    let fake = Fake::default();
    let permission = MobilePermission {
        request_id: "read".into(),
        turn_generation: 42,
        review_hash: "a".repeat(64),
        tool: "Review file".into(),
        input: "notes.txt\n🍊".into(),
        can_allow: true,
    };
    fake.0.lock().unwrap().permission = Some(permission);
    let open = || {
        let mut ui = connect(&fake);
        assert!(ui.input("results", Input::Open(1)));
        finish(&mut ui);
        ui
    };
    for (scope, writes) in [(true, false), (false, true)] {
        {
            let mut server = fake.0.lock().unwrap();
            server.approve = scope;
            server.commands = writes.then(Vec::new);
        }
        let mut ui = open();
        assert!(ui.node("approve-on-computer").is_some());
        assert!(!ui.input("allow", Input::Activate));
        assert!(!ui.input("deny", Input::Activate));
        assert!(ui.take_requests().is_empty());
    }
    fake.0.lock().unwrap().approve = true;
    let mut ui = open();
    assert!(ui.node("send").is_none());
    let Control::Document { text, .. } = &ui.node("approval-review").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Review file\nnotes.txt\n🍊"));
    let Control::Button { action, .. } = &ui.node("allow").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    let old_button = allow_binding(&ui);
    {
        let mut server = fake.0.lock().unwrap();
        let request = server.permission.as_mut().unwrap();
        request.review_hash = "b".repeat(64);
        request.input = "changed".into();
        drop(server);
    }
    assert!(ui.input("refresh", Input::Activate));
    finish(&mut ui);
    assert!(old_button != allow_binding(&ui));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    fake.0
        .lock()
        .unwrap()
        .permission
        .as_mut()
        .unwrap()
        .can_allow = false;
    assert!(ui.input("refresh", Input::Activate));
    finish(&mut ui);
    assert!(!ui.input("allow", Input::Activate));
    assert!(ui.input("deny", Input::Activate));
    assert!(!ui.input("deny", Input::Activate));
    finish(&mut ui);
    fake.0.lock().unwrap().permission = None;
    finish(&mut ui);
    assert!(ui.node("approval-review").is_none());
    assert_eq!(
        fake.0.lock().unwrap().commands.as_deref().unwrap(),
        &[MobileAction::Permission {
            thread_id: "phone-1".into(),
            turn_generation: 42,
            request_id: "read".into(),
            review_hash: "b".repeat(64),
            decision: MobileDecision::Deny,
        }]
    );
}

fn queued_reply() -> (Fake, Vault<super::command_tests::Memory>, Session<Paired>) {
    let fake = Fake::default();
    let memory = super::command_tests::Memory::default();
    fake.0.lock().unwrap().queue = Some(memory.clone());
    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("message", Input::Edit(" keep this 🍊 ".into())));
    fake.0.lock().unwrap().offline = true;
    assert!(ui.input("refresh", Input::Activate));
    finish(&mut ui);
    assert!(
        ui.node("message").is_some(),
        "a failed refresh hid the draft"
    );
    assert_eq!(ui.node("send").unwrap().control.name(), "Queue reply");
    assert!(ui.input("send", Input::Activate));
    assert_eq!(ui.node("send").unwrap().control.name(), "Queued");
    assert!(!ui.input("send", Input::Activate));
    assert!(fake.0.lock().unwrap().posted.is_empty());
    (fake, Vault::new(memory, false), ui)
}

#[test]
fn outbox_keeps_an_open_draft_available_across_lost_connectivity() {
    let (fake, vault, mut ui) = queued_reply();
    let host = test_host();
    let item = vault.workspace(&host).unwrap().outbox.remove(0);
    assert!(item.matches("phone-1", "keep this 🍊"));
    let timer = ui.take_requests().pop().unwrap();
    assert!(timer.delay().is_some());
    ui.set_active(false);
    assert!(timer.run().is_none());
    ui.set_active(true);
    let work = ui.take_requests().pop().unwrap();
    ui.set_active(false);
    fake.0.lock().unwrap().offline = false;
    assert!(work.run().is_none());
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert!(vault.pending(&host).unwrap().is_none());
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    let delivered = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("message", Input::Edit("new text".into())));
    assert!(ui.complete(delivered));
    finish(&mut ui);
    assert_eq!(vault.drafts(&host).unwrap()["phone-1"], "new text");
    assert!(vault.workspace(&host).unwrap().outbox.is_empty());
    assert!(vault.pending(&host).unwrap().is_none());
    assert!(ui.node("outbox").is_none());
    assert_eq!(ui.node("send").unwrap().control.name(), "Send");
    assert_eq!(
        fake.0.lock().unwrap().posted,
        vec![MobileCommand {
            id: item.id,
            sequence: 1,
            action: item.action()
        }]
    );
}

#[test]
fn outbox_remains_removable_while_the_computer_is_unreachable() {
    let (fake, vault, mut ui) = queued_reply();
    finish_reconnect_timer(&mut ui);
    let check = ui.take_requests().pop().unwrap();
    fake.0.lock().unwrap().offline = false;
    let late = check.run().unwrap();
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.input("remove-queued", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.take_requests().is_empty());
    assert!(vault.workspace(&test_host()).unwrap().outbox.is_empty());
    assert_eq!(
        vault.drafts(&test_host()).unwrap()["phone-1"],
        " keep this 🍊 "
    );
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert!(vault.pending(&test_host()).unwrap().is_none());
}

#[test]
fn outbox_removes_only_the_selected_reply_then_resumes_in_order_after_restart() {
    let (fake, vault, mut ui) = queued_reply();
    let host = test_host();
    for text in ["remove me", "last reply"] {
        assert!(ui.input("message", Input::Edit(text.into())));
        assert!(ui.input("send", Input::Activate));
    }
    let mut expected = vault.workspace(&host).unwrap().outbox;
    assert_eq!(expected.len(), 3);
    assert_eq!(expected.remove(1).text, "remove me");
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.input("queued-replies", Input::Open(1)));
    assert!(ui.input("remove-queued", Input::Activate));
    assert_eq!(vault.workspace(&host).unwrap().outbox, expected);
    drop(ui);
    fake.0.lock().unwrap().offline = false;
    let mut ui = connect(&fake);
    finish(&mut ui);
    assert_eq!(fake.0.lock().unwrap().posted.len(), 1);
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(vault.pending(&host).unwrap().is_none());
    assert!(vault.workspace(&host).unwrap().outbox.is_empty());
    assert!(vault.drafts(&host).unwrap().is_empty());
    assert!(ui.node("outbox").is_none());
    let sent = fake.0.lock().unwrap().posted.clone();
    assert_eq!(sent.len(), 2);
    for (command, item) in sent.iter().zip(expected) {
        assert_eq!(command.id, item.id);
        assert_eq!(command.action, item.action());
    }
}

#[test]
fn outbox_does_not_post_if_a_pairing_loses_prompt_scope() {
    let (fake, vault, mut ui) = queued_reply();
    fake.0.lock().unwrap().offline = false;
    fake.0.lock().unwrap().diff = false;
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("error").is_some());
    let mut read_only = connect(&fake);
    assert!(read_only.node("outbox").is_none());
    assert!(read_only.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert_eq!(vault.workspace(&test_host()).unwrap().outbox.len(), 1);
}

#[test]
fn outbox_finishes_interrupted_cleanup_after_restart_without_reposting() {
    let (fake, vault, mut ui) = queued_reply();
    let host = test_host();
    fake.0.lock().unwrap().offline = false;
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    fake.0
        .lock()
        .unwrap()
        .queue
        .as_ref()
        .unwrap()
        .fail_remove
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(ui.complete(result));
    assert!(vault.workspace(&host).unwrap().outbox.is_empty());
    assert!(vault.pending(&host).unwrap().is_some());
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.node("queue-notice").is_some());
    assert!(ui.node("remove-queued").is_none());
    drop(ui);

    let mut restarted = connect(&fake);
    finish(&mut restarted);
    assert!(restarted.node("outbox").is_none());
    assert!(vault.pending(&host).unwrap().is_none());
    assert!(vault.drafts(&host).unwrap().is_empty());
    assert_eq!(fake.0.lock().unwrap().posted.len(), 1);
}

#[test]
fn outbox_recovers_a_lost_acknowledgment_without_repeating_the_post() {
    let (fake, vault, mut ui) = queued_reply();
    fake.0.lock().unwrap().offline = false;
    fake.0.lock().unwrap().lose_next = true;
    fake.0.lock().unwrap().lose_after_accept = true;
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("outbox").is_none());
    assert!(vault.pending(&test_host()).unwrap().is_none());
    assert!(vault.drafts(&test_host()).unwrap().is_empty());
    let server = fake.0.lock().unwrap();
    assert_eq!(
        server
            .requests
            .iter()
            .filter(|s| *s == "/api/mobile/command")
            .count(),
        1
    );
    assert_eq!(server.posted.len(), 1);
}

#[test]
fn outbox_requires_an_explicit_exact_retry_after_a_lost_request() {
    let (fake, vault, mut ui) = queued_reply();
    let host = test_host();
    fake.0.lock().unwrap().offline = false;
    fake.0.lock().unwrap().lose_next = true;
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    finish(&mut ui);
    let command = fake.0.lock().unwrap().dropped.clone().unwrap();
    assert_eq!(vault.pending(&host).unwrap().as_ref(), Some(&command));
    drop(ui);

    let mut ui = connect(&fake);
    finish_session_check(&mut ui, &fake);
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.node("remove-queued").is_none());
    assert!(ui.input("check-queued", Input::Activate));
    finish(&mut ui);
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert!(ui.input("retry-queued", Input::Activate));
    assert!(!ui.input("retry-queued", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("empty-outbox").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(vault.pending(&host).unwrap().is_none());
    assert!(vault.workspace(&host).unwrap().outbox.is_empty());
    assert_eq!(fake.0.lock().unwrap().posted, vec![command]);
}

#[test]
fn reader_commands_preserve_new_edits_and_block_duplicate_submissions() {
    let fake = Fake::default();
    fake.0.lock().unwrap().commands = Some(Vec::new());
    let mut denied = connect(&fake);
    assert!(denied.input("results", Input::Open(1)));
    finish(&mut denied);
    assert!(denied.node("send").is_none());

    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(!ui.input("send", Input::Activate));
    for invalid in [" /run".to_owned(), "界".repeat(RESPONSE_BYTES / 3 + 1)] {
        assert!(ui.input("message", Input::Edit(invalid)));
        assert!(ui.input("send", Input::Activate));
        assert!(ui.take_requests().is_empty());
        assert!(ui.node("draft-mode").is_some());
    }
    for (sent, replacement) in [("first", "changed"), ("second", "")] {
        assert!(ui.input("message", Input::Edit(format!(" {sent} "))));
        assert!(ui.input("send", Input::Activate));
        for id in ["send", "back", "refresh", "disconnect", "view-diff"] {
            assert!(!ui.input(id, Input::Activate), "{id}");
        }
        if !replacement.is_empty() {
            assert!(ui.input("message", Input::Edit(replacement.into())));
        }
        finish(&mut ui);
        assert!(!ui.input("send", Input::Activate));
        finish(&mut ui);
        assert_eq!(fake.0.lock().unwrap().drafts["phone-1"], replacement);
    }
    assert_eq!(
        fake.0.lock().unwrap().commands.as_deref().unwrap(),
        ["first", "second"].map(|text| MobileAction::Prompt {
            thread_id: "phone-1".into(),
            text: text.into(),
        })
    );
}

#[test]
fn reader_saved_prompts_round_trip_and_storage_errors_leave_the_original_intact() {
    fn open_panel(ui: &mut Session<Paired>) {
        assert!(ui.input("thread-options", Input::Activate));
        assert!(ui.input("saved-prompts", Input::Activate));
    }
    let fake = Fake::default();
    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("message", Input::Edit("  Keep café  ".into())));
    open_panel(&mut ui);
    assert!(ui.input("save-draft", Input::Activate));
    assert!(!ui.input("save-draft", Input::Activate));
    assert!(ui.input("close-panel", Input::Activate));
    assert!(ui.input("message", Input::Edit("New".into())));
    drop(ui);
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    open_panel(&mut ui);
    assert!(ui.input("prompt-list", Input::Open(0)));
    assert_eq!(fake.0.lock().unwrap().drafts["phone-1"], "New\n\nKeep café");
    open_panel(&mut ui);
    fake.0.lock().unwrap().prompt_error = true;
    assert!(ui.input("remove-saved", Input::Activate));
    assert!(ui.input("prompt-list", Input::Open(0)));
    assert!(ui.node("prompt-error").is_some());
    assert_eq!(fake.0.lock().unwrap().prompts, ["Keep café"]);
    fake.0.lock().unwrap().prompt_error = false;
    assert!(ui.input("prompt-list", Input::Open(0)));
    assert!(ui.node("empty-prompts").is_some());
    assert!(fake.0.lock().unwrap().prompts.is_empty());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn reader_follows_only_the_open_running_turn_and_discards_late_ticks() {
    let fake = Fake::default();
    fake.0.lock().unwrap().running = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    let mut ticks = ui.take_requests();
    assert_eq!(ticks.len(), 1);
    let tick = ticks.pop().unwrap();
    assert_eq!(
        tick.delay(),
        Some(std::time::Duration::from_millis(REFRESH_MS))
    );
    let late = tick.run().unwrap();
    assert!(ui.input("back", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("working", Input::Open(1)));
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.node("refresh").unwrap().control.name(), "Refresh");
    fake.0.lock().unwrap().running = false;
    finish(&mut ui);
    assert!(ui
        .node("status")
        .unwrap()
        .control
        .name()
        .contains("Needs approval"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn pull_request_link_requires_an_explicit_current_checkout_and_only_opens_a_draft() {
    for case in [
        "plain",
        "uncertain",
        "short",
        "changed",
        "revoked",
        "without",
        "lost receipt",
        "clone",
        "existing",
    ] {
        let fake = Fake::default();
        let memory = super::command_tests::Memory::default();
        let mut server = fake.0.lock().unwrap();
        server.queue = Some(memory.clone());
        server.diff = true;
        server.linked = true;
        let checkout = MobileLinkStatus::Checkout {
            project: "Orchard".into(),
            error: None,
        };
        server.repository_review = match case {
            "clone" => Some(MobileLinkStatus::MissingRepository {
                repository: "orchard/peel".into(),
                clone_parent: Some("/projects".into()),
                error: None,
            }),
            "existing" => None,
            _ => Some(checkout.clone()),
        };
        drop(server);
        let host = test_host();
        let mut vault = Vault::new(memory, false);
        vault.save_host(&host).unwrap();
        vault
            .save_drafts(&host, &[("created".to_owned(), "Keep".to_owned())].into())
            .unwrap();
        let mut ui = connect(&fake);
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("change-project", Input::Activate));
        assert!(
            ui.input("pull-request", Input::Activate),
            "missing pull request entry"
        );
        for invalid in [
            "https://github.com.example/owner/repo/pull/2",
            "owner/repo#0",
            "bruhs://new?prompt=hello",
            "bruhs://new?pr=a%2Fb%231&pr=a%2Fb%232",
        ] {
            assert!(ui.input("pull-link", Input::Edit(invalid.into())));
            assert!(!ui.input("use-pull", Input::Activate));
        }
        let link = match case {
            "plain" => "https://github.com/orchard/peel/pull/42",
            "short" => "orchard/peel#42",
            "clone" => "https://bruhs.ai/prompt#/new?pr=orchard%2Fpeel%2342&prompt=Review",
            _ => "bruhs://new?pr=orchard%2Fpeel%2342&prompt=Re%E2%80%8Bview",
        };
        assert!(ui.input("pull-link", Input::Edit(link.into())));
        assert!(ui.input("use-pull", Input::Activate));
        assert!(ui.node("model").is_none());
        if !matches!(case, "clone" | "plain" | "short") {
            assert!(ui.node("hidden-removed").is_some());
        }
        assert!(ui.input("prepare-pull", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        let server = fake.0.lock().unwrap();
        assert_eq!(server.posted.len(), 1);
        assert_eq!(
            server.posted[0].action,
            MobileAction::OpenLinkedDraft {
                target: MobileLinkTarget {
                    project_id: None,
                    repository: None,
                    provider: None,
                    model: None,
                    pull_request: Some("orchard/peel#42".into()),
                }
            }
        );
        let id = server.posted[0].id;
        drop(server);
        if case == "clone" {
            assert!(ui.input("confirm-clone", Input::Activate));
            finish(&mut ui);
            fake.0.lock().unwrap().repository_review = Some(checkout);
            finish(&mut ui);
        }
        if case != "existing" {
            assert!(ui.node("checkout-notice").is_some());
            assert!(ui.node("pull-computer").is_some());
            assert!(ui.node("pull-target").is_some());
            let mut server = fake.0.lock().unwrap();
            match case {
                "changed" => {
                    server.repository_review = Some(MobileLinkStatus::Checkout {
                        project: "Different".into(),
                        error: None,
                    })
                }
                "revoked" => server.linked = false,
                "uncertain" => server.lose_next = true,
                "lost receipt" => {
                    server.lose_next = true;
                    server.lose_after_accept = true;
                }
                _ => {}
            }
            drop(server);
            let (key, choice) = if case == "without" {
                ("without-project", MobileLinkChoice::WithoutProject)
            } else {
                ("confirm-checkout", MobileLinkChoice::Checkout)
            };
            assert!(ui.input(key, Input::Activate));
            assert!(!ui.input(key, Input::Activate));
            finish(&mut ui);
            let mut server = fake.0.lock().unwrap();
            if case == "uncertain" {
                assert_eq!(server.posted.len(), 1);
                let missing = server.dropped.clone().unwrap();
                assert_eq!(vault.pending(&host).unwrap().as_ref(), Some(&missing));
                drop(server);
                assert!(ui.input("close-progress", Input::Activate));
                assert!(ui.input("back", Input::Activate));
                assert!(
                    ui.input("outbox", Input::Activate),
                    "lost checkout hidden until restart"
                );
                assert!(ui.input("recover-link", Input::Activate));
                finish_session_check(&mut ui, &fake);
                assert!(ui.node("retry-queued").is_none());
                assert_eq!(fake.0.lock().unwrap().posted.len(), 1);
                assert_eq!(vault.pending(&host).unwrap().as_ref(), Some(&missing));
                continue;
            }
            if matches!(case, "changed" | "revoked") {
                assert_eq!(server.posted.len(), 1);
                continue;
            }
            assert_eq!(
                server.posted.last().unwrap().action,
                MobileAction::ContinueLinkedDraft {
                    link_id: id,
                    choice
                }
            );
            server.repository_review = None;
            drop(server);
            finish(&mut ui);
        }
        assert!(ui.take_requests().is_empty());
        assert_eq!(vault.drafts(&host).unwrap()["created"], "Keep");
        assert!(ui.input("open-draft", Input::Activate));
        finish(&mut ui);
        assert!(ui.take_requests().is_empty());
        assert_eq!(
            vault.drafts(&host).unwrap()["created"],
            if matches!(case, "plain" | "short") {
                "Keep"
            } else {
                "Keep\nReview"
            }
        );
        assert_eq!(
            fake.0.lock().unwrap().posted.len(),
            match case {
                "existing" => 1,
                "clone" => 3,
                _ => 2,
            }
        );
        assert!(vault.pending(&host).unwrap().is_none());
    }
}

#[test]
fn repository_confirmation_binds_clone_to_reviewed_destination_and_retains_unbound_prompt() {
    for case in [
        "clone",
        "lost receipt",
        "without",
        "cancel",
        "changed",
        "revoked",
        "wrong repository",
    ] {
        let fake = Fake::default();
        let memory = super::command_tests::Memory::default();
        let mut server = fake.0.lock().unwrap();
        server.queue = Some(memory.clone());
        server.diff = true;
        server.linked = true;
        server.repository_review = Some(MobileLinkStatus::MissingRepository {
            repository: if case == "wrong repository" {
                "other/project"
            } else {
                "orchard/peel"
            }
            .into(),
            clone_parent: (case != "without").then(|| "/projects".into()),
            error: None,
        });
        drop(server);
        let mut ui = connect(&fake);
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("draft", Input::Edit("First prompt".into())));
        assert!(ui.input("change-project", Input::Activate));
        assert!(ui.input("clone", Input::Activate));
        assert!(ui.input("repository", Input::Edit("orchard/peel".into())));
        assert!(ui.input("use", Input::Activate));
        assert!(ui.input("create-send", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        assert_eq!(fake.0.lock().unwrap().posted.len(), 1);
        if case == "wrong repository" {
            assert!(ui.node("confirm-clone").is_none());
            assert!(ui.node("without-project").is_none());
            assert!(ui.take_requests().is_empty());
            continue;
        }
        assert!(ui.node("confirm-clone").is_some());
        if case == "lost receipt" {
            let mut server = fake.0.lock().unwrap();
            server.lose_next = true;
            server.lose_after_accept = true;
        }
        if case == "cancel" {
            assert!(ui.input("close-progress", Input::Activate));
            assert!(ui.node("draft").is_some());
            assert!(ui.take_requests().is_empty());
            continue;
        }
        if case == "changed" {
            fake.0.lock().unwrap().repository_review = Some(MobileLinkStatus::MissingRepository {
                repository: "orchard/peel".into(),
                clone_parent: Some("/different".into()),
                error: None,
            });
        }
        if case == "revoked" {
            fake.0.lock().unwrap().diff = false;
        }
        let (key, choice) = if case == "without" {
            assert!(!ui.input("confirm-clone", Input::Activate));
            ("without-project", MobileLinkChoice::WithoutProject)
        } else {
            ("confirm-clone", MobileLinkChoice::Clone)
        };
        assert!(ui.input(key, Input::Activate));
        assert!(!ui.input(key, Input::Activate));
        finish(&mut ui);
        let mut server = fake.0.lock().unwrap();
        if matches!(case, "changed" | "revoked") {
            assert_eq!(server.posted.len(), 1);
            if case == "changed" {
                assert!(ui.node("check-thread").is_some());
            }
            continue;
        }
        assert_eq!(
            server.posted[1].action,
            MobileAction::ContinueLinkedDraft {
                link_id: server.posted[0].id,
                choice,
            }
        );
        server.repository_review = None;
        drop(server);
        finish(&mut ui);
        finish(&mut ui);
        if matches!(case, "clone" | "lost receipt") {
            finish(&mut ui);
            finish(&mut ui);
            let server = fake.0.lock().unwrap();
            assert_eq!(server.posted.len(), 3);
            assert_eq!(
                server.posted[2].action,
                MobileAction::Prompt {
                    thread_id: "created".into(),
                    text: "First prompt".into()
                }
            );
        } else {
            assert_eq!(fake.0.lock().unwrap().posted.len(), 2);
            assert_eq!(
                Vault::new(memory, false).drafts(&test_host()).unwrap()["created"],
                "First prompt"
            );
        }
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn reader_binds_the_first_prompt_to_an_empty_confirmed_thread_once() {
    for case in [
        "send",
        "fallback",
        "changed model",
        "messages",
        "draft",
        "cancel",
    ] {
        let fake = Fake::default();
        let mut server = fake.0.lock().unwrap();
        server.commands = Some(vec![]);
        server.diff = true;
        server.preparing = true;
        server.fallback = case == "fallback";
        server.occupied = case == "messages";
        server.reordered = case == "changed model";
        if case == "draft" {
            server.drafts.insert("created".into(), "Prior".into());
        }
        drop(server);
        let mut ui = connect(&fake);
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("draft", Input::Edit("First prompt".into())));
        assert!(ui.input("create-send", Input::Activate));
        assert!(!ui.input("create-send", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        if case == "cancel" {
            let tick = ui.take_requests().pop().unwrap().run().unwrap();
            assert!(ui.input("close-progress", Input::Activate));
            assert!(!ui.complete(tick));
            assert!(ui.node("draft").is_some());
        } else {
            finish(&mut ui);
            finish(&mut ui);
            finish(&mut ui);
            if case == "send" {
                finish(&mut ui);
                finish(&mut ui);
            } else {
                assert!(ui.node("draft-mode").is_some());
            }
        }
        assert!(ui.take_requests().is_empty());
        let server = fake.0.lock().unwrap();
        let actions = server.commands.as_ref().unwrap();
        assert_eq!(actions.len(), if case == "send" { 2 } else { 1 }, "{case}");
        let MobileAction::OpenLinkedDraft { target } = &actions[0] else {
            panic!("expected reservation")
        };
        assert_eq!(target.project_id, Some(Uuid::from_u128(11)));
        if case == "send" {
            assert_eq!(
                actions[1],
                MobileAction::Prompt {
                    thread_id: "created".into(),
                    text: "First prompt".into()
                }
            );
            assert_eq!(server.drafts["created"], "");
        } else if case != "cancel" {
            assert_eq!(
                server.drafts["created"],
                if case == "draft" {
                    "Prior\nFirst prompt"
                } else {
                    "First prompt"
                }
            );
        }
    }
}

#[test]
fn reader_local_pin_is_committed_only_after_a_successful_write() {
    let fake = Fake::default();
    fake.0.lock().unwrap().pins = Some(BTreeSet::new());
    let open = || {
        let mut ui = connect(&fake);
        assert!(ui.input("results", Input::Open(1)));
        finish(&mut ui);
        ui
    };
    let mut ui = open();
    fake.0.lock().unwrap().pin_error = true;
    assert!(ui.input("pin", Input::Activate));
    assert!(ui.node("pin-error").is_some());
    assert_eq!(ui.node("pin").unwrap().control.name(), "Pin");
    fake.0.lock().unwrap().pin_error = false;
    assert!(ui.input("pin", Input::Activate));
    assert!(ui.node("pin-error").is_none());
    let mut resumed = open();
    assert_eq!(resumed.node("pin").unwrap().control.name(), "Unpin");
    assert!(resumed.input("pin", Input::Activate));
    assert!(fake.0.lock().unwrap().pins.as_ref().unwrap().is_empty());
}

#[test]
fn reader_media_is_bound_to_the_foreground_thread_and_never_submits() {
    use bruhs_peel::companion::{media::Edit, Action};
    let fake = Fake::default();
    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("message", Input::Edit("Draft".into())));
    ui.dispatch(Action::Media(Edit::Document));
    ui.poll_local(|| {});
    let draft = || fake.0.lock().unwrap().drafts["phone-1"].clone();
    assert_eq!(draft(), "Draft\n\nnotes.txt\nOne");
    for lost_focus in [true, false] {
        ui.dispatch(Action::Media(Edit::Dictate));
        if lost_focus {
            ui.set_active(false);
            ui.set_active(true);
        }
        ui.poll_local(|| {});
        ui.dispatch(Action::Media(Edit::Dictate));
        ui.poll_local(|| {});
        ui.set_active(false);
        ui.set_active(true);
        assert!(ui.take_requests().is_empty());
        assert_eq!(draft().ends_with("spoken"), !lost_focus);
    }
    ui.dispatch(Action::Media(Edit::Document));
    assert!(ui.input("back", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(draft(), "Draft\n\nnotes.txt\nOne spoken");
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    let long = "x".repeat(RESPONSE_BYTES);
    assert!(ui.input("message", Input::Edit(long.clone())));
    ui.dispatch(Action::Media(Edit::Document));
    ui.poll_local(|| {});
    assert_eq!(draft(), long);
    assert!(ui
        .node("draft-mode")
        .unwrap()
        .control
        .name()
        .contains("32 KiB"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn reader_full_message_uses_read_scope_and_keeps_revision_and_byte_offset() {
    let fake = Fake::default();
    fake.0.lock().unwrap().partial = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.node("view-diff").is_none());
    assert!(!ui.input("full-messages", Input::Open(0)));
    assert!(ui.input("full-messages", Input::Open(1)));
    finish(&mut ui);
    let text = |ui: &Session<Paired>| {
        let Control::Document { text, .. } = &ui.node("page-text").unwrap().control else {
            panic!("expected full message")
        };
        text.text()
    };
    assert_eq!(text(&ui), "🍊abc");
    assert!(ui.input("next", Input::Activate));
    finish(&mut ui);
    assert_eq!(text(&ui), "## Summary");
    assert!(ui.node("truncated").is_some());
    assert!(ui.input("previous", Input::Activate));
    finish(&mut ui);
    fake.0.lock().unwrap().wrong_revision = true;
    assert!(ui.input("next", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("message-error").is_some());
    assert_eq!(text(&ui), "🍊abc");
    assert!(ui.input("reload", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("back", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("history").is_some());
}

fn questions() -> MobileQuestion {
    serde_json::from_value(serde_json::json!({
        "can_attach":true,"request_id":"followup","turn_generation":7,"review_hash":"a".repeat(64),"responding":false,
        "questions":[
            {"header":"Release","question":"Which build?","allowCustom":false,
             "options":[{"label":"Simulator","description":"Check locally","preview":"iOS 26"},{"label":"Device"}]},
            {"header":"Appearance","question":"What did you check?","multiSelect":true,
             "options":[{"label":"Light"},{"label":"Dark"}]}
        ]
    })).unwrap()
}

fn open_question(fake: &Fake, prompt: bool, commands: bool) -> Session<Paired> {
    {
        let mut server = fake.0.lock().unwrap();
        server.question = Some(questions());
        server.diff = prompt;
        server.commands = commands.then(Vec::new);
    }
    let mut ui = connect(fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    ui
}

#[test]
fn reader_question_supports_radio_checkbox_and_custom_answers_without_touching_the_draft() {
    let fake = Fake::default();
    let mut ui = open_question(&fake, true, true);
    let Control::Document { text, .. } = &ui.node("question").unwrap().control else {
        panic!()
    };
    let shown = text.clone();
    for required in ["Release", "Which build?", "Check locally", "iOS 26"] {
        assert!(text.text().contains(required));
    }
    assert!(ui.input("message", Input::Edit("Keep this draft".into())));
    let Control::Document { text, .. } = &ui.node("question").unwrap().control else {
        panic!()
    };
    assert!(
        text.appended_since(&shown).is_some(),
        "editing a draft reset the question scroll"
    );
    assert!(ui.node("answer").is_none());
    assert!(ui.input("option-1", Input::Activate));
    assert!(ui.input("option-0", Input::Activate));
    assert!(ui.input("next-question", Input::Activate));
    assert!(ui.input("submit-answers", Input::Activate));
    assert!(ui.node("answer-error").is_some());
    assert!(ui.take_requests().is_empty());
    for key in ["option-0", "option-0", "option-1", "option-0"] {
        assert!(ui.input(key, Input::Activate));
    }
    assert!(ui.input("answer", Input::Edit("  Café 🍊  ".into())));
    assert!(ui.input("previous-question", Input::Activate));
    assert!(ui.input("next-question", Input::Activate));
    assert!(ui.input("refresh", Input::Activate));
    finish(&mut ui);
    let Control::Editor { value, .. } = &ui.node("answer").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "  Café 🍊  ");
    ui.set_active(false);
    assert!(!ui.input("submit-answers", Input::Activate));
    ui.set_active(true);
    assert!(ui.input("submit-answers", Input::Activate));
    assert!(!ui.input("submit-answers", Input::Activate));
    finish(&mut ui);
    fake.0.lock().unwrap().question = None;
    finish(&mut ui);
    assert!(ui.node("question").is_none());
    let server = fake.0.lock().unwrap();
    assert_eq!(server.drafts["phone-1"], "Keep this draft");
    let Some(
        [MobileAction::AnswerQuestion {
            reply: MobileQuestionReply::Answer { answers },
            ..
        }],
    ) = server.commands.as_deref()
    else {
        panic!()
    };
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0].selected, [0]);
    assert_eq!(answers[1].selected, [0, 1]);
    assert_eq!(answers[1].text, "Café 🍊");
    drop(server);
}

#[test]
fn reader_question_rejects_stale_skips_and_unavailable_writes() {
    let fake = Fake::default();
    for (prompt, writes) in [(true, false), (false, true)] {
        let mut ui = open_question(&fake, prompt, writes);
        assert!(ui.node("answer-on-computer").is_some());
        assert!(ui.input("next-question", Input::Activate));
        let Control::Document { text, .. } = &ui.node("question").unwrap().control else {
            panic!()
        };
        assert!(text.text().contains("What did you check?"));
        assert!(ui.node("answer").is_none());
        assert!(!ui.input("skip-question", Input::Activate));
        assert!(ui.take_requests().is_empty());
    }
    let mut ui = open_question(&fake, true, true);
    let Control::Button { action, .. } = &ui.node("skip-question").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("next-question", Input::Activate));
    assert!(ui.input("answer", Input::Edit("old answer".into())));
    for responding in [true, false] {
        {
            let mut server = fake.0.lock().unwrap();
            let q = server.question.as_mut().unwrap();
            q.review_hash = "b".repeat(64);
            q.responding = responding;
            drop(server);
        }
        assert!(ui.input("refresh", Input::Activate));
        finish(&mut ui);
        ui.dispatch(stale.clone());
        assert!(ui.take_requests().is_empty());
        if responding {
            assert!(!ui.input("skip-question", Input::Activate));
        }
    }
    assert!(ui.input("next-question", Input::Activate));
    let Control::Editor { value, .. } = &ui.node("answer").unwrap().control else {
        panic!()
    };
    assert!(value.is_empty());
    assert!(ui.input("skip-question", Input::Activate));
    finish(&mut ui);
    assert!(
        matches!(fake.0.lock().unwrap().commands.as_deref(),Some([MobileAction::AnswerQuestion{reply:MobileQuestionReply::Skip,review_hash,..}]) if *review_hash=="b".repeat(64))
    );
}

#[test]
fn reader_question_keeps_touch_targets_when_the_keyboard_opens() {
    let fake = Fake::default();
    let mut ui = open_question(&fake, true, true);
    assert!(ui.input("next-question", Input::Activate));
    ui.resize(375., 540.);
    for key in [
        "question",
        "option-0",
        "option-1",
        "answer",
        "previous-question",
        "submit-answers",
        "skip-question",
    ] {
        let bounds = ui.node(key).unwrap().bounds;
        assert!(bounds.height >= 44., "{key} shrank to {bounds:?}");
    }
}

#[test]
fn reader_answer_files_belong_to_one_review_and_need_explicit_confirmation() {
    let fake = Fake::default();
    let mut ui = open_question(&fake, true, true);
    assert!(ui.node("attach-file").is_none());
    assert!(ui.input("option-1", Input::Activate));
    assert!(ui.input("next-question", Input::Activate));
    assert!(ui.input("attach-file", Input::Activate));
    ui.poll_local(|| {});
    assert!(!ui.input("submit-answers", Input::Activate));
    assert!(ui.input("answer", Input::Edit("While uploading".into())));
    finish(&mut ui);
    assert!(ui.node("answer-files").is_some());
    assert!(ui.input("attach-photo", Input::Activate));
    ui.poll_local(|| {});
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("answer-files").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    assert!(ui.input("answer-files", Input::Open(rows.items()[0].id)));
    finish(&mut ui);
    assert!(ui.input("submit-answers", Input::Activate));
    finish(&mut ui);
    let server = fake.0.lock().unwrap();
    let Some(
        [MobileAction::AnswerQuestion {
            reply: MobileQuestionReply::Answer { answers },
            ..
        }],
    ) = server.commands.as_deref()
    else {
        panic!()
    };
    assert_eq!(answers[0].selected, [1]);
    assert_eq!(answers[1].attachments.len(), 1);
    assert_eq!(answers[1].text, "While uploading");
    let [(1, first, Some(name)), (1, second, Some(photo)), (1, removed, None)] =
        server.files.as_slice()
    else {
        panic!()
    };
    assert_eq!((name.as_str(), photo.as_str()), ("test.txt", "photo.jpg"));
    assert_eq!(first, removed);
    assert_eq!(&answers[1].attachments[0], second);
    drop(server);
}

#[test]
fn reader_answer_files_cancel_stale_picks_and_block_uncertain_uploads() {
    let fake = Fake::default();
    for (prompt, writes) in [(false, true), (true, false)] {
        let mut ui = open_question(&fake, prompt, writes);
        assert!(ui.input("next-question", Input::Activate));
        assert!(ui.node("attach-file").is_none());
    }
    let mut ui = open_question(&fake, true, true);
    assert!(ui.input("option-0", Input::Activate));
    assert!(ui.input("next-question", Input::Activate));
    assert!(ui.input("attach-file", Input::Activate));
    fake.0
        .lock()
        .unwrap()
        .question
        .as_mut()
        .unwrap()
        .turn_generation += 1;
    ui.dispatch(bruhs_peel::companion::Action::Refresh);
    finish(&mut ui);
    ui.poll_local(|| {});
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().files.is_empty());
    assert!(ui.input("option-0", Input::Activate));
    assert!(ui.input("next-question", Input::Activate));
    assert!(ui.input("option-0", Input::Activate));
    fake.0.lock().unwrap().fail_file = true;
    assert!(ui.input("attach-photo", Input::Activate));
    ui.poll_local(|| {});
    assert!(!ui.input("attach-photo", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("submit-answers", Input::Activate));
    assert!(ui.take_requests().is_empty());
    let Control::Button { title, .. } = &ui.node("answer-files").unwrap().control else {
        panic!("one removal should be an explicit button")
    };
    assert!(title.contains("unconfirmed"));
    fake.0.lock().unwrap().fail_file = false;
    assert!(ui.input("answer-files", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("answer-files").is_none());
    assert!(fake.0.lock().unwrap().commands.as_ref().unwrap().is_empty());
}

#[test]
fn reader_question_preview_uses_the_review_and_keeps_the_answer() {
    let fake = Fake::default();
    for (access, writing) in [(false, true), (true, false), (true, true)] {
        let mut ui = open_question(&fake, access, writing);
        fake.0.lock().unwrap().question.as_mut().unwrap().markdown=serde_json::from_value(serde_json::json!([
            {"question":null,"previews":[]},
            {"question":[{"tag":"paragraph","children":[{"tag":"link","children":["Site"],"target":{"kind":"web","url":"https://example.invalid"}}]}],
             "previews":[[{"tag":"paragraph","children":[{"tag":"link","children":["Build notes"],"target":{"kind":"project","id":"d".repeat(64)}}]}]]}
        ])).unwrap();
        ui.dispatch(bruhs_peel::companion::Action::Refresh);
        finish(&mut ui);
        assert!(ui.node("question-links").is_none());
        assert!(ui.input("next-question", Input::Activate));
        let Control::Button { title, action, .. } =
            &ui.node("question-web").expect("website link").control
        else {
            panic!()
        };
        assert_eq!(title, "Site");
        let old_link = action.clone();
        let before = fake.0.lock().unwrap().web_links.len();
        assert!(ui.input("question-web", Input::Activate));
        assert_eq!(
            &fake.0.lock().unwrap().web_links[before..],
            ["https://example.invalid"]
        );
        assert!(ui.take_requests().is_empty());
        if !access {
            assert!(ui.node("question-links").is_none());
            assert!(ui.input("previous-question", Input::Activate));
            ui.dispatch(old_link);
            assert_eq!(fake.0.lock().unwrap().web_links.len(), before + 1);
            continue;
        }
        if writing {
            assert!(ui.input("answer", Input::Edit("Keep this".into())));
        }
        let target = ui.node("question-links").expect("missing project preview");
        let Control::Button {
            title,
            action,
            style: Some(style),
            ..
        } = &target.control
        else {
            panic!("one preview should be an outlined button")
        };
        assert!(style.border.is_some());
        assert_eq!(title, "Build notes");
        let stale = action.clone();
        assert!(ui.input("question-links", Input::Activate));
        finish(&mut ui);
        let text = |ui: &Session<Paired>| {
            let Control::Document { text, .. } = &ui.node("page-text").unwrap().control else {
                panic!()
            };
            text.text()
        };
        assert_eq!(text(&ui), "Café");
        assert!(ui.input("next", Input::Activate));
        finish(&mut ui);
        assert_eq!(text(&ui), "second");
        fake.0.lock().unwrap().wrong_revision = true;
        assert!(ui.input("previous", Input::Activate));
        finish(&mut ui);
        assert!(ui.node("preview-error").is_some());
        assert_eq!(text(&ui), "second");
        fake.0.lock().unwrap().wrong_revision = false;
        assert!(ui.input("reload", Input::Activate));
        let late = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.input("back", Input::Activate));
        assert!(!ui.complete(late));
        if writing {
            let Control::Editor { value, .. } = &ui.node("answer").unwrap().control else {
                panic!()
            };
            assert_eq!(value, "Keep this");
        }
        fake.0
            .lock()
            .unwrap()
            .question
            .as_mut()
            .unwrap()
            .review_hash = "c".repeat(64);
        ui.dispatch(bruhs_peel::companion::Action::Refresh);
        finish(&mut ui);
        assert!(ui.input("next-question", Input::Activate));
        ui.dispatch(stale);
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn reader_question_reserves_more_text_space_when_the_prompt_wraps() {
    let fake = Fake::default();
    let mut ui = open_question(&fake, true, true);
    ui.resize(390., 844.);
    let short = ui.node("question").unwrap().bounds.height;
    let controls = ui.node("option-0").unwrap().bounds.height;
    fake.0.lock().unwrap().question.as_mut().unwrap().questions[0].question =
        "Which build did you verify? [Build notes](notes.txt)".into();
    ui.dispatch(bruhs_peel::companion::Action::Refresh);
    finish(&mut ui);
    assert!(ui.node("question").unwrap().bounds.height >= short + 20.);
    assert_eq!(controls, ui.node("option-0").unwrap().bounds.height);
    ui.resize(830., 660.);
    assert_eq!(short, ui.node("question").unwrap().bounds.height);
}

fn accepted(command: &MobileCommand) -> MobileCommandReceipt {
    MobileCommandReceipt {
        id: command.id,
        sequence: command.sequence,
        outcome: MobileCommandOutcome::Accepted { queued: false },
    }
}

fn test_host() -> Host {
    Host {
        id: Uuid::from_u128(1),
        name: "Laptop".into(),
        origin: "https://companion.invalid".into(),
        authority: Authority::Desktop,
        token: "fixture".into(),
        expires_at_ms: None,
        pin: None,
        addresses: Vec::new(),
        peer: None,
    }
}
#[test]
fn outbox_restores_linked_threads_only_after_explicit_receipt_check_without_resending() {
    for case in [
        "open",
        "continue",
        "checkout",
        "restore pr",
        "missing",
        "wrong id",
        "queued",
        "pending",
        "unconfirmed",
        "rejected",
        "revoked during check",
        "revoked",
        "review",
        "back",
        "preparing",
    ] {
        let fake = Fake::default();
        let memory = super::command_tests::Memory::default();
        let mut vault = Vault::new(memory.clone(), false);
        let host = test_host();
        vault.save_host(&host).unwrap();
        let mut command = MobileCommand {
            id: Uuid::from_u128(90),
            sequence: 1,
            action: MobileAction::OpenLinkedDraft {
                target: MobileLinkTarget {
                    project_id: None,
                    repository: Some("orchard/peel".into()),
                    provider: None,
                    model: None,
                    pull_request: None,
                },
            },
        };
        let mut server = fake.0.lock().unwrap();
        server.queue = Some(memory);
        server.diff = true;
        server.linked = true;
        server.preparing = case == "preparing";
        server.revoke_on_link = case == "revoked during check";
        server.receipt_outcome = match case {
            "pending" => Some(MobileCommandOutcome::Pending),
            "unconfirmed" => Some(MobileCommandOutcome::Unconfirmed),
            "rejected" => Some(MobileCommandOutcome::Rejected {
                reason: "Denied".into(),
            }),
            _ => None,
        };
        if matches!(case, "checkout" | "restore pr") {
            let MobileAction::OpenLinkedDraft { target } = &mut command.action else {
                unreachable!()
            };
            target.repository = None;
            target.pull_request = Some("orchard/peel#42".into());
            if case == "restore pr" {
                server.repository_review = Some(MobileLinkStatus::Checkout {
                    project: "Orchard".into(),
                    error: None,
                });
            }
        }
        if matches!(case, "continue" | "checkout") {
            server.posted.push(command.clone());
            command = MobileCommand {
                id: Uuid::from_u128(91),
                sequence: 2,
                action: MobileAction::ContinueLinkedDraft {
                    link_id: command.id,
                    choice: if case == "checkout" {
                        MobileLinkChoice::Checkout
                    } else {
                        MobileLinkChoice::Clone
                    },
                },
            };
        }
        if case == "review" {
            server.repository_review = Some(MobileLinkStatus::MissingRepository {
                repository: "orchard/peel".into(),
                clone_parent: Some("/projects".into()),
                error: None,
            });
        }
        vault.save_pending(&host, Some(&command)).unwrap();
        if case == "queued" {
            let mut workspace = vault.workspace(&host).unwrap();
            workspace.outbox.push(MobileQueuedPrompt {
                id: Uuid::from_u128(99),
                thread_id: "phone-1".into(),
                text: "Later".into(),
                issue: None,
            });
            vault.save_workspace(&host, &workspace).unwrap();
        }
        let drafts = [("created".to_owned(), "Keep me".to_owned())].into();
        vault.save_drafts(&host, &drafts).unwrap();
        if case != "missing" {
            let mut posted = command.clone();
            if case == "wrong id" {
                posted.id = Uuid::from_u128(92);
            }
            server.posted.push(posted);
        }
        drop(server);
        let mut ui = connect(&fake);
        assert!(ui.take_requests().is_empty());
        assert!(
            ui.input("outbox", Input::Activate),
            "missing pending linked draft after restart"
        );
        assert!(ui.node("retry-queued").is_none());
        assert!(ui.node("remove-queued").is_none());
        if case == "revoked" {
            fake.0.lock().unwrap().diff = false;
        }
        assert!(ui.input("recover-link", Input::Activate));
        assert!(!ui.input("recover-link", Input::Activate));
        if case == "back" {
            assert!(ui.input("outbox-back", Input::Activate));
            assert!(ui.input("outbox", Input::Activate));
        }
        finish(&mut ui);
        match case {
            "rejected" => {
                assert_eq!(vault.pending(&host).unwrap(), None);
                assert!(ui.node("queue-notice").is_some());
            }
            "restore pr" => {
                assert!(ui.node("confirm-checkout").is_some());
                assert_eq!(vault.pending(&host).unwrap(), None);
            }
            "open" | "continue" | "queued" | "checkout" => {
                finish(&mut ui);
                let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
                    panic!("expected recovered composer")
                };
                assert_eq!(value, "Keep me");
                assert_eq!(vault.pending(&host).unwrap(), None);
            }
            "review" => {
                assert!(ui.node("confirm-clone").is_some());
                assert_eq!(vault.pending(&host).unwrap(), None);
            }
            _ => {
                assert_eq!(
                    vault.pending(&host).unwrap().as_ref(),
                    Some(&command),
                    "{case}"
                );
                assert!(ui.node("retry-queued").is_none());
            }
        }
        assert!(ui.take_requests().is_empty(), "{case}");
        assert_eq!(vault.drafts(&host).unwrap(), drafts);
        let server = fake.0.lock().unwrap();
        assert!(!server
            .requests
            .iter()
            .any(|path| path == "/api/mobile/command"));
        if matches!(
            case,
            "missing" | "wrong id" | "revoked" | "pending" | "rejected" | "unconfirmed"
        ) {
            assert!(!server
                .requests
                .iter()
                .any(|path| path.contains("linked-draft")));
        }
        drop(server);
        if case == "queued" {
            assert!(ui.input("back", Input::Activate));
            assert!(ui.input("outbox", Input::Activate));
            assert!(ui.take_requests().is_empty());
            assert!(ui.input("check-queued", Input::Activate));
            finish(&mut ui);
            assert_eq!(fake.0.lock().unwrap().posted[1].id, Uuid::from_u128(99));
            assert!(vault.workspace(&host).unwrap().outbox.is_empty());
        }
    }
}

#[test]
fn outbox_recovers_model_changes_without_reposting_or_losing_drafts() {
    for acknowledged in [false, true] {
        let fake = Fake::default();
        let memory = super::command_tests::Memory::default();
        let mut vault = Vault::new(memory.clone(), false);
        let host = test_host();
        vault.save_host(&host).unwrap();
        let command = MobileCommand {
            id: Uuid::from_u128(88),
            sequence: 1,
            action: MobileAction::SetModel {
                thread_id: "phone-1".into(),
                expected_model: "claude-sonnet-4-6".into(),
                model: "second".into(),
            },
        };
        vault.save_pending(&host, Some(&command)).unwrap();
        let drafts = [("phone-1".to_owned(), "Keep".to_owned())].into();
        vault.save_drafts(&host, &drafts).unwrap();
        {
            let mut server = fake.0.lock().unwrap();
            server.queue = Some(memory);
            server.diff = true;
            if acknowledged {
                server.posted.push(command.clone());
            }
        }
        let mut ui = connect(&fake);
        assert!(
            ui.node("outbox").is_some(),
            "pending model change hidden after restart"
        );
        finish_session_check(&mut ui, &fake);
        if !acknowledged {
            assert!(fake.0.lock().unwrap().posted.is_empty());
            assert!(ui.input("outbox", Input::Activate));
            assert!(ui.node("remove-queued").is_none());
            assert!(ui.input("retry-queued", Input::Activate));
            assert!(!ui.input("retry-queued", Input::Activate));
            finish(&mut ui);
        }
        assert!(vault.pending(&host).unwrap().is_none());
        assert_eq!(vault.drafts(&host).unwrap(), drafts);
        assert!(vault.workspace(&host).unwrap().outbox.is_empty());
        assert_eq!(fake.0.lock().unwrap().posted, vec![command]);
    }
}

#[test]
fn outbox_revalidates_approval_before_retry_without_prompt_access() {
    let fake = Fake::default();
    let memory = super::command_tests::Memory::default();
    let mut vault = Vault::new(memory.clone(), false);
    let host = test_host();
    vault.save_host(&host).unwrap();
    let command = MobileCommand {
        id: Uuid::from_u128(88),
        sequence: 1,
        action: MobileAction::Permission {
            thread_id: "phone-1".into(),
            turn_generation: 42,
            request_id: "read".into(),
            review_hash: "a".repeat(64),
            decision: MobileDecision::Deny,
        },
    };
    vault.save_pending(&host, Some(&command)).unwrap();
    {
        let mut server = fake.0.lock().unwrap();
        server.queue = Some(memory);
        server.approve = true;
        server.permission = Some(MobilePermission {
            request_id: "read".into(),
            turn_generation: 42,
            review_hash: "b".repeat(64),
            tool: "Review file".into(),
            input: "changed".into(),
            can_allow: true,
        });
    }
    let mut ui = connect(&fake);
    assert!(
        ui.node("outbox").is_some(),
        "pending approval hidden after restart"
    );
    finish_session_check(&mut ui, &fake);
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.input("retry-queued", Input::Activate));
    finish(&mut ui);
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert_eq!(vault.pending(&host).unwrap(), Some(command.clone()));
    fake.0
        .lock()
        .unwrap()
        .permission
        .as_mut()
        .unwrap()
        .review_hash = "a".repeat(64);
    assert!(ui.input("check-queued", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.input("retry-queued", Input::Activate));
    finish(&mut ui);
    assert_eq!(fake.0.lock().unwrap().posted, vec![command]);
    assert!(vault.pending(&host).unwrap().is_none());
}
#[test]
fn outbox_recovery_hides_reserved_prompts_from_approval_only_pairings() {
    let fake = Fake::default();
    let memory = super::command_tests::Memory::default();
    let mut vault = Vault::new(memory.clone(), false);
    let host = test_host();
    vault.save_host(&host).unwrap();
    let command = MobileCommand {
        id: Uuid::from_u128(9),
        sequence: 1,
        action: MobileAction::Prompt {
            thread_id: "phone-1".into(),
            text: "private".into(),
        },
    };
    vault.save_pending(&host, Some(&command)).unwrap();
    {
        let mut server = fake.0.lock().unwrap();
        server.queue = Some(memory);
        server.approve = true;
    }
    let mut ui = connect(&fake);
    assert!(
        ui.node("outbox").is_none(),
        "approval access exposed a reserved reply"
    );
    assert!(ui.take_requests().is_empty());
    assert_eq!(vault.pending(&host).unwrap(), Some(command));
}

#[test]
fn outbox_revalidates_an_unanswered_question_before_replaying_its_saved_response() {
    let fake = Fake::default();
    let memory = super::command_tests::Memory::default();
    let mut vault = Vault::new(memory.clone(), false);
    let host = test_host();
    vault.save_host(&host).unwrap();
    let command = MobileCommand {
        id: Uuid::from_u128(91),
        sequence: 1,
        action: MobileAction::AnswerQuestion {
            thread_id: "phone-1".into(),
            turn_generation: 7,
            request_id: "followup".into(),
            review_hash: "a".repeat(64),
            reply: MobileQuestionReply::Skip,
        },
    };
    vault.save_pending(&host, Some(&command)).unwrap();
    {
        let mut server = fake.0.lock().unwrap();
        server.queue = Some(memory);
        server.diff = true;
        let mut question = questions();
        question.responding = true;
        server.question = Some(question);
    }
    let mut ui = connect(&fake);
    finish_session_check(&mut ui, &fake);
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.input("retry-queued", Input::Activate));
    finish(&mut ui);
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert_eq!(vault.pending(&host).unwrap(), Some(command.clone()));
    fake.0.lock().unwrap().question.as_mut().unwrap().responding = false;
    assert!(ui.input("check-queued", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.input("retry-queued", Input::Activate));
    finish(&mut ui);
    assert_eq!(fake.0.lock().unwrap().posted, vec![command]);
    assert!(vault.pending(&host).unwrap().is_none());
}
