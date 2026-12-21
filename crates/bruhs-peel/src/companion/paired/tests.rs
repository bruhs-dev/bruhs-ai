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

#[test]
fn phone_link_host_selection_requires_a_fresh_desktop_choice_and_hides_task_hosts() {
    let choices = || {
        vec![
            Computer::task_host("Tasks".into(), || panic!("task connection")),
            Computer::new("Laptop".into(), || panic!("wrong computer")),
            Computer::new("Desktop".into(), || Err(Failure::Access)),
        ]
    };
    for cold in [false, true] {
        let app = Paired::new(|| panic!("unexpected lookup"))
            .with_restore(move || Ok(Launch::Choose(choices())));
        let mut ui = Session::with_scroll_areas(app, 390., 640.);
        let link = "bruhs://new?pr=demo%2Fgarden%2342";
        let ids = |ui: &Session<Paired>| {
            let Control::List { rows, .. } = &ui.node("hosts").unwrap().control else {
                unreachable!()
            };
            rows.items().iter().map(|item| item.id).collect::<Vec<_>>()
        };
        if cold {
            assert!(ui.open_url(link));
            complete_read(&mut ui);
        } else {
            complete_read(&mut ui);
            assert!(!ui.open_url("bruhs://thread/test?prompt=Keep"));
            let old = ids(&ui);
            assert!(
                ui.open_url(link),
                "linked pull request unavailable on the computer chooser"
            );
            ui.dispatch(Action::Connection(Event::Choose(old[0])));
        }
        let offered = ids(&ui);
        assert_eq!(
            offered.len(),
            2,
            "task-only host offered for a linked draft"
        );
        assert!(ui.node("choose-link-host").is_some());
        assert!(ui.node("prepare-linked-draft").is_none());
        assert!(ui.take_requests().is_empty());
        assert!(!ui.open_url(link));
        let Control::Button { action, .. } = &ui.node("dismiss-link").unwrap().control else {
            unreachable!()
        };
        let stale = action.clone();
        assert!(ui.input("dismiss-link", Input::Activate));
        assert_eq!(ids(&ui).len(), 3);
        assert!(ui.open_url(link));
        ui.dispatch(stale);
        ui.dispatch(Action::Connection(Event::Choose(offered[1])));
        assert!(ui.take_requests().is_empty());
        let selected = ids(&ui)[1];
        ui.set_active(false);
        ui.dispatch(Action::Connection(Event::Choose(selected)));
        assert!(ui.take_requests().is_empty());
        ui.set_active(true);
        assert!(ui.input("hosts", Input::Open(selected)));
        complete_read(&mut ui);
        assert!(ui.node("error").is_some());
        assert!(ui.node("link-heading").is_none());
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_link_host_foreground_activation_keeps_an_in_flight_connection_until_backgrounded() {
    for pause in [false, true] {
        let app = Paired::new(|| panic!("unexpected list")).with_restore(|| {
            Ok(Launch::Resume(Computer::new("Laptop".into(), || {
                Err(Failure::Access)
            })))
        });
        let mut ui = Session::with_scroll_areas(app, 390., 844.);
        assert!(ui.open_url("bruhs://new?prompt=New"));
        complete_read(&mut ui);
        let ready = ui.take_requests().pop().unwrap().run().unwrap();
        if pause {
            ui.set_active(false);
        }
        ui.set_active(true);
        if pause {
            assert!(!ui.complete(ready));
            assert!(ui.input("reconnect", Input::Activate));
            complete_read(&mut ui);
        } else {
            assert!(
                ui.complete(ready),
                "activation canceled an in-flight saved computer review"
            );
        }
        assert!(ui.node("error").is_some());
        assert!(ui.node("link-heading").is_none());
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_link_host_chooser_stays_bound_to_the_offer_until_a_desktop_is_selected() {
    let hosts = vec![
        Computer::task_host("Tasks".into(), || panic!("task selected")),
        Computer::new("Desktop".into(), || panic!("automatic selection")),
    ];
    let app =
        Paired::new(|| panic!("unexpected list")).with_restore(move || Ok(Launch::Choose(hosts)));
    let mut ui = Session::with_scroll_areas(app, 320., 260.);
    assert!(ui.open_url("bruhs://new?prompt=Keep"));
    complete_read(&mut ui);
    let list = ui.node("hosts").unwrap().bounds;
    let cancel = ui.node("dismiss-link").unwrap().bounds;
    assert!(list.height >= 44. && cancel.height >= 44.);
    assert!(list.y + list.height <= cancel.y && cancel.y + cancel.height <= 260.);
    ui.dispatch(Action::Connection(Event::Resume(Computer::task_host(
        "Other".into(),
        || panic!("stale task host"),
    ))));
    assert!(
        ui.node("choose-link-host").is_some(),
        "stale resume cleared the linked computer choice"
    );
    ui.dispatch(Action::Connection(Event::Connected(Arc::new(
        Catalog::new(vec![], Default::default(), |_, _| panic!("stale read")),
    ))));
    assert!(
        ui.node("choose-link-host").is_some(),
        "unselected computer replaced the chooser"
    );
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_link_host_never_forwards_thread_ids_or_prepares_a_task_only_draft() {
    for tasks_only in [false, true] {
        let mut hosts = vec![Computer::task_host("Tasks".into(), || {
            panic!("task selected")
        })];
        if !tasks_only {
            hosts.push(Computer::new("Desktop".into(), || {
                panic!("automatic selection")
            }));
        }
        let app = Paired::new(|| panic!("unexpected list"))
            .with_restore(move || Ok(Launch::Choose(hosts)));
        let mut ui = Session::with_scroll_areas(app, 390., 640.);
        assert!(ui.open_url(if tasks_only {
            "bruhs://new?prompt=Keep"
        } else {
            "bruhs://thread/test?prompt=Keep"
        }));
        complete_read(&mut ui);
        assert!(ui.node("hosts").is_some());
        assert!(ui.node("choose-link-host").is_none());
        assert!(ui.node("prepare-linked-draft").is_none());
        assert!(!ui.open_url("bruhs://thread/test?prompt=Keep"));
        if tasks_only {
            assert!(!ui.open_url("bruhs://new?prompt=Keep"));
        }
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_link_pair_offers_a_new_desktop_with_separate_pair_and_draft_review() {
    let app = Paired::new(|| {
        Ok(vec![Computer::new("Refreshed".into(), || {
            panic!("automatic selection")
        })])
    })
    .with_pairing(|source| {
        assert!(matches!(source, Source::Paste));
        Ok(Box::new(|| {
            Ok(Some(Offer::new(
                "https://desktop.invalid".into(),
                true,
                Route::Direct,
                || Ok(Computer::new("New".into(), || Err(Failure::Access))),
            )))
        }))
    })
    .with_restore(|| {
        Ok(Launch::Choose(vec![
            Computer::new("Saved".into(), || panic!("stale computer")),
            Computer::task_host("Tasks".into(), || panic!("task host")),
        ]))
    });
    let mut ui = Session::with_scroll_areas(app, 320., 260.);
    complete_read(&mut ui);
    let link = "bruhs://new?pr=demo%2Fgarden%2342";
    assert!(ui.open_url(link));
    let offer = ui
        .node("pair-link-host")
        .expect("linked chooser has no new computer action");
    let Control::Button { action, .. } = &offer.control else {
        unreachable!()
    };
    let stale = action.clone();
    let list = ui.node("hosts").unwrap().bounds;
    let cancel = ui.node("dismiss-link").unwrap().bounds;
    assert!(list.height >= 44. && offer.bounds.height >= 44. && cancel.height >= 44.);
    assert!(
        list.y + list.height <= offer.bounds.y
            && offer.bounds.y + offer.bounds.height <= cancel.y
            && cancel.y + cancel.height <= 260.
    );
    assert!(ui.input("dismiss-link", Input::Activate));
    assert!(ui.open_url(link));
    ui.dispatch(stale);
    assert!(ui.node("choose-link-host").is_some());
    ui.set_active(false);
    assert!(ui.input("pair-link-host", Input::Activate));
    assert!(ui.node("choose-link-host").is_some());
    ui.set_active(true);
    assert!(ui.input("pair-link-host", Input::Activate));
    assert!(ui.node("pairing-guide").is_some());
    assert!(ui.input("choose-another", Input::Activate));
    complete_read(&mut ui);
    assert!(ui.node("choose-link-host").is_some());
    let Control::List { rows, .. } = &ui.node("hosts").unwrap().control else {
        unreachable!()
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].label.as_ref(), "Refreshed");
    assert!(ui.input("pair-link-host", Input::Activate));
    assert!(ui.node("dismiss-link").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(!ui.open_url("bruhs://thread/test?prompt=Keep"));
    assert!(!ui.open_url("bruhs://pair?url=replacement"));
    assert!(ui.input("paste", Input::Activate));
    complete_read(&mut ui);
    let Control::Button { action, .. } = &ui.node("pair").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    assert!(ui.input("back", Input::Activate));
    assert!(ui.input("paste", Input::Activate));
    complete_read(&mut ui);
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("pair", Input::Activate));
    complete_read(&mut ui);
    complete_read(&mut ui);
    assert!(ui.node("error").is_some());
    assert!(ui.node("link-heading").is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_link_pair_retains_only_unbound_drafts_during_initial_setup() {
    for cold in [false, true] {
        let app = Paired::new(|| panic!("unexpected list"))
            .with_pairing(|_| panic!("automatic input"))
            .with_restore(|| Ok(Launch::Setup));
        let mut ui = Session::with_scroll_areas(app, 390., 844.);
        if !cold {
            complete_read(&mut ui);
            assert!(!ui.open_url("bruhs://thread/test?prompt=Keep"));
        }
        assert!(
            ui.open_url("bruhs://new?prompt=Keep"),
            "linked draft unavailable on initial setup"
        );
        if cold {
            complete_read(&mut ui);
        }
        assert!(
            ui.node("dismiss-link").is_some(),
            "initial setup discarded the linked draft"
        );
        assert!(ui.node("advanced").is_none());
        let Control::Button { action, .. } = &ui.node("paste").unwrap().control else {
            unreachable!()
        };
        let stale = action.clone();
        assert!(ui.input("dismiss-link", Input::Activate));
        ui.dispatch(stale);
        assert!(ui.node("advanced").is_some());
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn phone_link_pair_rejects_task_credentials_and_a_returned_task_host() {
    for task_offer in [false, true] {
        let app = Paired::new(|| panic!("unexpected list"))
            .with_pairing(move |source| {
                assert!(matches!(source, Source::Paste));
                Ok(Box::new(move || {
                    Ok(Some(Offer::new(
                        "https://invalid.example".into(),
                        true,
                        if task_offer {
                            Route::Tasks
                        } else {
                            Route::Direct
                        },
                        move || {
                            assert!(!task_offer, "task credentials submitted");
                            Ok(Computer::task_host("Tasks".into(), || {
                                panic!("task host opened")
                            }))
                        },
                    )))
                }))
            })
            .with_restore(|| Ok(Launch::Setup));
        let mut ui = Session::with_scroll_areas(app, 390., 844.);
        assert!(ui.open_url("bruhs://new?prompt=Keep"));
        complete_read(&mut ui);
        assert!(ui.input("paste", Input::Activate));
        complete_read(&mut ui);
        if !task_offer {
            assert!(ui.input("pair", Input::Activate));
            complete_read(&mut ui);
        }
        assert!(ui.node("problem").is_some());
        assert!(ui.node("pair").is_none());
        assert!(ui.node("prepare-linked-draft").is_none());
        assert!(ui.take_requests().is_empty());
    }
}
