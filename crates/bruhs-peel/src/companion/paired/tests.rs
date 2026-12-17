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
