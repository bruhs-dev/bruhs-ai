use super::*;
use crate::companion::{
    live::Feed,
    paired::{Failure, Paired},
};
use bruhs_models::mobile::MobileThreadState;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicUsize, Ordering},
    task::Poll,
};

type Frame = Result<MobileThreadSnapshot, Failure>;

struct Stream {
    open: Arc<AtomicUsize>,
    frames: VecDeque<Frame>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.open.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Feed for Stream {
    fn poll_frame(&mut self, _: &mut std::task::Context<'_>) -> Poll<Frame> {
        self.frames.pop_front().map_or(Poll::Pending, Poll::Ready)
    }
}

fn fixture() -> (Inbox, MobileThreadSnapshot) {
    let model = inbox(false, "");
    let Some(History::Ready(page)) = &model.history else {
        unreachable!()
    };
    let mut initial = page.source().clone();
    initial.thread.state = MobileThreadState::Running;
    initial.messages.last_mut().unwrap().streaming = true;
    (model, initial)
}

fn attach(model: &mut Inbox, frames: Vec<Frame>) -> Arc<AtomicUsize> {
    let open = Arc::new(AtomicUsize::new(0));
    let count = open.clone();
    model.live.watch = Some(Arc::new(move |initial| {
        assert_eq!(initial.thread.id, "test");
        assert_eq!(count.fetch_add(1, Ordering::SeqCst), 0);
        Box::new(Stream {
            open: count.clone(),
            frames: frames.clone().into(),
        })
    }));
    open
}

#[test]
fn phone_live_thread_replaces_polling_and_stops_on_background_or_back() {
    let (mut model, initial) = fixture();
    let mut next = initial.clone();
    let reply = next.messages.last_mut().unwrap();
    reply.text.push_str(" 🍊 update");
    reply.full_bytes = reply.text.len();
    let mut later = next.clone();
    later.thread.state = MobileThreadState::Idle;
    later.messages.last_mut().unwrap().streaming = false;
    let open = attach(&mut model, vec![Ok(next), Ok(later)]);
    let mut ui = Session::new(Paired::with_test_inbox(model), 390., 844.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
    assert_eq!(
        open.load(Ordering::SeqCst),
        1,
        "expected a live thread subscription"
    );
    assert!(ui.take_requests().is_empty());
    ui.poll_local(|| {});
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("history")
    };
    assert!(text.text().contains("🍊 update"));
    ui.poll_local(|| {});
    assert_eq!(ui.node("status").unwrap().control.name(), "local, Idle");
    ui.set_active(false);
    assert_eq!(open.load(Ordering::SeqCst), 0);
    ui.set_active(true);
    assert_eq!(open.load(Ordering::SeqCst), 1);
    assert!(ui.input("back", Input::Activate));
    assert_eq!(open.load(Ordering::SeqCst), 0);
    ui.poll_local(|| {});
    assert!(ui.node("history").is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_live_thread_rejects_wrong_identity_and_throttles_failed_streams() {
    for running in [true, false] {
        let (mut model, mut initial) = fixture();
        if !running {
            initial.thread.state = MobileThreadState::Idle;
        }
        let mut wrong = initial.clone();
        wrong.thread.id = "other".into();
        wrong.messages[0].text = "wrong page".into();
        let open = attach(
            &mut model,
            vec![if running {
                Ok(wrong)
            } else {
                Err(Failure::Unavailable)
            }],
        );
        let mut ui = Session::new(model, 390., 844.);
        ui.dispatch(Action::Read(0, None, Some(Arc::new(initial.clone()))));
        ui.poll_local(|| {});
        assert_eq!(open.load(Ordering::SeqCst), 0);
        let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
            panic!("history")
        };
        assert!(!text.text().contains("wrong page"));
        let requests = ui.take_requests();
        assert_eq!(requests.len(), 1);
        let delay = requests[0].delay().unwrap();
        if running {
            assert_eq!(
                delay,
                Duration::from_millis(bruhs_models::mobile::REFRESH_MS)
            );
        } else {
            assert!(delay > Duration::from_secs(25));
        }
        ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
        assert_eq!(open.load(Ordering::SeqCst), 0);
        let retry = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.input("back", Input::Activate));
        assert!(!ui.complete(retry));
    }
}

#[test]
fn phone_live_thread_revocation_exits_the_connection_without_retry() {
    let (mut model, initial) = fixture();
    let open = attach(&mut model, vec![Err(Failure::Access)]);
    let mut ui = Session::new(Paired::with_test_inbox(model), 390., 844.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
    ui.poll_local(|| {});
    assert_eq!(open.load(Ordering::SeqCst), 0);
    assert!(ui.node("history").is_none());
    assert!(ui
        .node("error")
        .unwrap()
        .control
        .name()
        .contains("Access changed"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_live_thread_paired_catalog_cancels_pending_updates_on_refresh_and_disconnect() {
    use crate::companion::paired::{Catalog, Event};
    let (mut model, initial) = fixture();
    let mut fresh = initial.clone();
    fresh.messages[0].text = "A synthetic change".into();
    fresh.messages[0].full_bytes = fresh.messages[0].text.len();
    let open = attach(&mut model, vec![Ok(fresh), Err(Failure::Access)]);
    let mut catalog = Catalog::new(
        vec![initial.thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, "test");
            assert_eq!(before, None);
            Ok(initial.clone())
        },
    )
    .with_connection(model.pages.connection.take().unwrap());
    catalog.set_thread_watch(model.live.watch.take().unwrap());
    let mut ui = Session::new(Paired::new(|| panic!("no vault")), 390., 844.);
    ui.dispatch(Action::Connection(Event::Connected(Arc::new(catalog))));
    assert!(ui.input("working", Input::Open(0)));
    for _ in 0..2 {
        assert_eq!(open.load(Ordering::SeqCst), 0);
        let request = ui.take_requests().pop().unwrap();
        assert_eq!(request.key(), Some("history"));
        assert!(ui.complete(request.run().unwrap()));
        assert_eq!(open.load(Ordering::SeqCst), 1);
        assert!(ui.take_requests().is_empty());
        ui.poll_local(|| {});
        let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
            panic!("history")
        };
        assert!(text.text().contains("A synthetic change"));
        assert!(ui.input("refresh", Input::Activate));
        ui.poll_local(|| {});
        assert!(ui.node("error").is_none());
    }
    let request = ui.take_requests().pop().unwrap();
    assert!(ui.complete(request.run().unwrap()));
    assert_eq!(open.load(Ordering::SeqCst), 1);
    ui.dispatch(Action::Connection(Event::Disconnect));
    ui.poll_local(|| {});
    assert_eq!(open.load(Ordering::SeqCst), 0);
    assert!(ui.node("history").is_none());
    assert!(ui.node("error").is_none());
}

#[test]
fn phone_live_thread_failure_does_not_block_a_different_thread_subscription() {
    let (mut model, initial) = fixture();
    let mut other = initial.clone();
    other.thread = model.threads[1].clone();
    let attempts = Arc::new(AtomicUsize::new(0));
    let count = attempts.clone();
    model.live.watch = Some(Arc::new(move |page| {
        count.fetch_add(1, Ordering::SeqCst);
        Box::new(Stream {
            open: Arc::new(AtomicUsize::new(1)),
            frames: if page.thread.id == "test" {
                [Err(Failure::Unavailable)].into()
            } else {
                VecDeque::new()
            },
        })
    }));
    let mut ui = Session::new(model, 834., 1210.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
    ui.poll_local(|| {});
    let retry = ui.take_requests().pop().unwrap();
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(ui.input("thread-sidebar", Input::Open(1)));
    assert!(retry.run().is_none());
    ui.dispatch(Action::Read(1, None, Some(Arc::new(other))));
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        2,
        "old feed failure blocked the new thread"
    );
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_live_thread_foreground_restarts_the_feed_after_a_network_change() {
    let (mut model, initial) = fixture();
    let open = attach(&mut model, vec![Err(Failure::Unavailable)]);
    let mut ui = Session::new(Paired::with_test_inbox(model), 390., 844.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
    ui.poll_local(|| {});
    let fallback = ui.take_requests().pop().unwrap();
    ui.set_active(false);
    assert!(fallback.run().is_none());
    ui.set_active(true);
    assert_eq!(
        open.load(Ordering::SeqCst),
        1,
        "resume kept an obsolete feed cooldown"
    );
    assert!(ui.take_requests().is_empty());
    ui.set_active(false);
    assert_eq!(open.load(Ordering::SeqCst), 0);
}

#[test]
fn phone_live_approval_marks_allow_unavailable_when_only_denial_remains() {
    let (mut model, mut initial) = fixture();
    let connection = model.pages.connection.as_mut().unwrap();
    connection.device.scopes.insert(MobileScope::Approve);
    connection.submit = Some(Arc::new(|_| panic!("unexpected submission")));
    initial.permission = Some(bruhs_models::mobile::MobilePermission {
        request_id: "edit".into(),
        turn_generation: 4,
        review_hash: "guide".into(),
        tool: "Edit".into(),
        input: "guide.md".into(),
        can_allow: true,
    });
    let mut restricted = initial.clone();
    restricted.permission.as_mut().unwrap().can_allow = false;
    attach(&mut model, vec![Ok(restricted)]);
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
    let ink = |ui: &Session<Paired>, key| {
        let Control::Button {
            style: Some(style), ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("expected a styled decision")
        };
        style.text.foreground
    };
    assert!(ui.node("allow").unwrap().control.is_enabled());
    assert_eq!(ink(&ui, "allow"), ink(&ui, "deny"));
    ui.poll_local(|| {});
    assert!(!ui.input("allow", Input::Activate));
    assert!(ui.node("deny").unwrap().control.is_enabled());
    assert_ne!(
        ink(&ui, "allow"),
        ink(&ui, "deny"),
        "disabled Allow looked like an enabled decision"
    );
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_thread_models_cancel_results_on_background_and_do_not_reopen() {
    use crate::companion::pages::{Data, Request};
    let mut model = inbox(true, "keep this draft");
    let c = model.pages.connection.as_mut().unwrap();
    c.submit = Some(Arc::new(|_| panic!("no model changes")));
    c.read = Arc::new(|request| {
        assert!(matches!(request,Request::ThreadModels(ref id) if id=="test"));
        Ok(Data::Models(vec![]))
    });
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    assert!(ui.input("thread-model", Input::Activate));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(
        !ui.complete(result),
        "background accepted stale thread models"
    );
    ui.set_active(true);
    assert!(ui.node("models-heading").is_none());
    assert!(ui.node("thread-model").unwrap().control.is_enabled());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_thread_models_reject_a_choice_after_the_live_model_changes() {
    use crate::companion::pages::Data;
    use bruhs_models::{agent::AgentProvider, runtime_models::ModelChoice};
    let mut model = inbox(true, "draft");
    let Some(History::Ready(current)) = &model.history else {
        unreachable!()
    };
    let mut initial = current.source().clone();
    initial.model = "first".into();
    let mut next = initial.clone();
    next.model = "changed-on-host".into();
    let c = model.pages.connection.as_mut().unwrap();
    c.submit = Some(Arc::new(|_| panic!("stale choice sent")));
    c.read = Arc::new(|_| {
        Ok(Data::Models(vec![ModelChoice {
            id: "other".into(),
            label: "Other".into(),
            provider: AgentProvider::Codex,
        }]))
    });
    attach(&mut model, vec![Ok(next)]);
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    ui.dispatch(Action::Read(0, None, Some(Arc::new(initial))));
    assert!(ui.input("thread-model", Input::Activate));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.node("thread-models").is_some());
    ui.poll_local(|| {});
    ui.input("thread-models", Input::Open(0));
    assert!(
        ui.take_requests().is_empty(),
        "stale picker overwrote a live model change"
    );
    assert!(ui.node("thread-models").is_none());
    assert!(ui.node("thread-model").is_some());
}

#[test]
fn phone_thread_models_offer_retry_after_a_failed_lookup() {
    use crate::companion::pages::Data;
    let mut model = inbox(true, "local text");
    let c = model.pages.connection.as_mut().unwrap();
    c.submit = Some(Arc::new(|_| panic!("retry sent a command")));
    let calls = AtomicUsize::new(0);
    c.read = Arc::new(move |_| match calls.fetch_add(1, Ordering::SeqCst) {
        0 => Err(Failure::Unavailable),
        1 => Ok(Data::Models(vec![])),
        _ => panic!("unexpected model read"),
    });
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    assert!(ui.input("thread-model", Input::Activate));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(
        ui.input("retry-models", Input::Activate),
        "failed thread model lookup lost its retry action"
    );
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.node("no-models").is_some());
    assert!(ui.node("retry-models").is_some());
    assert!(ui.input("back", Input::Activate));
    assert!(ui.node("thread-model").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_thread_models_reject_row_actions_after_reopening() {
    use crate::companion::{commands::Command, pages::Data};
    use bruhs_models::{agent::AgentProvider, runtime_models::ModelChoice};
    let mut model = inbox(true, "existing text");
    let c = model.pages.connection.as_mut().unwrap();
    c.submit = Some(Arc::new(|_| panic!("stale choice submitted")));
    let calls = AtomicUsize::new(0);
    c.read = Arc::new(move |_| {
        let label = if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            "First"
        } else {
            "Second"
        };
        Ok(Data::Models(vec![ModelChoice {
            id: label.into(),
            label: label.into(),
            provider: AgentProvider::Codex,
        }]))
    });
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    let open = |ui: &mut Session<Paired>| {
        assert!(ui.input("thread-model", Input::Activate));
        let result = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(result));
        let Control::List { rows, .. } = &ui.node("thread-models").unwrap().control else {
            unreachable!()
        };
        rows.items()[0].id
    };
    let stale = open(&mut ui);
    assert!(ui.input("back", Input::Activate));
    let current = open(&mut ui);
    ui.dispatch(Action::Command(Command::Pick(stale)));
    assert!(
        ui.take_requests().is_empty(),
        "a stale model row selected a different model after reopening"
    );
    assert_ne!(stale, current);
    assert!(ui.input("back", Input::Activate));
}

#[test]
fn phone_thread_models_explicit_cancellation_and_denied_access_never_submit() {
    use crate::companion::commands::Command;
    for denied in ["revoked", "expired", "read", "prompt", "inactive"] {
        let mut model = inbox(true, "local");
        let c = model.pages.connection.as_mut().unwrap();
        c.submit = Some(Arc::new(|_| panic!("unexpected model command")));
        match denied {
            "revoked" => c.device.revoked = true,
            "expired" => c.device.expires_at_ms = 0,
            "read" => {
                c.device.scopes.remove(&MobileScope::Read);
            }
            "prompt" => {
                c.device.scopes.remove(&MobileScope::Prompt);
            }
            _ => {}
        }
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
        ui.set_active(denied != "inactive");
        ui.dispatch(Action::Command(Command::Models));
        assert!(
            ui.take_requests().is_empty(),
            "model lookup ignored {denied} access"
        );
        ui.dispatch(Action::Command(Command::Cancel));
        assert!(ui.node("models-heading").is_none());
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_outbox_ignores_a_retry_from_a_dismissed_review() {
    use crate::companion::outbox::{Attempt, Edit, Outbox, ResultKind, State};
    use bruhs_models::mobile::{MobileAction, MobileCommand};
    let mut model = inbox(true, "new edit");
    model.pages.connection.as_mut().unwrap().submit =
        Some(Arc::new(|_| panic!("unexpected direct send")));
    let pending = MobileCommand {
        id: Uuid::from_u128(15),
        sequence: 3,
        action: MobileAction::Prompt {
            thread_id: "test".into(),
            text: "saved reply".into(),
        },
    };
    model.outbox = Some(
        Outbox::new(
            Arc::new(move |edit| {
                assert!(matches!(edit, Edit::Read));
                Ok(State {
                    items: Vec::new(),
                    pending: Some(pending.clone()),
                })
            }),
            Arc::new(|| panic!("no probe")),
            Arc::new(|attempt, _| {
                let Attempt::Check(command) = attempt else {
                    panic!("only checking delivery")
                };
                Ok(ResultKind::Retry(command.clone()))
            }),
        )
        .unwrap(),
    );
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    assert!(ui.input("outbox", Input::Activate));
    assert!(ui.input("check-queued", Input::Activate));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    let Control::Button { action, .. } = &ui.node("retry-queued").unwrap().control else {
        unreachable!()
    };
    let retry = action.clone();
    assert!(ui.node("remove-queued").is_none());
    assert!(ui.input("outbox-back", Input::Activate));
    ui.dispatch(retry.clone());
    assert!(
        ui.take_requests().is_empty(),
        "dismissed outbox review scheduled a retry"
    );
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        unreachable!()
    };
    assert_eq!(value, "new edit");
    assert!(ui.input("outbox", Input::Activate));
    ui.dispatch(Action::Read(0, None, None));
    assert!(!ui.input("retry-queued", Input::Activate));
    ui.dispatch(retry);
    assert!(
        ui.take_requests().is_empty(),
        "a disconnected review scheduled a retry"
    );
    assert!(ui.input("check-queued", Input::Activate));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.input("retry-queued", Input::Activate));
    assert!(!ui.input("retry-queued", Input::Activate));
    assert_eq!(ui.take_requests().len(), 1);
}

#[test]
fn phone_outbox_ignores_a_removal_after_the_selection_changes() {
    use crate::companion::outbox::{Edit, Outbox, State};
    use bruhs_models::mobile::MobileQueuedPrompt;
    let mut model = inbox(true, "local text");
    let removals = Arc::new(std::sync::Mutex::new(Vec::new()));
    let removed = removals.clone();
    model.outbox = Some(
        Outbox::new(
            Arc::new(move |edit| {
                let ids = {
                    let mut removed = removed.lock().unwrap();
                    if let Edit::Remove(id) = edit {
                        removed.push(id);
                    }
                    removed.clone()
                };
                Ok(State {
                    items: (1..=3)
                        .map(|i| MobileQueuedPrompt {
                            id: Uuid::from_u128(i),
                            thread_id: "test".into(),
                            text: format!("Saved reply {i}"),
                            issue: None,
                        })
                        .filter(|item| !ids.contains(&item.id))
                        .collect(),
                    pending: None,
                })
            }),
            Arc::new(|| panic!("no probe")),
            Arc::new(|_, _| panic!("no delivery")),
        )
        .unwrap(),
    );
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    assert!(ui.input("outbox", Input::Activate));
    let Control::Button { action, .. } = &ui.node("remove-queued").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    assert!(ui.input("queued-replies", Input::Open(1)));
    ui.dispatch(stale);
    assert!(
        removals.lock().unwrap().is_empty(),
        "stale action removed the previously selected reply"
    );
    assert!(ui.input("remove-queued", Input::Activate));
    assert_eq!(*removals.lock().unwrap(), vec![Uuid::from_u128(2)]);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_outbox_short_window_keeps_the_review_and_delivery_controls_reachable() {
    use crate::companion::outbox::{Outbox, State};
    use bruhs_models::mobile::MobileQueuedPrompt;
    let mut model = inbox(true, "");
    model.outbox = Some(
        Outbox::new(
            Arc::new(|_| {
                Ok(State {
                    items: (1..=2)
                        .map(|i| MobileQueuedPrompt {
                            id: Uuid::from_u128(i),
                            thread_id: "test".into(),
                            text: format!("Queued reply {i}"),
                            issue: None,
                        })
                        .collect(),
                    pending: None,
                })
            }),
            Arc::new(|| panic!("no probe")),
            Arc::new(|_, _| panic!("no delivery")),
        )
        .unwrap(),
    );
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 844., 235.);
    assert!(ui.input("outbox", Input::Activate));
    for (width, height) in [(844., 235.), (280., 300.), (390., 844.), (834., 1210.)] {
        ui.resize(width, height);
        for key in [
            "queued-text",
            "queued-replies",
            "remove-queued",
            "check-queued",
            "outbox-back",
        ] {
            let size = ui.node(key).unwrap().bounds;
            assert!(
                size.height >= 44. && size.width >= 44.,
                "compact outbox hid the active review or action {key}: {size:?}"
            );
        }
    }
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_thread_link_requires_review_and_appends_once_after_authorized_read() {
    use std::sync::Mutex;
    let mut model = inbox(true, "Keep this draft");
    let Some(History::Ready(page)) = &model.history else {
        unreachable!()
    };
    let snapshot = page.source().clone();
    let saved = Arc::new(Mutex::new(Vec::new()));
    let writes = saved.clone();
    let connection = model.pages.connection.as_mut().unwrap();
    connection.submit = Some(Arc::new(|_| panic!("a draft must not submit")));
    connection.drafts.as_mut().unwrap().save = Arc::new(move |thread, text| {
        assert_eq!(thread, "test");
        writes.lock().unwrap().push(text.to_owned());
        Ok(())
    });
    model.reader = Some(Arc::new(move |id, before| {
        assert_eq!(id, "test");
        assert_eq!(before, None);
        Ok(snapshot.clone())
    }));
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    let link = "bruhs://thread/test?prompt=Review+the+caf%C3%A9%20%E2%80%8B%F0%9F%8D%8A";
    assert!(
        ui.open_url(link),
        "existing thread prompt did not open for review"
    );
    assert!(ui.node("link-warning").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(saved.lock().unwrap().is_empty());
    let Control::Button { action, .. } = &ui.node("open-linked-draft").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    assert!(ui.input("dismiss-link", Input::Activate));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        unreachable!()
    };
    assert_eq!(value, "Keep this draft");
    assert!(ui.open_url(link));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("open-linked-draft", Input::Activate));
    assert!(!ui.input("open-linked-draft", Input::Activate));
    let mut reads = ui.take_requests();
    assert_eq!(reads.len(), 1);
    let result = reads.pop().unwrap().run().unwrap();
    assert!(saved.lock().unwrap().is_empty());
    assert!(ui.complete(result));
    assert_eq!(
        *saved.lock().unwrap(),
        ["Keep this draft\nReview the café 🍊"]
    );
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        unreachable!()
    };
    assert_eq!(value, "Keep this draft\nReview the café 🍊");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_thread_link_during_restore_cannot_be_replayed_on_a_different_computer() {
    use crate::companion::paired::{Catalog, Computer, Event, Launch};
    let laptop = |origin: &str| {
        Computer::new("Laptop".into(), || {
            let mut model = inbox(true, "Saved text");
            let Some(History::Ready(page)) = &model.history else {
                unreachable!()
            };
            let page = page.source().clone();
            let mut connection = model.pages.connection.take().unwrap();
            connection.submit = Some(Arc::new(|_| panic!("no submission")));
            connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("wrong draft"));
            Ok(Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |_, _| Ok(page.clone()),
            )
            .with_connection(connection))
        })
        .with_origin(origin)
    };
    let app = Paired::new(move || Ok(vec![laptop("https://second.invalid")]))
        .with_restore(move || Ok(Launch::Resume(laptop("https://first.invalid"))));
    let mut ui = Session::with_scroll_areas(app, 390., 844.);
    let link = "https://bruhs.ai/prompt#thread/test?prompt=Read+the+notes";
    assert!(
        ui.open_url(link),
        "thread link lost during saved host restore"
    );
    for _ in 0..2 {
        let ready = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(ready));
    }
    let Control::Button { action, .. } = &ui.node("open-linked-draft").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    assert!(ui.input("open-linked-draft", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("dismiss-link", Input::Activate));
    ui.dispatch(Action::Connection(Event::List));
    let list = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(list));
    assert!(ui.input("hosts", Input::Open(0)));
    let ready = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(ready));
    assert!(ui.node("open-linked-draft").is_none());
    assert!(ui.open_url(link));
    assert!(!ui.complete(late));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("open-linked-draft").is_some());
}

