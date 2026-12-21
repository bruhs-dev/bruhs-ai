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
