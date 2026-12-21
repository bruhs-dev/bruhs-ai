use super::*;
use crate::companion::pages::Tab;
use peel::{Control, Input, Session};

impl Paired {
    pub(in crate::companion) fn with_test_inbox(inbox: Inbox) -> Self {
        let mut model = warm();
        model.screen = Screen::Open(Box::new(inbox));
        model
    }
}

fn warm() -> Paired {
    let mut app = Paired::new(|| panic!("unexpected list")).with_pairing_links(|_| {
        Ok(Offer::new(
            "https://desktop.invalid".into(),
            true,
            Route::Direct,
            || {
                Ok(Computer::new("Desktop".into(), || {
                    panic!("automatic connection")
                }))
            },
        ))
    });
    let mut inbox = Inbox::new(vec![], BTreeSet::new()).unwrap();
    inbox.pages.tab = Tab::Create;
    inbox.pages.draft.text = "Keep my draft".into();
    app.screen = Screen::Open(Box::new(inbox));
    app
}

fn assert_draft(ui: &Session<Paired>) {
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!("missing draft")
    };
    assert_eq!(value, "Keep my draft");
}

#[test]
fn warm_link_keeps_the_draft_and_binds_confirmation_to_the_visible_offer() {
    let mut ui = Session::new(warm(), 390., 844.);
    assert_draft(&ui);
    assert!(ui.open_url("bruhs://pair?url=first"));
    let Control::Button { action, .. } = &ui.node("pair").unwrap().control else {
        panic!("missing confirm")
    };
    let stale = action.clone();
    assert!(ui.input("back", Input::Activate));
    assert_draft(&ui);
    assert!(ui.open_url("bruhs://pair?url=second"));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("pair", Input::Activate));
    assert!(!ui.input("back", Input::Activate));
    let ready = ui.take_requests().pop().unwrap().run().unwrap();
    ui.dispatch(Action::Connection(Event::Disconnect));
    assert!(ui.complete(ready));
    assert!(ui.node("pair-saved").is_some());
    assert!(ui.input("back", Input::Activate));
    assert_draft(&ui);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn a_link_cannot_interrupt_an_upload_or_an_existing_pairing_review() {
    let mut app = warm();
    let Screen::Open(inbox) = &mut app.screen else {
        unreachable!()
    };
    inbox.commands.file = Some(1);
    let mut ui = Session::new(app, 390., 844.);
    assert!(!ui.open_url("bruhs://pair?url=busy"));
    assert_draft(&ui);
    let mut app = warm();
    app.screen = Screen::Setup(setup::Page::Reading);
    assert!(app.open_url("bruhs://pair?url=busy").is_none());
    app.screen = Screen::Setup(setup::Page::Pairing);
    assert!(app.open_url("bruhs://pair?url=busy").is_none());
}

#[test]
fn saved_desktop_reconnect_uses_the_selected_computer_once_without_remembering_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let selection = Arc::new(AtomicUsize::new(0));
    let attempts = Arc::new(AtomicUsize::new(0));
    let writes = selection.clone();
    let calls = attempts.clone();
    let computer = Computer::new("Laptop".into(), move || {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(Failure::Unavailable);
        }
        Ok(Catalog::new(
            vec![],
            Default::default(),
            |_, _| unreachable!(),
        ))
    })
    .on_select(move || {
        writes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    let app = Paired::new(|| panic!("unexpected list"))
        .with_restore(move || Ok(Launch::Choose(vec![computer])));
    let mut ui = Session::with_scroll_areas(app, 320., 320.);
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.input("hosts", Input::Open(0)));
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(
        ui.node("reconnect").is_some(),
        "offline saved computer has no reconnect action"
    );
    let Control::Button { action, .. } = &ui.node("reconnect").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    assert!(ui.node("reconnect").unwrap().bounds.height >= 44.);
    assert!(ui.input("reconnect", Input::Activate));
    ui.dispatch(stale.clone());
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let result = requests.pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
    assert!(ui.node("directory").is_some());
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert_eq!(selection.load(Ordering::SeqCst), 1);
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

fn complete_read(ui: &mut Session<Paired>) {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let result = requests.pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
}

fn resumed(host: Computer) -> Session<Paired> {
    let mut ui = Session::with_scroll_areas(
        Paired::new(|| panic!("unexpected list")).with_restore(move || Ok(Launch::Resume(host))),
        390.,
        844.,
    );
    complete_read(&mut ui);
    complete_read(&mut ui);
    ui
}

#[test]
fn reconnect_cancel_and_background_ignore_a_late_catalog() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for cancel in [true, false] {
        let attempted = AtomicBool::new(false);
        let host = Computer::new("Studio".into(), move || {
            if !attempted.swap(true, Ordering::SeqCst) {
                return Err(Failure::Unavailable);
            }
            Ok(Catalog::new(
                vec![],
                Default::default(),
                |_, _| unreachable!(),
            ))
        })
        .on_select(|| panic!("restore must not change the startup selection"));
        let mut ui = resumed(host);
        assert!(ui.input("reconnect", Input::Activate));
        let late = ui.take_requests().pop().unwrap().run().unwrap();
        if cancel {
            assert!(ui.input("disconnect", Input::Activate));
            assert!(ui.node("reconnect").is_none());
        } else {
            ui.set_active(false);
            assert!(!ui.input("reconnect", Input::Activate));
            ui.set_active(true);
        }
        assert!(!ui.complete(late));
        assert!(ui.node("directory").is_none());
        assert!(ui.take_requests().is_empty());
        if !cancel {
            assert!(ui.input("reconnect", Input::Activate));
            complete_read(&mut ui);
            assert!(ui.node("directory").is_some());
        }
    }
}

#[test]
fn reconnect_never_uses_the_previous_computer_or_repeats_a_failed_read_implicitly() {
    let first = Computer::new("Studio".into(), || Err(Failure::Unavailable));
    let second = Computer::new("Studio".into(), || Err(Failure::Unavailable));
    let mut ui = Session::new(
        Paired::new(move || Ok(vec![second.clone()]))
            .with_restore(move || Ok(Launch::Resume(first))),
        390.,
        844.,
    );
    complete_read(&mut ui);
    complete_read(&mut ui);
    let Control::Button { action, .. } = &ui.node("reconnect").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    assert!(ui.input("computers", Input::Activate));
    complete_read(&mut ui);
    assert!(ui.input("hosts", Input::Open(0)));
    complete_read(&mut ui);
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("reconnect", Input::Activate));
    complete_read(&mut ui);
    let mut timers = ui.take_requests();
    assert_eq!(timers.len(), 1);
    let delay = timers.pop().unwrap();
    assert!(delay
        .delay()
        .is_some_and(|d| d <= std::time::Duration::from_secs(1)));
    assert!(!ui.input("reconnect", Input::Activate));
    assert!(ui.complete(delay.run().unwrap()));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("reconnect", Input::Activate));
    assert_eq!(ui.take_requests().len(), 1);
}

#[test]
fn reconnect_is_unavailable_for_denial_storage_and_task_hosts() {
    for host in [
        Computer::new("Desktop".into(), || Err(Failure::Access)),
        Computer::new("Desktop".into(), || Err(Failure::Storage)),
        Computer::task_host("Tasks".into(), || Err(Failure::Unavailable)),
    ] {
        let mut ui = resumed(host);
        assert!(ui.node("error").is_some());
        assert!(ui.node("reconnect").is_none());
        assert!(ui.take_requests().is_empty());
    }
}