#[test]
fn phone_thread_link_refuses_invalid_or_untrusted_targets_without_leaving_the_composer() {
    for access in ["allowed", "read-only", "expired", "revoked"] {
        let mut model = inbox(access != "read-only", "Keep");
        model.reader = Some(Arc::new(|_, _| panic!("unapproved read")));
        let connection = model.pages.connection.as_mut().unwrap();
        connection.submit = Some(Arc::new(|_| panic!("no sends")));
        connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("no writes"));
        if access == "expired" {
            connection.device.expires_at_ms = 0;
        }
        connection.device.revoked = access == "revoked";
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
        for link in [
            "bruhs://thread/test?prompt",
            "bruhs://thread/test?prompt=%E2%80%8B",
            "bruhs://thread/test?prompt=one&prompt=two",
            "bruhs://thread/test?prompt=valid&host=other.invalid",
            "bruhs://thread/test?prompt=bad%",
            "bruhs://thread/test?prompt=%ff",
            "bruhs://thread/../test?prompt=valid",
            "bruhs://thread/unknown?prompt=valid",
            "https://wrong.invalid/prompt#thread/test?prompt=valid",
        ] {
            let malformed = bruhs_models::logic::app_link::parse_prompt_link(link).is_err();
            assert_eq!(
                ui.open_url(link),
                malformed,
                "unexpected handling for {link}"
            );
            assert_eq!(ui.node("invalid-link").is_some(), malformed);
            if malformed {
                assert!(ui.input("dismiss-invalid-link", Input::Activate));
            }
            assert!(ui.node("link-heading").is_none());
        }
        if access != "allowed" {
            assert!(!ui.open_url("bruhs://thread/test?prompt=valid"));
        }
        assert!(ui.take_requests().is_empty());
        assert!(ui.node("link-heading").is_none());
    }
}

