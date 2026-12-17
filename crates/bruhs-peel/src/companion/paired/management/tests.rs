use super::*;
use peel::{Control, Input, Session};
use std::sync::mpsc::{channel, Receiver};

type Log = Receiver<(&'static str, Removal)>;

fn open(result: Result<(), Failure>) -> (Session<Paired>, Log) {
    let (tx, rx) = channel();
    let paired = Paired::new(move || {
        let host = |name: &'static str, origin: &str, can_revoke| {
            let record = tx.clone();
            Computer::new(name.into(), || panic!("management connected"))
                .on_select(|| panic!("management changed the startup host"))
                .with_removal(origin.to_owned(), can_revoke, move |kind| {
                    record.send((name, kind)).unwrap();
                    result
                })
        };
        Ok(vec![
            Computer::new("Unmanaged".into(), || panic!("no connection")),
            host("Studio", "https://studio.invalid:1234", true),
            host("Tasks", "https://tasks.invalid", false),
            host(
                "Secret?token=redacted",
                "https://user:password@bad.invalid/#secret",
                true,
            ),
        ])
    });
    let mut ui = Session::new(paired, 320., 568.);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("manage-connections", Input::Activate));
    assert_eq!(ui.take_focus(), Some("managed-hosts"));
    (ui, rx)
}

fn finish(ui: &mut Session<Paired>) {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
}

fn rows(ui: &Session<Paired>) -> &[Item] {
    let Control::List { rows, .. } = &ui.node("managed-hosts").unwrap().control else {
        panic!("expected saved connections")
    };
    rows.items()
}

fn choose(ui: &mut Session<Paired>, index: usize) {
    let id = rows(ui)[index].id;
    assert!(ui.input("managed-hosts", Input::Open(id)));
    assert_eq!(ui.take_focus(), Some("manage-back"));
}

fn button_action(ui: &Session<Paired>, key: Key) -> Action {
    let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
        panic!("expected button")
    };
    action.clone()
}

fn details(ui: &Session<Paired>) -> String {
    let Control::Document { text, .. } = &ui.node("managed-target").unwrap().control else {
        panic!("expected target")
    };
    assert!(text.starts_at_top());
    text.text()
}

#[test]
fn management_displays_only_manageable_hosts_and_protects_credentials() {
    let (mut ui, rx) = open(Ok(()));
    let hosts = rows(&ui);
    assert_eq!(hosts.len(), 3);
    assert_eq!(hosts[0].label.as_ref(), "Studio");
    assert_eq!(hosts[1].detail.as_deref(), Some("https://tasks.invalid"));
    assert_eq!(hosts[2].label.as_ref(), "Saved connection");
    assert_eq!(hosts[2].detail.as_deref(), Some("Address unavailable"));
    choose(&mut ui, 2);
    assert!(ui.node("revoke-pairing").is_none());
    assert_eq!(details(&ui), "Saved connection\nAddress unavailable");
    assert!(ui.input("manage-back", Input::Activate));
    choose(&mut ui, 1);
    assert!(ui.node("revoke-pairing").is_none());
    assert!(ui.input("forget-connection", Input::Activate));
    assert_eq!(ui.take_focus(), Some("cancel-remove"));
    let detail = details(&ui);
    for text in [
        "Tasks",
        "https://tasks.invalid",
        "drafts",
        "queued work",
        "won’t change",
    ] {
        assert!(detail.contains(text), "{text}");
    }
    assert!(ui.input("cancel-remove", Input::Activate));
    assert_eq!(ui.take_focus(), Some("forget-connection"));
    assert!(ui.input("manage-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some("managed-hosts"));
    assert!(ui.take_requests().is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn management_review_cannot_cross_cancel_target_or_refresh() {
    let (mut ui, rx) = open(Ok(()));
    let old = rows(&ui)[0].id;
    choose(&mut ui, 0);
    let stale_review = button_action(&ui, "revoke-pairing");
    ui.dispatch(stale_review.clone());
    let confirm = button_action(&ui, "confirm-remove");
    assert!(ui.input("cancel-remove", Input::Activate));
    ui.dispatch(stale_review);
    assert!(ui.node("confirm-remove").is_none());
    assert!(ui.input("revoke-pairing", Input::Activate));
    ui.dispatch(confirm.clone());
    assert!(ui.input("cancel-remove", Input::Activate));
    assert!(ui.input("manage-back", Input::Activate));
    assert!(ui.input("manage-back", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("manage-connections", Input::Activate));
    ui.dispatch(action(Message::Select(old)));
    choose(&mut ui, 1);
    assert!(ui.input("forget-connection", Input::Activate));
    ui.dispatch(confirm);
    assert!(ui.take_requests().is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn management_submits_only_once_in_foreground_and_refreshes_after_success() {
    for (choice, kind, index, name) in [
        ("forget-connection", Removal::Forget, 1, "Tasks"),
        ("revoke-pairing", Removal::Revoke, 0, "Studio"),
    ] {
        let (mut ui, rx) = open(Ok(()));
        choose(&mut ui, index);
        assert!(ui.input(choice, Input::Activate));
        if kind == Removal::Revoke {
            let text = details(&ui);
            for part in [
                "Studio",
                "https://studio.invalid:1234",
                "drafts",
                "queued work",
                "pair again",
            ] {
                assert!(text.contains(part));
            }
        }
        let confirm = button_action(&ui, "confirm-remove");
        ui.set_active(false);
        ui.dispatch(confirm.clone());
        assert!(ui.take_requests().is_empty());
        ui.set_active(true);
        assert!(ui.input("confirm-remove", Input::Activate));
        ui.dispatch(confirm);
        ui.dispatch(Action::Connection(Event::Disconnect));
        ui.dispatch(Action::Connection(Event::List));
        ui.dispatch(action(Message::Finished(Arc::new(()), Ok(()))));
        assert!(ui.node("removing").is_some());
        assert!(!ui.input("cancel-remove", Input::Activate));
        ui.set_active(false);
        finish(&mut ui);
        assert_eq!(rx.try_recv().unwrap(), (name, kind));
        assert!(ui.node("loading").is_some());
        ui.set_active(true);
        finish(&mut ui);
        assert!(ui.node("hosts").is_some());
        assert!(ui.take_requests().is_empty());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn management_uncertain_delivery_requires_a_new_list_and_review() {
    for (choice, reason, warning) in [
        ("forget-connection", Failure::Storage, "Unlock this phone"),
        ("forget-connection", Failure::Access, "changed"),
        (
            "revoke-pairing",
            Failure::Unavailable,
            "Check paired devices",
        ),
        ("revoke-pairing", Failure::Storage, "Check paired devices"),
    ] {
        let (mut ui, rx) = open(Err(reason));
        choose(&mut ui, 0);
        assert!(ui.input(choice, Input::Activate));
        let confirm = button_action(&ui, "confirm-remove");
        ui.dispatch(confirm.clone());
        finish(&mut ui);
        assert!(rx.try_recv().is_ok());
        assert_eq!(ui.take_focus(), Some("manage-back"));
        assert!(ui
            .node("removal-error")
            .unwrap()
            .control
            .name()
            .contains(warning));
        ui.dispatch(confirm);
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("manage-back", Input::Activate));
        finish(&mut ui);
        assert!(ui.node("hosts").is_some());
        assert!(rx.try_recv().is_err());
    }
}
