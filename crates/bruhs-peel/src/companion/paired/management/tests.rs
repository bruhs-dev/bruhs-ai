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

#[test]
fn selection_redacts_untrusted_names_and_distinguishes_duplicate_computers() {
    let (mut ui, rx) = open(Ok(()));
    assert!(ui.input("manage-back", Input::Activate));
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("hosts").unwrap().control else {
        unreachable!()
    };
    let choices = rows.items();
    assert_eq!(
        choices[3].label.as_ref(),
        "Saved connection",
        "host chooser exposed an untrusted name"
    );
    assert_eq!(choices[3].detail.as_deref(), Some("Address unavailable"));
    assert_eq!(
        choices[1].detail.as_deref(),
        Some("https://studio.invalid:1234")
    );
    assert_eq!(choices[2].detail.as_deref(), Some("https://tasks.invalid"));
    assert!(ui.take_requests().is_empty());
    assert!(rx.try_recv().is_err());

    let duplicate = Paired::new(|| {
        Ok(["https://first.invalid", "https://second.invalid"]
            .map(|origin| {
                Computer::new("Studio".into(), || panic!("no selection")).with_removal(
                    origin.into(),
                    true,
                    |_| panic!("no removal"),
                )
            })
            .to_vec())
    });
    let mut ui = Session::new(duplicate, 320., 260.);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("hosts").unwrap().control else {
        unreachable!()
    };
    assert_eq!(rows.items()[0].label, rows.items()[1].label);
    assert_ne!(rows.items()[0].detail, rows.items()[1].detail);
}

#[test]
fn selection_discards_a_stale_row_after_the_saved_list_refreshes() {
    let sequence = Arc::new(AtomicU64::new(0));
    let pair = Paired::new(move || {
        let name = if sequence.fetch_add(1, Ordering::Relaxed) == 0 {
            "Old"
        } else {
            "Replacement"
        };
        Ok(vec![Computer::new(name.into(), || {
            Err(Failure::Unavailable)
        })])
    });
    let mut ui = Session::new(pair, 320., 260.);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    let first = |ui: &Session<Paired>| {
        let Control::List { rows, .. } = &ui.node("hosts").unwrap().control else {
            unreachable!()
        };
        rows.items()[0].id
    };
    let id = first(&ui);
    assert!(ui.input("disconnect", Input::Activate));
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    ui.dispatch(Action::Connection(Event::Choose(id)));
    assert!(
        ui.node("hosts").is_some(),
        "stale selection opened a replacement computer"
    );
    assert!(ui.take_requests().is_empty());
    let new = first(&ui);
    assert!(ui.input("hosts", Input::Open(new)));
    assert_eq!(ui.take_requests().len(), 1);
}

