use super::*;
use bruhs_peel::companion::{paired::Launch, Action};
use std::sync::mpsc;

fn directory(app: Paired) -> Session<Paired> {
    let mut ui = Session::with_scroll_areas(app.with_restore(|| Ok(Launch::Setup)), 390., 844.);
    finish(&mut ui);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(0)));
    finish(&mut ui);
    ui
}

fn timer(ui: &mut Session<Paired>) -> peel::Request<Action> {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    let timer = pending.pop().unwrap();
    assert_eq!(timer.key(), Some("directory-refresh"));
    assert!(timer.delay().is_some());
    timer
}

#[test]
fn catalog_rechecks_pairing_device_and_all_grants_before_paging() {
    for changed in ["removed", "expired", "lost-read", "reduced", "other-device"] {
        let fake = Fake::default();
        fake.0.lock().unwrap().diff = true;
        let app = if changed == "other-device" {
            let host = directory_endpoint(
                "Laptop",
                Reassigned {
                    endpoint: fake.clone(),
                },
            );
            Paired::new(move || Ok(vec![host.clone()]))
        } else {
            model(fake.clone())
        };
        let mut ui = directory(app);
        finish(&mut ui);
        {
            let mut state = fake.0.lock().unwrap();
            state.requests.clear();
            match changed {
                "expired" => state.expired = true,
                "lost-read" => state.no_read = true,
                "reduced" => state.diff = false,
                _ => state.removed = true,
            }
        }
        finish(&mut ui);
        assert!(ui.node("results").is_none(), "{changed}");
        assert!(ui.node("error").is_some());
        assert!(ui.take_requests().is_empty());
        let state = fake.0.lock().unwrap();
        if changed == "removed" {
            assert!(state.requests.is_empty());
        } else {
            assert_eq!(state.requests, ["/api/mobile/session"]);
        }
        assert!(state.posted.is_empty());
        drop(state);
    }
}

#[test]
fn catalog_stays_available_offline_then_recovers_without_submitting_anything() {
    let fake = Fake::default();
    let mut ui = directory(model(fake.clone()));
    let Control::List { rows, .. } = &ui.node("results").unwrap().control else {
        panic!("results")
    };
    let original = rows.clone();
    for i in 0..3 {
        let t = timer(&mut ui);
        assert_eq!(t.delay(), Some(Duration::from_secs(8)));
        assert!(ui.complete(t.run().unwrap()));
        fake.0.lock().unwrap().offline = i == 1;
        finish(&mut ui);
        if i == 1 {
            assert!(ui.node("reconnect").is_some());
            let timer = timer(&mut ui);
            assert!(timer.delay().unwrap() > Duration::from_secs(29));
            fake.0.lock().unwrap().offline = false;
            assert!(ui.input("reconnect", Input::Activate));
            assert!(timer.run().is_none());
            finish_session_check(&mut ui, &fake);
            finish(&mut ui);
        }
        let Control::List { rows, .. } = &ui.node("results").unwrap().control else {
            panic!("cached results")
        };
        assert!(rows.same_snapshot(&original));
        assert!(ui.node("reconnect").is_none());
    }
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[test]
fn catalog_drops_late_reads_during_host_switch_and_thread_navigation() {
    let first = Fake::default();
    let second = Fake::default();
    let hosts = vec![
        directory_endpoint("Laptop", first.clone()),
        directory_endpoint("Office", second.clone()),
    ];
    let mut ui = directory(Paired::new(move || Ok(hosts.clone())));
    finish(&mut ui);
    first.0.lock().unwrap().revoked = true;
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("disconnect", Input::Activate));
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(3)));
    finish(&mut ui);
    assert!(!ui.complete(old));
    assert_eq!(
        ui.node("disconnect").unwrap().control.accessibility_label(),
        Some("Office, Read only")
    );
    finish(&mut ui);
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("results", Input::Open(1)));
    assert!(!ui.complete(stale));
    finish(&mut ui);
    assert!(ui.node("history").is_some());
    assert!(ui
        .take_requests()
        .iter()
        .all(|r| r.key() != Some("directory-refresh")));
    assert!(ui.input("back", Input::Activate));
    let pending = timer(&mut ui);
    assert!(ui.input("filter", Input::Activate));
    assert!(pending.run().is_none());
    assert!(ui.node("project-list").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("filter", Input::Activate));
    let _ = timer(&mut ui);
}

#[derive(Clone)]
struct Changing {
    fake: Fake,
    started: mpsc::Sender<()>,
}

impl Transport for Changing {
    async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
        let page = request.url.path() == "/api/mobile/threads";
        let mut response = self.fake.send(request).await?;
        if page {
            let (reordered, stall) = {
                let state = self.fake.0.lock().unwrap();
                (state.reordered, state.running)
            };
            if stall {
                self.started.send(()).unwrap();
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
            if reordered {
                let mut thread = fixture::threads().remove(1);
                let kept = thread.clone();
                thread.id = "new".into();
                thread.title = "New project".into();
                response.body = serde_json::to_vec(&MobileReadReply::Threads(MobileThreadPage {
                    threads: vec![kept, thread],
                    next_offset: None,
                }))
                .unwrap();
            }
        }
        Ok(response)
    }
}

