use super::*;
use peel::{Control, Input, Session};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{channel, Receiver},
    },
    thread,
};

const OLD: &str = "https://old.invalid:8443";
const NEW: &str = "https://new.invalid";

fn open(read: Read) -> Session<Paired> {
    let app = Paired::new(|| panic!("unexpected computer list"))
        .with_pairing(|_| panic!("unexpected pairing sheet"))
        .with_relay(read);
    let mut ui = Session::new(app, 320., 568.);
    assert!(ui.input("advanced", Input::Activate));
    assert!(ui.input("private-relay", Input::Activate));
    assert!(ui.node("relay-loading").is_some());
    ui
}

fn finish(ui: &mut Session<Paired>) {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let request = requests.pop().unwrap();
    let reply = thread::spawn(move || request.run())
        .join()
        .unwrap()
        .unwrap();
    assert!(ui.complete(reply));
}

fn setup(
    saved: Option<&str>,
    result: Result<(), Error>,
) -> (Session<Paired>, Receiver<&'static str>) {
    let (tx, rx) = channel();
    let main = thread::current().id();
    let clear = tx.clone();
    let profile = Profile {
        origin: saved.map(str::to_owned),
        present: Arc::new(move |address| {
            assert_eq!(main, thread::current().id());
            assert_eq!(address, NEW);
            tx.send("present").unwrap();
            let record = tx.clone();
            Ok(Box::new(move || {
                assert_ne!(main, thread::current().id());
                record.send("entered").unwrap();
                let save: Save = Box::new(move || {
                    assert_ne!(main, thread::current().id());
                    record.send("saved").unwrap();
                    result
                });
                Ok(Some(save))
            }))
        }),
        clear: Arc::new(move || {
            assert_ne!(main, thread::current().id());
            clear.send("removed").unwrap();
            result
        }),
    };
    let mut ui = open(Arc::new(move || {
        assert_ne!(main, thread::current().id());
        Ok(profile.clone())
    }));
    finish(&mut ui);
    (ui, rx)
}

fn field(ui: &Session<Paired>) -> &str {
    let Control::Field { value, .. } = &ui.node(ADDRESS).unwrap().control else {
        panic!("expected origin")
    };
    value
}

fn review(ui: &Session<Paired>) -> String {
    let Control::Document { text, .. } = &ui.node("relay-review").unwrap().control else {
        panic!("expected review")
    };
    text.text()
}

fn press(ui: &Session<Paired>, name: Key) -> Action {
    let Control::Button { action, .. } = &ui.node(name).unwrap().control else {
        panic!("expected button")
    };
    action.clone()
}