#[test]
fn phone_thread_link_interrupted_confirmation_preserves_the_draft_and_requires_another_tap() {
    let mut model = inbox(true, "Keep");
    let Some(History::Ready(page)) = &model.history else {
        unreachable!()
    };
    let snapshot = page.source().clone();
    model.reader = Some(Arc::new(move |_, _| Ok(snapshot.clone())));
    let connection = model.pages.connection.as_mut().unwrap();
    connection.submit = Some(Arc::new(|_| panic!("no sends")));
    connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("interrupted save"));
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 320., 320.);
    assert!(ui.open_url("bruhs://thread/test?prompt=Proposed"));
    assert!(ui.input("open-linked-draft", Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(!ui.input("open-linked-draft", Input::Activate));
    ui.set_active(true);
    assert!(!ui.complete(stale));
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("link-error").is_some());
    assert!(ui.input("dismiss-link", Input::Activate));
    let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
        unreachable!()
    };
    assert_eq!(value, "Keep");
}

#[test]
fn phone_thread_link_slow_storage_keeps_review_responsive_until_confirmation_settles() {
    use crate::companion::paired::{Catalog, Computer, Event, Launch};
    use std::{
        sync::{mpsc, Mutex},
        time::{Duration, Instant},
    };
    for (succeed, interrupt) in [(false, false), (true, false), (true, true)] {
        let (began, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let wait = Arc::new(Mutex::new(wait));
        let host = Computer::new("Laptop".into(), move || {
            let mut model = inbox(true, "Keep");
            let Some(History::Ready(page)) = &model.history else {
                unreachable!()
            };
            let page = page.source().clone();
            let mut connection = model.pages.connection.take().unwrap();
            connection.submit = Some(Arc::new(|_| panic!("no sends")));
            connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("unchecked write"));
            let mut catalog = Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |_, _| Ok(page.clone()),
            )
            .with_connection(connection);
            let began = began.clone();
            let wait = wait.clone();
            catalog.set_link_writer(Arc::new(move |id, old, text| {
                assert_eq!((id, old, text), ("test", "Keep", "Keep\nNew"));
                began.send(()).unwrap();
                if wait
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_millis(500))
                    .is_ok()
                    && succeed
                {
                    Ok(())
                } else {
                    Err(Failure::Storage)
                }
            }));
            Ok(catalog)
        });
        let mut ui = Session::with_scroll_areas(
            Paired::new(|| panic!("unexpected list"))
                .with_restore(move || Ok(Launch::Resume(host))),
            390.,
            844.,
        );
        for _ in 0..2 {
            let ready = ui.take_requests().pop().unwrap().run().unwrap();
            assert!(ui.complete(ready));
        }
        assert!(ui.open_url("bruhs://thread/test?prompt=New"));
        assert!(ui.input("open-linked-draft", Input::Activate));
        let read = ui.take_requests().pop().unwrap().run().unwrap();
        let start = Instant::now();
        assert!(ui.complete(read));
        eprintln!("Linked draft dispatch took {:?}", start.elapsed());
        assert!(
            started.try_recv().is_err(),
            "linked draft storage blocked the UI update"
        );
        let mut requests = ui.take_requests();
        assert_eq!(requests.len(), 1);
        let request = requests.pop().unwrap();
        let worker = std::thread::spawn(move || request.run().unwrap());
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        ui.resize(320., 390.);
        assert!(!ui.input("open-linked-draft", Input::Activate));
        assert!(!ui.input("dismiss-link", Input::Activate));
        assert!(ui.take_requests().is_empty());
        ui.dispatch(Action::Connection(Event::Disconnect));
        ui.dispatch(Action::Connection(Event::List));
        assert!(ui.node("linked-text").is_some());
        if interrupt {
            ui.set_active(false);
        }
        release.send(()).unwrap();
        assert!(ui.complete(worker.join().unwrap()));
        if interrupt {
            assert!(ui.take_requests().is_empty());
            assert!(ui.node("message").is_none());
            ui.set_active(true);
            let read = ui.take_requests().pop().unwrap().run().unwrap();
            assert!(ui.complete(read));
        }
        if succeed {
            let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
                unreachable!()
            };
            assert_eq!(value, "Keep\nNew");
        } else {
            assert!(ui.node("link-error").is_some());
            assert!(ui.node("linked-text").is_some());
            assert!(ui.input("dismiss-link", Input::Activate));
            assert!(ui.node("results").is_some());
        }
    }
}