fn changing(fake: &Fake) -> (Session<Paired>, mpsc::Receiver<()>) {
    let (started, rx) = mpsc::channel();
    let host = directory_endpoint(
        "Laptop",
        Changing {
            fake: fake.clone(),
            started,
        },
    );
    (directory(Paired::new(move || Ok(vec![host.clone()]))), rx)
}

#[test]
fn catalog_cancels_an_in_progress_page_on_background_and_stops_before_the_next() {
    let fake = Fake::default();
    let (mut ui, started) = changing(&fake);
    finish(&mut ui);
    fake.0.lock().unwrap().running = true;
    let pending = ui.take_requests().pop().unwrap();
    let (done, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || done.send(pending.run().is_none()).unwrap());
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    ui.set_active(false);
    assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap());
    worker.join().unwrap();
    assert!(ui.take_requests().is_empty());
    assert_eq!(
        fake.0.lock().unwrap().requests.last().unwrap(),
        "/api/mobile/threads?offset=0"
    );
    fake.0.lock().unwrap().running = false;
    ui.set_active(true);
    finish(&mut ui);
    assert!(ui.node("results").is_some());
    let _ = timer(&mut ui);
}

#[test]
fn catalog_keeps_thread_identity_and_never_reassigns_removed_row_keys() {
    let fake = Fake::default();
    let (mut ui, _) = changing(&fake);
    finish(&mut ui);
    fake.0.lock().unwrap().reordered = true;
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("results").unwrap().control else {
        panic!("updated results")
    };
    assert!(rows.position(1).is_some());
    assert!(rows.position(5).is_some());
    for removed in [0, 2, 3, 4] {
        assert!(rows.position(removed).is_none());
    }
    ui.dispatch(Action::Open(2));
    assert!(ui.node("results").is_some());
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.node("history").is_some());
    assert_eq!(
        fake.0.lock().unwrap().requests.last().unwrap(),
        "/api/mobile/thread?thread_id=phone-1"
    );
}

#[test]
fn catalog_resumes_after_pairing_and_draft_reviews_without_delivering_stale_results() {
    use bruhs_peel::companion::paired::{Offer, Route};
    for pair in [true, false] {
        for in_flight in [true, false] {
            let fake = Fake::default();
            {
                let mut state = fake.0.lock().unwrap();
                state.diff = true;
                state.commands = Some(Vec::new());
                state.drafts.insert("phone-1".into(), "Keep this".into());
            }
            let app = model(fake.clone()).with_pairing_links(|_| {
                Ok(Offer::new(
                    "https://desktop.invalid".into(),
                    true,
                    Route::Direct,
                    || panic!("review cannot pair automatically"),
                ))
            });
            let mut ui = directory(app);
            if in_flight {
                finish(&mut ui);
            }
            let stale = ui.take_requests().pop().unwrap().run().unwrap();
            let (url, cancel) = if pair {
                ("bruhs://pair?url=review", "back")
            } else {
                ("bruhs://thread/phone-1?prompt=Extra", "dismiss-link")
            };
            assert!(ui.open_url(url));
            assert!(ui.node("results").is_none());
            assert!(!ui.complete(stale));
            ui.set_active(false);
            ui.set_active(true);
            assert!(ui.take_requests().is_empty());
            fake.0.lock().unwrap().requests.clear();
            assert!(ui.input(cancel, Input::Activate));
            finish(&mut ui);
            assert!(ui.node("results").is_some());
            let next = timer(&mut ui);
            assert_eq!(next.delay(), Some(Duration::from_secs(8)));
            let state = fake.0.lock().unwrap();
            assert_eq!(
                state.requests,
                [
                    "/api/mobile/session",
                    "/api/mobile/threads?offset=0",
                    "/api/mobile/threads?offset=2"
                ]
            );
            assert!(state.posted.is_empty());
            assert!(state.commands.as_ref().unwrap().is_empty());
            assert_eq!(state.drafts["phone-1"], "Keep this");
            drop(state);
        }
    }
}

#[test]
fn catalog_remains_visible_and_refreshable_under_an_invalid_link_banner() {
    let fake = Fake::default();
    let mut ui = directory(model(fake));
    let pending = timer(&mut ui);
    assert!(ui.open_url("bruhs://thread/phone-1?prompt=a&prompt=b"));
    assert!(ui.node("invalid-link").is_some());
    assert!(ui.node("results").is_some());
    assert!(ui.complete(pending.run().unwrap()));
    finish(&mut ui);
    assert!(ui.input("dismiss-invalid-link", Input::Activate));
    assert!(ui.node("results").is_some());
    assert!(ui.node("invalid-link").is_none());
    let _ = timer(&mut ui);
}

#[test]
fn catalog_rearms_after_interrupted_explicit_reconnect() {
    let fake = Fake::default();
    let mut ui = directory(model(fake.clone()));
    finish(&mut ui);
    fake.0.lock().unwrap().offline = true;
    finish(&mut ui);
    let delay = timer(&mut ui);
    assert!(ui.input("reconnect", Input::Activate));
    assert!(delay.run().is_none());
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(!ui.complete(stale));
    assert!(ui.take_requests().is_empty());
    fake.0.lock().unwrap().offline = false;
    ui.set_active(true);
    finish(&mut ui);
    assert!(ui.node("reconnect").is_none());
    assert!(ui.node("results").is_some());
    let next = timer(&mut ui);
    assert_eq!(next.delay(), Some(Duration::from_secs(8)));
}