#[test]
fn selection_fits_compact_windows_and_ignores_background_activation() {
    struct Selector(Paired);
    impl App for Selector {
        type Action = Action;
        fn view_for(&self, bounds: peel::Rect) -> View<Action> {
            let Screen::Choose(hosts, rows) = &self.0.screen else {
                panic!("unexpected navigation")
            };
            self.0.chooser(hosts, rows, bounds)
        }
        fn view(&self) -> View<Action> {
            self.view_for(peel::Rect {
                width: 320.,
                height: 220.,
                ..Default::default()
            })
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {
            unreachable!()
        }
    }
    let (mut paired, rx) = open(Ok(()));
    paired.dispatch(Action::Connection(Event::List));
    finish(&mut paired);
    let Control::List { rows, .. } = &paired.node("hosts").unwrap().control else {
        unreachable!()
    };
    let id = rows.items()[0].id;
    paired.set_active(false);
    paired.dispatch(Action::Connection(Event::Choose(id)));
    assert!(paired.take_requests().is_empty());
    assert!(rx.try_recv().is_err());

    let mut paired =
        Paired::new(|| panic!("unexpected read")).with_pairing(|_| panic!("unexpected pairing"));
    let hosts = vec![
        Computer::task_host("Lab".into(), || panic!("unexpected login")).with_removal(
            "https://test.invalid".into(),
            true,
            |_| panic!("unexpected removal"),
        ),
    ];
    let rows = Rows::new([hosts[0].item(0)]).unwrap();
    assert_eq!(rows.items()[0].leading.as_deref(), Some("Task host"));
    let hosts = Arc::new(hosts);
    let management = Page::new(&hosts);
    assert!(!management.targets[0].revoke);
    paired.screen = Screen::Choose(hosts, rows);
    let mut ui = Session::new(Selector(paired), 320., 220.);
    for (width, height) in [(320., 220.), (844., 226.), (390., 844.), (660., 420.)] {
        ui.resize(width, height);
        let mut bottom = 0.;
        for key in ["connections", "hosts", "disconnect", "manage-connections"] {
            let b = ui.node(key).unwrap().bounds;
            assert!(
                b.height >= 44. && b.width >= 44. && b.y >= bottom,
                "{key} {b:?}"
            );
            assert!(
                b.x + b.width <= width && b.y + b.height <= height,
                "{key} {b:?}"
            );
            bottom = b.y + b.height;
        }
    }
}

#[test]
fn sharing_reviews_only_the_connected_pairing_and_expires_stale_confirmations() {
    use crate::companion::pages::{Connection, Event as PageEvent, Tab};
    use bruhs_models::{
        mobile::{MobileDevice, MobileScope},
        Uuid,
    };

    struct Phone(Paired);
    impl App for Phone {
        type Action = Action;
        fn view_for(&self, bounds: peel::Rect) -> View<Action> {
            if let Screen::Open(inbox) = &self.0.screen {
                inbox.settings_page(bounds)
            } else {
                self.0.view_for(bounds)
            }
        }
        fn view(&self) -> View<Action> {
            self.0.view()
        }
        fn update(&mut self, event: Action, cx: &mut Context<Action>) {
            self.0.update(event, cx);
        }
        fn activation_changed(&mut self, active: bool, cx: &mut Context<Action>) {
            self.0.activation_changed(active, cx);
        }
    }
    let make = |expired: bool| {
        let (tx, rx) = channel();
        let app = Paired::new(move || {
            let host = |id: u128, address: &str| {
                let sender = tx.clone();
                Computer::new("Test".into(), move || {
                    let conn = Connection {
                        host: "Test".into(),
                        terminal: None,
                        device: MobileDevice {
                            id: Uuid::from_u128(id),
                            name: "Test phone".into(),
                            scopes: [MobileScope::Read].into(),
                            expires_at_ms: if expired { 0 } else { i64::MAX },
                            last_seen_ms: None,
                            revoked: false,
                        },
                        answer_files: None,
                        open_web: None,
                        device_inputs: None,
                        model: None,
                        save_model: None,
                        save_pin: None,
                        appearance: None,
                        save_appearance: None,
                        drafts: None,
                        saved: None,
                        submit: None,
                        read: Arc::new(|_| panic!("unexpected read")),
                    };
                    Ok(Catalog::new(vec![], Default::default(), |_, _| {
                        panic!("unexpected transcript")
                    })
                    .with_connection(conn))
                })
                .with_removal(address.into(), true, move |kind| {
                    sender.send((id, kind)).unwrap();
                    Ok(())
                })
            };
            Ok(vec![
                host(1, "https://one.invalid"),
                host(2, "https://two.invalid"),
            ])
        });
        let mut ui = Session::with_scroll_areas(Phone(app), 320., 240.);
        assert!(ui.input("computers", Input::Activate));
        for phase in 0..2 {
            let done = ui.take_requests().pop().unwrap().run().unwrap();
            assert!(ui.complete(done));
            if phase == 0 {
                assert!(ui.input("hosts", Input::Open(1)));
            }
        }
        ui.dispatch(Action::Page(PageEvent::Switch(Tab::Settings)));
        assert!(ui.input("sharing", Input::Activate));
        (ui, rx)
    };
    let (mut ui, rx) = make(false);
    assert_eq!(
        ui.node("host-origin").unwrap().control.name(),
        "https://two.invalid"
    );
    assert!(
        ui.input("revoke-pairing", Input::Activate),
        "sharing omitted the current pairing review"
    );
    assert_eq!(ui.take_focus(), Some("cancel-remove"));
    let stale = |ui: &Session<Phone>| {
        let Control::Button { action, .. } = &ui.node("confirm-remove").unwrap().control else {
            unreachable!()
        };
        action.clone()
    };
    let old = stale(&ui);
    assert!(ui.input("cancel-remove", Input::Activate));
    assert!(ui.input("forget-connection", Input::Activate));
    ui.dispatch(old);
    let bg = stale(&ui);
    ui.set_active(false);
    ui.dispatch(bg.clone());
    ui.set_active(true);
    assert!(ui.node("confirm-remove").is_none());
    assert!(ui.input("forget-connection", Input::Activate));
    ui.dispatch(bg);
    let prior = stale(&ui);
    assert!(ui.input("back", Input::Activate));
    assert!(ui.input("sharing", Input::Activate));
    assert!(ui.input("revoke-pairing", Input::Activate));
    ui.dispatch(prior);
    assert!(ui.take_requests().is_empty());
    assert!(rx.try_recv().is_err());
    let confirm = stale(&ui);
    ui.dispatch(confirm.clone());
    ui.dispatch(confirm);
    assert!(ui.node("removing").is_some());
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
    assert_eq!(rx.try_recv().unwrap(), (2, Removal::Revoke));
    assert!(rx.try_recv().is_err());
    assert!(ui.node("loading").is_some());
    let (mut expired, rx) = make(true);
    assert!(expired.node("revoke-pairing").is_none());
    assert!(expired.input("forget-connection", Input::Activate));
    assert!(expired.input("cancel-remove", Input::Activate));
    assert!(expired.take_requests().is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn saved_task_and_desktop_origins_reject_non_port_suffixes() {
    for invalid in [
        "https://test.invalid:private",
        "https://test.invalid:65536",
        "https://[::1",
        "https://name:password@tasks.invalid",
    ] {
        let host = Computer::task_host(invalid.into(), || panic!("unexpected connection"))
            .with_origin(invalid);
        let item = host.item(0);
        assert_eq!(
            item.label.as_ref(),
            "Saved connection",
            "malformed task origin exposed as a display name"
        );
        assert!(item.detail.is_none());
        let desktop = Computer::new("Test".into(), || panic!("unexpected connection"))
            .with_removal(invalid.into(), true, |_| panic!("unexpected removal"));
        assert_eq!(
            desktop.item(1).detail.as_deref(),
            Some("Address unavailable")
        );
        assert!(!desktop.manage.as_ref().unwrap().revoke);
    }
    for valid in [
        "https://test.invalid:7411",
        "https://[::1]:7411",
        "http://127.0.0.1:4000",
    ] {
        let task = Computer::task_host("Tasks".into(), || panic!("unexpected connection"))
            .with_removal(valid.into(), true, |_| panic!("unexpected removal"))
            .with_origin("https://other.invalid");
        assert_eq!(task.item(2).detail.as_deref(), Some(valid));
        assert!(!task.manage.as_ref().unwrap().revoke);
    }
}