#[test]
fn relay_secure_entry_only_presents_in_foreground_and_needs_explicit_save() {
    let (mut ui, rx) = setup(Some(OLD), Ok(()));
    assert_eq!(ui.take_focus(), Some(ADDRESS));
    assert_eq!(field(&ui), OLD);
    assert!(ui.input(ADDRESS, Input::Edit(format!(" {NEW} "))));
    let enter = press(&ui, "relay-enter-token");
    ui.set_active(false);
    ui.dispatch(enter.clone());
    assert!(rx.try_recv().is_err());
    ui.set_active(true);
    assert!(ui.input("relay-enter-token", Input::Activate));
    ui.dispatch(enter);
    assert_eq!(rx.try_recv().unwrap(), "present");
    assert!(rx.try_recv().is_err());
    finish(&mut ui);
    assert_eq!(rx.try_recv().unwrap(), "entered");
    assert!(rx.try_recv().is_err());
    let body = review(&ui);
    assert!(body.contains(NEW) && body.contains("timing") && body.contains("Keychain"));
    assert_eq!(ui.take_focus(), Some("relay-cancel"));
    assert!(ui.node(ADDRESS).is_none());
    let save = press(&ui, "relay-save");
    let cancel = press(&ui, "relay-cancel");
    ui.dispatch(save.clone());
    ui.dispatch(save);
    ui.dispatch(cancel);
    ui.dispatch(Action::Connection(Event::Disconnect));
    assert!(ui.node("relay-busy").is_some());
    ui.set_active(false);
    finish(&mut ui);
    ui.set_active(true);
    assert!(ui.node("private-relay").is_some());
    assert_eq!(ui.take_focus(), Some("private-relay"));
    assert_eq!(rx.try_recv().unwrap(), "saved");
    assert!(rx.try_recv().is_err());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn relay_clear_reviews_saved_origin_and_ignores_a_cancelled_confirmation() {
    let (mut ui, rx) = setup(Some(OLD), Ok(()));
    assert!(ui.input(ADDRESS, Input::Edit(NEW.into())));
    assert!(ui.input("relay-remove", Input::Activate));
    let body = review(&ui);
    assert!(body.contains(OLD) && !body.contains(NEW));
    let stale = press(&ui, "relay-confirm-remove");
    assert!(ui.input("relay-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("relay-remove"));
    assert!(ui.input("relay-remove", Input::Activate));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("relay-confirm-remove", Input::Activate));
    finish(&mut ui);
    assert_eq!(rx.try_recv().unwrap(), "removed");
    assert!(ui.node("private-relay").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn relay_cancellation_and_backgrounding_invalidate_pending_entry_and_review() {
    for background in [true, false] {
        let (mut ui, rx) = setup(None, Ok(()));
        assert!(ui.node("relay-remove").is_none());
        assert!(ui.input(ADDRESS, Input::Edit(NEW.into())));
        assert!(ui.input("relay-enter-token", Input::Activate));
        let request = ui.take_requests().pop().unwrap();
        let late = thread::spawn(move || request.run())
            .join()
            .unwrap()
            .unwrap();
        let cancel = |ui: &mut Session<Paired>| {
            if background {
                ui.set_active(false);
                ui.set_active(true);
            } else {
                assert!(ui.input("relay-cancel", Input::Activate));
            }
        };
        cancel(&mut ui);
        assert!(!ui.complete(late));
        assert_eq!(field(&ui), NEW);
        assert!(ui.input("relay-enter-token", Input::Activate));
        finish(&mut ui);
        let stale = press(&ui, "relay-save");
        cancel(&mut ui);
        assert!(ui.input("relay-enter-token", Input::Activate));
        finish(&mut ui);
        ui.dispatch(stale);
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("relay-cancel", Input::Activate));
        assert!(ui.input("relay-back", Input::Activate));
        assert!(ui.node("private-relay").is_some());
        assert!(rx
            .try_iter()
            .all(|entry| matches!(entry, "present" | "entered")));
    }
}

#[test]
fn relay_read_failures_never_offer_overwrite_and_late_reads_after_back_are_ignored() {
    let reads = AtomicUsize::new(0);
    let mut ui = open(Arc::new(move || {
        if reads.fetch_add(1, Ordering::Relaxed) == 0 {
            return Err(Error::Storage);
        }
        Ok(Profile {
            origin: Some("https://user:secret@host.invalid/".into()),
            present: Arc::new(|_| panic!("unverified origin")),
            clear: Arc::new(|| panic!("unsafe removal")),
        })
    }));
    for _ in 0..2 {
        finish(&mut ui);
        assert!(ui.node("relay-error").is_some());
        assert!(ui.node(ADDRESS).is_none());
        assert!(!ui.input("relay-remove", Input::Activate));
        assert!(!ui.input("relay-enter-token", Input::Activate));
        assert!(ui.input("relay-retry", Input::Activate));
    }
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("relay-back", Input::Activate));
    assert!(ui.input("private-relay", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("relay-loading").is_some());
}

#[test]
fn relay_invalid_origins_and_secure_entry_errors_never_enable_a_write() {
    let index = AtomicUsize::new(0);
    let profile = Profile {
        origin: None,
        present: Arc::new(move |address| {
            assert_eq!(address, NEW);
            match index.fetch_add(1, Ordering::Relaxed) {
                0 => Err(Error::Unavailable),
                1 => Ok(Box::new(|| Err(Error::Token))),
                _ => Ok(Box::new(|| Ok(None))),
            }
        }),
        clear: Arc::new(|| panic!("not configured")),
    };
    let mut ui = open(Arc::new(move || Ok(profile.clone())));
    finish(&mut ui);
    for value in [
        "http://relay.invalid",
        "https://relay.invalid/path",
        "https://user:key@relay.invalid",
        "https://relay.invalid/?token=private",
    ] {
        assert!(ui.input(ADDRESS, Input::Edit(value.into())));
        ui.input("relay-enter-token", Input::Activate);
        assert!(ui.node("relay-error").is_some());
        assert!(ui.take_requests().is_empty());
    }
    assert!(ui.input(ADDRESS, Input::Edit(NEW.into())));
    assert!(ui.input("relay-enter-token", Input::Activate));
    assert!(ui.node("relay-error").is_some());
    assert!(ui.input("relay-enter-token", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("relay-error").is_some());
    assert!(ui.input("relay-enter-token", Input::Activate));
    finish(&mut ui);
    assert_eq!(field(&ui), NEW);
    assert!(ui.node("relay-error").is_none());
    assert!(ui.node("relay-save").is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn relay_changed_profile_blocks_replay_until_fresh_read() {
    let (mut ui, rx) = setup(Some(OLD), Err(Error::Changed));
    assert!(ui.input("relay-remove", Input::Activate));
    let action = press(&ui, "relay-confirm-remove");
    ui.dispatch(action.clone());
    finish(&mut ui);
    assert!(ui
        .node("relay-error")
        .unwrap()
        .control
        .name()
        .contains("changed"));
    ui.dispatch(action);
    assert!(ui.take_requests().is_empty());
    assert_eq!(rx.try_recv().unwrap(), "removed");
    assert!(ui.node("relay-remove").is_none());
    assert!(ui.input("relay-retry", Input::Activate));
    finish(&mut ui);
    assert_eq!(field(&ui), OLD);
    assert!(rx.try_recv().is_err());
}
