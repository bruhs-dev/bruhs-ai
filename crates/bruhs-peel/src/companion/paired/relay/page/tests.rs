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

#[test]
fn relay_return_uses_current_foreground_address_and_needs_confirmation() {
    let (mut ui, rx) = setup(Some(OLD), Ok(()));
    let stale = press(&ui, "relay-enter-token");
    assert!(ui.input(ADDRESS, Input::Edit(NEW.into())));
    ui.dispatch(stale);
    ui.set_active(false);
    let _ = ui.input(ADDRESS, Input::Activate);
    ui.set_active(true);
    assert!(rx.try_recv().is_err());
    assert!(
        ui.input(ADDRESS, Input::Activate),
        "Return did not request relay token entry"
    );
    assert_eq!(rx.try_recv().unwrap(), "present");
    finish(&mut ui);
    assert_eq!(rx.try_recv().unwrap(), "entered");
    assert!(review(&ui).contains(NEW));
    assert!(ui.input("relay-cancel", Input::Activate));
    assert_eq!(field(&ui), NEW);
    assert!(ui.input(ADDRESS, Input::Cancel));
    assert!(ui.node("private-relay").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn relay_review_uses_the_canonical_origin_before_secure_entry() {
    let profile = Profile {
        origin: None,
        present: Arc::new(|address| {
            assert_eq!(address, NEW, "relay review used an unnormalized address");
            let save: Save = Box::new(|| panic!("unexpected save"));
            Ok(Box::new(move || Ok(Some(save))))
        }),
        clear: Arc::new(|| panic!("no saved profile")),
    };
    let mut ui = open(Arc::new(move || Ok(profile.clone())));
    finish(&mut ui);
    assert!(ui.input(ADDRESS, Input::Edit(" https://NEW.invalid:443/ ".into())));
    assert!(ui.input("relay-enter-token", Input::Activate));
    finish(&mut ui);
    let text = review(&ui);
    assert!(text.starts_with(&format!("{NEW}\n")));
    assert!(!text.contains(":443"));
    assert!(ui.input("relay-cancel", Input::Activate));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn relay_compact_entry_preserves_named_field_errors_and_reachable_actions() {
    let profile = Profile {
        origin: Some(OLD.into()),
        present: Arc::new(|_| panic!("invalid address presented a token sheet")),
        clear: Arc::new(|| panic!("unexpected removal")),
    };
    let app = Paired::new(|| panic!("unexpected lookup"))
        .with_pairing(|_| panic!("unexpected pairing"))
        .with_relay(Arc::new(move || Ok(profile.clone())));
    let mut ui = Session::with_scroll_areas(app, 320., 260.);
    assert!(ui.input("advanced", Input::Activate));
    assert!(ui.input("private-relay", Input::Activate));
    finish(&mut ui);
    let name = ui.node(ADDRESS).unwrap().control.accessibility_label();
    assert_eq!(
        name,
        Some("HTTPS relay address"),
        "relay field announced a placeholder instead of its purpose"
    );
    assert!(ui.input(ADDRESS, Input::Edit("https://bad.invalid/path".into())));
    assert!(ui.input("relay-enter-token", Input::Activate));
    let error = ui.node("relay-error").unwrap();
    assert!(matches!(&error.control,Control::Label{style:Some(style),..} if style.wrap_label));
    let form = ui
        .scroll_areas()
        .iter()
        .find(|s| Some(s.key) == error.scroll)
        .expect("scrollable relay form");
    assert!(form.content_height > form.viewport.height);
    for id in [ADDRESS, "relay-enter-token", "relay-remove"] {
        let node = ui.node(id).unwrap();
        assert_eq!(node.scroll, Some(form.key));
        assert!(node.bounds.height >= 44.);
        assert!(node.bounds.y + node.bounds.height <= form.content_height + 1.);
    }
    assert!(ui.take_requests().is_empty());
}

#[test]
fn relay_regular_tablet_keeps_the_address_next_to_the_instructions() {
    let (mut ui, rx) = setup(Some(OLD), Ok(()));
    ui.resize(834., 810.);
    let help = ui.node("relay-help").unwrap();
    let field = ui.node(ADDRESS).unwrap();
    assert!(
        help.bounds.height <= 220.,
        "The relay help pushes the address down to the keyboard"
    );
    assert!(field.bounds.y >= help.bounds.y + help.bounds.height);
    assert!(field.bounds.y - help.bounds.y - help.bounds.height <= 48.);
    assert!(field.bounds.height >= 44.);
    assert!(ui.node("relay-remove").unwrap().bounds.y < 540.);
    assert!(rx.try_recv().is_err());
}

#[test]
fn relay_address_and_actions_stay_in_place_while_correcting_an_invalid_origin() {
    for (width, height) in [(402., 480.), (834., 810.)] {
        let (mut ui, rx) = setup(Some(OLD), Ok(()));
        ui.resize(width, height);
        let frames = |ui: &Session<Paired>| {
            [ADDRESS, "relay-enter-token", "relay-remove"].map(|k| ui.node(k).unwrap().bounds)
        };
        let initial = frames(&ui);
        assert!(ui.input(ADDRESS, Input::Edit("https://bad.invalid/path".into())));
        assert!(ui.input("relay-enter-token", Input::Activate));
        let error = ui.node("relay-error").unwrap().bounds;
        assert_eq!(ui.take_focus(), Some(ADDRESS));
        assert_eq!(
            frames(&ui),
            initial,
            "Relay validation moved the focused address"
        );
        assert!(error.height > 0. && error.y + error.height <= initial[0].y);
        assert!(ui.input(ADDRESS, Input::Edit(NEW.into())));
        assert!(ui.node("relay-error").is_none());
        assert_eq!(frames(&ui), initial);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn relay_rejected_submission_announces_a_safe_correction_once() {
    let (mut ui, rx) = setup(Some(OLD), Ok(()));
    ui.take_announcements();
    assert!(ui.input(ADDRESS, Input::Edit("https://bad.invalid/path".into())));
    assert!(ui.take_announcements().is_empty());
    assert!(ui.input("relay-enter-token", Input::Activate));
    assert_eq!(
        ui.take_announcements(),
        [issue(Error::Address)],
        "The relay error was silent"
    );
    assert!(ui.input(ADDRESS, Input::Edit(NEW.into())));
    assert!(ui.take_announcements().is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn relay_validation_preserves_the_address_when_the_keyboard_leaves_little_space() {
    for (width, height) in [(402., 440.), (350., 420.), (320., 350.)] {
        let (mut ui, rx) = setup(Some(OLD), Ok(()));
        ui.resize(width, height);
        let original = ui.node(ADDRESS).unwrap().bounds;
        assert!(ui.input(ADDRESS, Input::Edit("https://bad.invalid/path".into())));
        assert!(ui.input("relay-enter-token", Input::Activate));
        let field = ui.node(ADDRESS).unwrap().bounds;
        assert!(
            (field.y - original.y).abs() <= 1.,
            "Relay validation displaced the address in the compact form at {width}x{height}"
        );
        let warning = ui.node("relay-error").unwrap().bounds;
        assert!(warning.height > 0. && warning.y + warning.height <= field.y);
        assert!(ui.node("relay-help").unwrap().bounds.height >= 44.);
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn relay_edit_explains_the_scope_once_without_repeating_the_saved_address() {
    let (mut ui, rx) = setup(Some(OLD), Ok(()));
    ui.resize(834., 810.);
    let help = |ui: &Session<Paired>| {
        let Control::Document { text, .. } = &ui.node("relay-help").unwrap().control else {
            panic!("expected selectable relay explanation")
        };
        let copy = text.text();
        assert!(
            !copy.contains(OLD),
            "Saved relay address displaced the privacy explanation"
        );
        for part in [
            "connection addresses",
            "timing",
            "all paired computers",
            "Keychain",
        ] {
            assert!(copy.contains(part), "missing disclosure about {part}");
        }
    };
    help(&ui);
    assert_eq!(field(&ui), OLD);
    assert!(ui.input(ADDRESS, Input::Edit("https://bad.invalid/path".into())));
    assert!(ui.input("relay-enter-token", Input::Activate));
    help(&ui);
    assert!(rx.try_recv().is_err());
}