#[test]
fn phone_composer_grows_for_wrapped_drafts_without_hiding_the_transcript() {
    struct Composer(Inbox, String, Rect);
    impl App for Composer {
        type Action = Action;
        fn view(&self) -> View<Action> {
            peel::column([
                peel::spacer(),
                self.0
                    .phone_composer(&self.0.threads[0], &self.1, true, self.2),
            ])
            .gap(0)
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }
    let measure = |value: &str, height: f64| {
        let bounds = Rect {
            width: 390.,
            height,
            ..Default::default()
        };
        let ui = Session::new(
            Composer(inbox(true, ""), value.to_owned(), bounds),
            390.,
            height,
        );
        let editor = ui.node("message").unwrap();
        let send = ui.node("send").unwrap();
        assert!(editor.bounds.y + editor.bounds.height <= send.bounds.y);
        assert!(send.bounds.y + 44. <= height);
        assert!(editor.bounds.y >= 120.);
        editor.bounds.height
    };
    let single = measure("Hello", 430.);
    assert_eq!(single, 38.);
    let three = measure("First\n東京 🍊\n", 430.);
    assert!(
        three >= 16. + 3. * 19.,
        "multiline draft collapsed above keyboard"
    );
    assert!(measure(&"word ".repeat(26), 430.) >= three);
    let five = measure("1\n2\n3\n4\n5", 430.);
    assert!(five > three);
    assert_eq!(measure(&"東京\n".repeat(10_000), 430.), five);
    assert!(measure("1\n2\n3\n4\n5", 270.) < five);
}

#[test]
fn phone_new_draft_link_requires_two_confirmations_and_never_submits_the_prompt() {
    use crate::companion::{
        commands::Outcome,
        pages::{Data, Request},
    };
    use bruhs_models::mobile::{MobileAction, MobileLinkStatus, MobileLinkedDraft};
    use std::sync::Mutex;

    for append in [false, true] {
        let mut model = inbox(true, "Keep");
        let Some(History::Ready(page)) = &model.history else {
            unreachable!()
        };
        let mut page = page.source().clone();
        let next = if append { "test" } else { "created" };
        page.thread.id = next.into();
        page.model = "available".into();
        let reads = Arc::new(AtomicUsize::new(0));
        let watched = reads.clone();
        model.reader = Some(Arc::new(move |id, _| {
            assert_eq!(id, next);
            assert_eq!(watched.fetch_add(1, Ordering::SeqCst), 0);
            Ok(page.clone())
        }));
        let connection = model.pages.connection.as_mut().unwrap();
        let link_id = Uuid::from_u128(12);
        let reservations = Arc::new(AtomicUsize::new(0));
        let count = reservations.clone();
        connection.submit = Some(Arc::new(move |action| {
            let MobileAction::OpenLinkedDraft { target } = action else {
                panic!("receiving a link cannot send a prompt")
            };
            assert_eq!(count.fetch_add(1, Ordering::SeqCst), 0);
            assert_eq!(target.repository.as_deref(), Some("demo/garden"));
            assert_eq!(target.provider.as_deref(), Some("codex"));
            assert_eq!(target.model.as_deref(), Some("gpt-5"));
            assert!(target.project_id.is_none() && target.pull_request.is_none());
            Ok(Outcome::Opened(link_id))
        }));
        let saved = Arc::new(Mutex::new(Vec::new()));
        let writes = saved.clone();
        connection.drafts.as_mut().unwrap().save = Arc::new(move |id, text| {
            assert_eq!(id, next);
            writes.lock().unwrap().push(text.to_owned());
            Ok(())
        });
        connection.read = Arc::new(move |request| {
            assert!(matches!(request, Request::Link(id) if id == link_id));
            Ok(Data::Linked(MobileLinkedDraft {
                link_id,
                state: MobileLinkStatus::Ready {
                    thread_id: next.into(),
                    model: "available".into(),
                    model_fallback: true,
                    without_project: false,
                },
            }))
        });
        connection.device.scopes.insert(MobileScope::LinkedDrafts);
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 740.);
        let link="https://bruhs.ai/prompt#/new?prompt=Review+this&repo=demo%2Fgarden&provider=codex&model=gpt-5";
        assert!(
            ui.open_url(link),
            "new thread prompt did not open for review"
        );
        assert_eq!(
            ui.node("linked-text").unwrap().control.name(),
            "Review this"
        );
        assert!(ui
            .node("linked-target")
            .unwrap()
            .control
            .name()
            .contains("demo/garden"));
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("dismiss-link", Input::Activate));
        assert!(ui.node("message").is_some());
        assert!(ui.open_url(link));
        let Control::Button { action, .. } = &ui.node("prepare-linked-draft").unwrap().control
        else {
            unreachable!()
        };
        let stale = action.clone();
        assert!(ui.input("prepare-linked-draft", Input::Activate));
        assert!(!ui.open_url(link));
        for _ in 0..2 {
            let mut pending = ui.take_requests();
            assert_eq!(pending.len(), 1);
            assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
        }
        assert_eq!(reservations.load(Ordering::SeqCst), 1);
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        assert!(saved.lock().unwrap().is_empty());
        assert!(ui
            .node("linked-fallback")
            .unwrap()
            .control
            .name()
            .contains("available"));
        ui.dispatch(stale);
        assert!(ui.take_requests().is_empty());
        assert_eq!(
            ui.node("open-linked-draft").unwrap().control.name(),
            if append {
                "Append to saved draft"
            } else {
                "Open draft"
            }
        );
        assert!(ui.input("open-linked-draft", Input::Activate));
        let ready = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(ready));
        let expected = if append {
            "Keep\nReview this"
        } else {
            "Review this"
        };
        assert_eq!(*saved.lock().unwrap(), [expected]);
        let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
            unreachable!()
        };
        assert_eq!(value, expected);
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn phone_new_draft_link_denies_ambiguous_targets_and_limited_grants() {
    let valid = "bruhs://new?prompt=Keep";
    for missing in [
        None,
        Some(MobileScope::Read),
        Some(MobileScope::Prompt),
        Some(MobileScope::LinkedDrafts),
    ] {
        let mut model = inbox(true, "Keep");
        model.reader = Some(Arc::new(|_, _| panic!("no read")));
        let connection = model.pages.connection.as_mut().unwrap();
        connection.device.scopes.insert(MobileScope::LinkedDrafts);
        connection.submit = Some(Arc::new(|_| panic!("no command")));
        connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("no write"));
        if let Some(scope) = &missing {
            connection.device.scopes.remove(scope);
        }
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 375., 690.);
        for invalid in [
            "bruhs://new?prompt=Bad&host=bad.invalid",
            "bruhs://new?prompt=Bad&pr=demo%2Fgarden%2342&provider=codex",
            "bruhs://new?prompt=Bad&repo=demo/garden&repo=demo/other",
            "bruhs://new?prompt=Bad&provider=codex&model=%FF",
            "bruhs://new?prompt=Bad&repo=%20",
            "bruhs://new?prompt=Bad&provider=+&model=gpt-5",
            "bruhs://new?prompt=Bad&model=+&provider=codex",
            "bruhs://new?prompt=Bad&pr=demo/garden%23",
            "bruhs://new?prompt=Bad&repo=../../garden",
            "bruhs://new?prompt=Bad&project_id=foreign",
            "bruhs://new?pr=demo%2Fgarden%2342&prompt=+",
            "https://other.invalid/prompt#/new?prompt=Bad",
        ] {
            let malformed = bruhs_models::logic::app_link::parse_prompt_link(invalid).is_err();
            assert_eq!(
                ui.open_url(invalid),
                malformed,
                "unexpected handling for {invalid}"
            );
            assert_eq!(ui.node("invalid-link").is_some(), malformed);
            if malformed {
                assert!(ui.input("dismiss-invalid-link", Input::Activate));
            }
            assert!(ui.node("link-heading").is_none());
        }
        if missing.is_some() {
            assert!(!ui.open_url("bruhs://new?pr=demo%2Fgarden%2342"));
        }
        assert_eq!(ui.open_url(valid), missing.is_none());
        if missing.is_none() {
            assert!(ui.input("dismiss-link", Input::Activate));
        }
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_new_draft_link_checks_the_prepared_destination_again_before_saving() {
    use crate::companion::{
        commands::Outcome,
        pages::{Data, Request},
    };
    use bruhs_models::mobile::{MobileAction, MobileLinkStatus, MobileLinkedDraft};

    for changed in ["thread", "model", "fallback", "project", "access"] {
        let mut model = inbox(true, "Keep");
        model.reader = Some(Arc::new(|_, _| panic!("changed target must not be opened")));
        let connection = model.pages.connection.as_mut().unwrap();
        connection.device.scopes.insert(MobileScope::LinkedDrafts);
        let link_id = Uuid::from_u128(83);
        connection.submit = Some(Arc::new(move |action| {
            assert!(matches!(action, MobileAction::OpenLinkedDraft { .. }));
            Ok(Outcome::Opened(link_id))
        }));
        connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("no write"));
        let checks = Arc::new(AtomicUsize::new(0));
        let count = checks.clone();
        connection.read = Arc::new(move |request| {
            assert!(matches!(request,Request::Link(id) if id==link_id));
            let replace = count.fetch_add(1, Ordering::SeqCst) != 0;
            if replace && changed == "access" {
                return Err(Failure::Access);
            }
            Ok(Data::Linked(MobileLinkedDraft {
                link_id,
                state: MobileLinkStatus::Ready {
                    thread_id: if replace && changed == "thread" {
                        "other".into()
                    } else {
                        "test".into()
                    },
                    model: if replace && changed == "model" {
                        "other".into()
                    } else {
                        "gpt-5".into()
                    },
                    model_fallback: replace && changed == "fallback",
                    without_project: replace && changed == "project",
                },
            }))
        });
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 375., 690.);
        assert!(ui.open_url("bruhs://new?prompt=Keep"));
        assert!(ui.input("prepare-linked-draft", Input::Activate));
        for _ in 0..2 {
            let ready = ui.take_requests().pop().unwrap().run().unwrap();
            assert!(ui.complete(ready));
        }
        assert!(ui.input("open-linked-draft", Input::Activate));
        let ready = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(ready));
        assert_eq!(checks.load(Ordering::SeqCst), 2);
        assert!(ui.node("message").is_none());
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_new_draft_link_rechecks_access_after_backgrounding_without_repeating_setup() {
    use crate::companion::{
        commands::Outcome,
        pages::{Data, Request},
        paired::Event,
    };
    use bruhs_models::mobile::{MobileAction, MobileLinkStatus, MobileLinkedDraft};
    for response in [Ok(()), Err(Failure::Access), Err(Failure::Unavailable)] {
        let mut model = inbox(true, "Keep");
        model.reader = Some(Arc::new(|_, _| panic!("a separate open is required")));
        let connection = model.pages.connection.as_mut().unwrap();
        connection.device.scopes.insert(MobileScope::LinkedDrafts);
        let link_id = Uuid::from_u128(84);
        let submissions = Arc::new(AtomicUsize::new(0));
        let commands = submissions.clone();
        connection.submit = Some(Arc::new(move |action| {
            let MobileAction::OpenLinkedDraft { target } = action else {
                panic!("unexpected command")
            };
            assert_eq!(target.pull_request.as_deref(), Some("demo/garden#42"));
            assert_eq!(commands.fetch_add(1, Ordering::SeqCst), 0);
            Ok(Outcome::Opened(link_id))
        }));
        connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("no write"));
        connection.read = Arc::new(move |request| match request {
            Request::CheckCreation => response.map(|()| Data::CreationAllowed),
            Request::Link(id) if id == link_id && response.is_ok() => {
                Ok(Data::Linked(MobileLinkedDraft {
                    link_id,
                    state: MobileLinkStatus::Checkout {
                        project: "Garden".into(),
                        error: None,
                    },
                }))
            }
            _ => panic!("unapproved read"),
        });
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 375., 690.);
        let link = "bruhs://new?prompt=Review&pr=demo/garden%2342";
        assert!(ui.open_url(link));
        assert!(ui.input("prepare-linked-draft", Input::Activate));
        assert!(!ui.input("close-progress", Input::Activate));
        ui.dispatch(Action::Connection(Event::List));
        assert!(ui.node("progress").is_some());
        let ready = ui.take_requests().pop().unwrap().run().unwrap();
        ui.set_active(false);
        assert!(ui.complete(ready));
        assert!(ui.take_requests().is_empty());
        ui.set_active(true);
        let permitted = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(permitted));
        match response {
            Ok(()) => {
                let check = ui.take_requests().pop().unwrap().run().unwrap();
                assert!(ui.complete(check));
                assert!(ui.node("confirm-checkout").is_some());
                assert!(ui.node("linked-text").is_some());
                assert!(ui.input("close-progress", Input::Activate));
                assert!(ui.node("results").is_some());
            }
            Err(Failure::Unavailable) => {
                assert!(ui.node("retry-creation").is_some());
                assert!(ui.input("disconnect", Input::Activate));
                assert!(ui.node("retry-creation").is_none());
            }
            _ => assert!(ui.node("linked-text").is_none()),
        }
        assert_eq!(submissions.load(Ordering::SeqCst), 1);
        assert!(ui.node("message").is_none());
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_pull_link_without_prompt_preserves_saved_drafts_and_requires_review() {
    use crate::companion::{
        commands::Outcome,
        pages::{Data, Request},
    };
    use bruhs_models::mobile::{MobileAction, MobileLinkStatus, MobileLinkedDraft};
    for draft in ["Keep 東京 🍊\n", ""] {
        let mut model = inbox(true, draft);
        let Some(History::Ready(page)) = &model.history else {
            unreachable!()
        };
        let page = page.source().clone();
        model.reader = Some(Arc::new(move |id, _| {
            assert_eq!(id, "test");
            Ok(page.clone())
        }));
        let connection = model.pages.connection.as_mut().unwrap();
        connection.device.scopes.insert(MobileScope::LinkedDrafts);
        let link_id = Uuid::from_u128(85);
        connection.submit = Some(Arc::new(move |action| {
            let MobileAction::OpenLinkedDraft { target } = action else {
                panic!("a link cannot send a prompt")
            };
            assert_eq!(target.pull_request.as_deref(), Some("demo/garden#42"));
            Ok(Outcome::Opened(link_id))
        }));
        connection.drafts.as_mut().unwrap().save =
            Arc::new(|_, _| panic!("unexpected draft write"));
        connection.read = Arc::new(move |request| {
            assert!(matches!(request, Request::Link(id) if id==link_id));
            Ok(Data::Linked(MobileLinkedDraft {
                link_id,
                state: MobileLinkStatus::Ready {
                    thread_id: "test".into(),
                    model: "gpt-5".into(),
                    model_fallback: false,
                    without_project: false,
                },
            }))
        });
        let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 680.);
        let url = "bruhs://new?pr=demo%2Fgarden%2342";
        assert!(
            ui.open_url(url),
            "pull request without a prompt lost before review"
        );
        assert!(ui.node("linked-text").is_none());
        assert_eq!(
            ui.node("linked-target").unwrap().control.name(),
            "demo/garden#42"
        );
        assert!(ui.input("dismiss-link", Input::Activate));
        assert!(ui.take_requests().is_empty());
        assert!(ui.open_url(url));
        assert!(ui.input("prepare-linked-draft", Input::Activate));
        for _ in 0..2 {
            let ready = ui.take_requests().pop().unwrap().run().unwrap();
            assert!(ui.complete(ready));
        }
        assert!(ui.take_requests().is_empty());
        assert_eq!(
            ui.node("open-linked-draft").unwrap().control.name(),
            "Open thread"
        );
        assert!(ui.input("open-linked-draft", Input::Activate));
        let ready = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(ready));
        let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
            unreachable!()
        };
        assert_eq!(value, draft);
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_pull_link_parser_errors_leave_the_draft_intact_and_hide_url_contents() {
    let mut model = inbox(true, "Keep");
    model.reader = Some(Arc::new(|_, _| panic!("unexpected read")));
    let connection = model.pages.connection.as_mut().unwrap();
    connection.submit = Some(Arc::new(|_| panic!("unexpected command")));
    connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("unexpected save"));
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 320., 400.);
    for (link, warning) in [
        ("bruhs://new?pr=secret", "unreadable pull request"),
        (
            "bruhs://new?repo=secret&prompt=secret",
            "unreadable repository",
        ),
        (
            "bruhs://thread/test?prompt=secret&prompt=secret",
            "more than one prompt",
        ),
    ] {
        ui.open_url(link);
        let error = ui
            .node("invalid-link")
            .expect("missing malformed link explanation");
        assert!(error.control.name().contains(warning));
        assert!(!error.control.name().contains("secret"));
        assert!(ui.node("link-heading").is_none());
        assert!(ui.input("dismiss-invalid-link", Input::Activate));
        assert!(ui.node("invalid-link").is_none());
        let Control::Editor { value, .. } = &ui.node("message").unwrap().control else {
            unreachable!()
        };
        assert_eq!(value, "Keep");
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_link_host_cold_restore_keeps_the_review_after_preparing_on_the_saved_computer() {
    use crate::companion::{
        commands::Outcome,
        pages::{Data, Request},
        paired::{Catalog, Computer, Launch},
    };
    use bruhs_models::mobile::{MobileAction, MobileLinkStatus, MobileLinkedDraft};

    let app = Paired::new(|| panic!("unexpected host switch")).with_restore(|| {
        let host = Computer::new("Laptop".into(), || {
            let mut model = inbox(true, "Saved");
            let mut connection = model.pages.connection.take().unwrap();
            connection.device.scopes.insert(MobileScope::LinkedDrafts);
            let link_id = Uuid::from_u128(86);
            connection.submit = Some(Arc::new(move |action| {
                assert!(matches!(action, MobileAction::OpenLinkedDraft { .. }));
                Ok(Outcome::Opened(link_id))
            }));
            connection.drafts.as_mut().unwrap().save = Arc::new(|_, _| panic!("unconfirmed save"));
            connection.read = Arc::new(move |request| {
                assert!(matches!(request,Request::Link(id) if id==link_id));
                Ok(Data::Linked(MobileLinkedDraft {
                    link_id,
                    state: MobileLinkStatus::Ready {
                        thread_id: "test".into(),
                        model: "gpt-5".into(),
                        model_fallback: false,
                        without_project: false,
                    },
                }))
            });
            Ok(Catalog::new(vec![], Default::default(), |_, _| {
                panic!("unconfirmed read")
            })
            .with_connection(connection))
        })
        .with_origin("https://saved.invalid");
        Ok(Launch::Resume(host))
    });
    let mut ui = Session::with_scroll_areas(app, 390., 844.);
    assert!(ui.open_url("bruhs://new?prompt=Keep"));
    let complete = |ui: &mut Session<Paired>| {
        let mut requests = ui.take_requests();
        assert_eq!(requests.len(), 1);
        assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
    };
    complete(&mut ui);
    complete(&mut ui);
    assert_eq!(
        ui.node("linked-host").unwrap().control.name(),
        "https://saved.invalid"
    );
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("prepare-linked-draft", Input::Activate));
    complete(&mut ui);
    complete(&mut ui);
    let open = ui
        .node("open-linked-draft")
        .expect("saved computer dropped the prepared review after cold restore");
    assert_eq!(open.control.name(), "Append to saved draft");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_diff_review_retains_only_the_open_foreground_document() {
    let mut model = inbox(true, "keep");
    let conn = model.pages.connection.as_mut().unwrap();
    conn.device.scopes.insert(MobileScope::Diff);
    conn.read = Arc::new(|_| Err(Failure::Unavailable));
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 390., 844.);
    let Control::Document { text, .. } = &ui.node("history").unwrap().control else {
        panic!("missing history");
    };
    let history = text.clone();
    assert!(ui.model().suspended_document().is_none());
    assert!(ui.input("view-diff", Input::Activate));
    let id = ui
        .model()
        .suspended_document()
        .expect("diff review discarded its transcript identity");
    assert!(peel::TextBuffer::for_document(&id)
        .snapshot()
        .same_document(&history));
    assert!(ui.input("back", Input::Activate));
    assert!(ui.model().suspended_document().is_none());
    assert!(ui.input("view-diff", Input::Activate));
    ui.set_active(false);
    assert!(ui.model().suspended_document().is_none());
    ui.set_active(true);
    assert!(ui.model().suspended_document().is_some());
    ui.dispatch(Action::Connection(
        crate::companion::paired::Event::Disconnect,
    ));
    assert!(ui.model().suspended_document().is_none());
}
