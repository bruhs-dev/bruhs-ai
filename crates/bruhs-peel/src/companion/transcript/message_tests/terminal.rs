use super::*;
use crate::companion::{
    commands::{Outcome, Submit},
    pages::terminal::Feed,
    paired::{self, Failure, Paired},
};
use bruhs_models::mobile::{MobileAction, TerminalInput};
use std::{sync::mpsc, task::Poll};

const FIRST: Uuid = Uuid::from_u128(11);
const SECOND: Uuid = Uuid::from_u128(13);

#[derive(Clone, Copy)]
enum Frame {
    Screen(Uuid),
    Observer,
    Empty,
    Lost,
}

struct Script {
    frames: std::vec::IntoIter<Frame>,
    session: Option<Uuid>,
}

impl Feed for Script {
    fn session(&self) -> Option<Uuid> {
        self.session
    }

    fn poll_frame(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> Poll<Result<Option<String>, Failure>> {
        match self.frames.next() {
            Some(Frame::Screen(session)) => self.session = Some(session),
            Some(Frame::Observer) => self.session = None,
            Some(Frame::Empty) => return Poll::Ready(Ok(None)),
            Some(Frame::Lost) => return Poll::Ready(Err(Failure::Unavailable)),
            None => return Poll::Pending,
        }
        Poll::Ready(Ok(Some("synthetic output".into())))
    }
}

fn model(frames: Vec<Frame>, submit: Submit) -> Inbox {
    let mut model = inbox(false, "thread draft");
    let c = model.pages.connection.as_mut().unwrap();
    c.device
        .scopes
        .extend([MobileScope::Terminal, MobileScope::TerminalInput]);
    c.terminal = Some(Arc::new(move || {
        Box::new(Script {
            frames: frames.clone().into_iter(),
            session: None,
        })
    }));
    c.submit = Some(submit);
    c.drafts.as_mut().unwrap().save =
        Arc::new(|_, _| panic!("transient input reached the draft store"));
    model
}

fn open(model: Inbox) -> Session<Paired> {
    let mut ui = Session::new(Paired::with_test_inbox(model), 320., 568.);
    assert!(ui.input("view-terminal", Input::Activate));
    assert!(ui.node("terminal-input").is_none());
    ui.poll_local(|| {});
    ui
}

fn button_action(ui: &Session<Paired>, key: Key) -> Action {
    let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
        panic!("missing button")
    };
    action.clone()
}

fn draft(ui: &Session<Paired>) -> (&str, u64) {
    let Control::Editor {
        value, document_id, ..
    } = &ui.node("terminal-input").unwrap().control
    else {
        panic!("expected editor")
    };
    (value, *document_id)
}

fn finish(ui: &mut Session<Paired>) {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
}

#[test]
fn terminal_explicit_keys_send_once_no_automatic_enter_or_saved_text() {
    let (tx, rx) = mpsc::channel();
    let mut ui = open(model(
        vec![Frame::Screen(FIRST)],
        Arc::new(move |action| {
            tx.send(action).unwrap();
            Ok(Outcome::Accepted)
        }),
    ));
    let text = "🍊".repeat(1024);
    for invalid in [
        String::new(),
        "bad\nline".into(),
        "tab\t".into(),
        "esc\u{1b}".into(),
        format!("{text}x"),
    ] {
        ui.input("terminal-input", Input::Edit(invalid.clone()));
        assert!(ui.input("terminal-send", Input::Activate));
        assert!(ui
            .node("terminal-notice")
            .unwrap()
            .control
            .name()
            .contains("4096"));
        assert_eq!(draft(&ui).0, invalid);
        assert!(ui.take_requests().is_empty());
    }
    assert!(ui.input("terminal-input", Input::Edit(text.clone())));
    assert!(!ui.input("terminal-input", Input::Activate));
    assert!(ui.take_requests().is_empty());
    for (key, input) in [
        ("terminal-send", TerminalInput::Text(text)),
        ("terminal-enter", TerminalInput::Enter),
        ("terminal-backspace", TerminalInput::Backspace),
        ("terminal-tab", TerminalInput::Tab),
        ("terminal-escape", TerminalInput::Escape),
        ("terminal-interrupt", TerminalInput::Interrupt),
        ("terminal-left", TerminalInput::Left),
        ("terminal-up", TerminalInput::Up),
        ("terminal-down", TerminalInput::Down),
        ("terminal-right", TerminalInput::Right),
    ] {
        let old = button_action(&ui, key);
        let bounds = ui.node(key).unwrap().bounds;
        assert!(bounds.width >= 44. && bounds.height >= 44.);
        assert!(ui.input(key, Input::Activate));
        assert!(ui.node("terminal-input").is_none());
        assert!(!ui.input("terminal-enter", Input::Activate));
        ui.dispatch(old.clone());
        finish(&mut ui);
        assert_eq!(
            rx.try_recv().unwrap(),
            MobileAction::TerminalInput {
                session: FIRST,
                input
            }
        );
        assert!(rx.try_recv().is_err());
        assert_eq!(draft(&ui).0, "");
        ui.dispatch(old);
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn terminal_requires_live_authority_and_explicit_controller_frame() {
    for missing in [
        "scope", "submit", "observer", "empty", "nil", "expired", "revoked", "read", "terminal",
    ] {
        let frame = match missing {
            "observer" => Frame::Observer,
            "empty" => Frame::Empty,
            "nil" => Frame::Screen(Uuid::nil()),
            _ => Frame::Screen(FIRST),
        };
        let mut model = model(vec![frame], Arc::new(|_| panic!("unauthorized")));
        let c = model.pages.connection.as_mut().unwrap();
        match missing {
            "submit" => c.submit = None,
            "expired" => c.device.expires_at_ms = 0,
            "revoked" => c.device.revoked = true,
            "read" => {
                c.device.scopes.remove(&MobileScope::Read);
            }
            "terminal" => {
                c.device.scopes.remove(&MobileScope::Terminal);
            }
            "scope" => {
                c.device.scopes.remove(&MobileScope::TerminalInput);
            }
            _ => {}
        }
        if matches!(missing, "expired" | "revoked" | "read" | "terminal") {
            let ui = Session::new(model, 390., 844.);
            assert!(ui.node("view-terminal").is_none(), "{missing}");
        } else {
            let mut ui = open(model);
            assert!(ui.node("terminal-input").is_none(), "{missing}");
            assert!(!ui.input("terminal-enter", Input::Activate));
            assert!(ui.take_requests().is_empty());
        }
    }
}

#[test]
fn terminal_preserves_draft_only_across_frames_of_the_same_controller() {
    use Frame::*;
    let mut ui = open(model(
        vec![
            Screen(FIRST),
            Screen(FIRST),
            Screen(SECOND),
            Observer,
            Screen(FIRST),
            Empty,
            Screen(FIRST),
            Lost,
        ],
        Arc::new(|_| panic!("unexpected input")),
    ));
    let old = button_action(&ui, "terminal-enter");
    assert!(ui.input("terminal-input", Input::Edit("first".into())));
    let original = draft(&ui).1;
    ui.poll_local(|| {});
    assert_eq!(draft(&ui), ("first", original));
    ui.poll_local(|| {});
    assert_eq!(draft(&ui).0, "");
    assert_ne!(draft(&ui).1, original);
    ui.dispatch(old.clone());
    for exit in ["observer", "empty", "lost"] {
        assert!(ui.input("terminal-input", Input::Edit("temporary".into())));
        ui.poll_local(|| {});
        assert!(ui.node("terminal-input").is_none(), "{exit}");
        if exit == "lost" {
            assert!(ui.input("terminal-retry", Input::Activate));
        }
        ui.poll_local(|| {});
        assert_eq!(draft(&ui).0, "");
        ui.dispatch(old.clone());
        assert!(ui.take_requests().is_empty());
    }
    for exit in ["back", "background"] {
        assert!(ui.input("terminal-input", Input::Edit("new".into())));
        let stale = button_action(&ui, "terminal-send");
        if exit == "back" {
            assert!(ui.input("terminal-back", Input::Activate));
        } else {
            ui.set_active(false);
            ui.set_active(true);
        }
        assert!(ui.input("view-terminal", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(draft(&ui).0, "");
        assert!(ui.input("terminal-input", Input::Edit("unsent".into())));
        ui.dispatch(stale);
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn terminal_handles_uncertain_or_revoked_submission_after_back_without_replay() {
    for back in [true, false] {
        for result in [
            Ok(Outcome::Review),
            Err(Failure::Unavailable),
            Ok(Outcome::Rejected),
            Err(Failure::Access),
        ] {
            let mut ui = open(model(vec![Frame::Screen(FIRST)], Arc::new(move |_| result)));
            assert!(ui.input("terminal-enter", Input::Activate));
            if back {
                assert!(ui.input("terminal-back", Input::Activate));
                assert!(!ui.input("view-terminal", Input::Activate));
            }
            finish(&mut ui);
            if result == Err(Failure::Access) {
                assert!(ui.node("error").is_some());
                assert!(ui.node("terminal-screen").is_none());
            } else {
                let key = if back {
                    "command-notice"
                } else {
                    "terminal-notice"
                };
                let notice = ui.node(key).unwrap().control.name();
                assert!(notice.contains(if result == Ok(Outcome::Rejected) {
                    "rejected"
                } else {
                    "uncertain"
                }));
                assert_eq!(ui.node("terminal-screen").is_some(), !back);
                if back {
                    assert!(ui.input("view-terminal", Input::Activate));
                }
            }
            assert!(ui.take_requests().is_empty());
        }
    }
}

#[test]
fn terminal_submission_guard_survives_leaving_the_viewer_and_thread() {
    let mut ui = Session::new(
        model(
            vec![Frame::Screen(FIRST)],
            Arc::new(|_| Ok(Outcome::Review)),
        ),
        390.,
        844.,
    );
    assert!(ui.input("view-terminal", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("terminal-enter", Input::Activate));
    assert!(ui.input("terminal-back", Input::Activate));
    ui.dispatch(Action::Back);
    assert!(ui.model().opened().is_none());
    assert!(
        ui.model().commands.busy(),
        "terminal submission guard dropped on thread exit"
    );
    let pending = ui.take_requests().pop().unwrap();
    assert!(ui.complete(pending.run().unwrap()));
    assert!(!ui.model().commands.busy());
    assert!(ui
        .node("command-notice")
        .unwrap()
        .control
        .name()
        .contains("uncertain"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn terminal_pending_submission_cannot_be_discarded_by_stale_connection_events() {
    let mut ui = open(model(
        vec![Frame::Screen(FIRST)],
        Arc::new(|_| Ok(Outcome::Review)),
    ));
    assert!(ui.input("terminal-enter", Input::Activate));
    assert!(ui.input("terminal-back", Input::Activate));
    ui.dispatch(Action::Back);
    for event in [paired::Event::Disconnect, paired::Event::List] {
        ui.dispatch(Action::Connection(event));
        assert!(
            ui.node("loading").is_none() && ui.node("computers").is_none(),
            "navigation discarded a pending submission"
        );
    }
    finish(&mut ui);
    assert!(ui
        .node("command-notice")
        .unwrap()
        .control
        .name()
        .contains("uncertain"));
}

#[test]
fn phone_terminal_shortcuts_leave_unsent_text_in_the_current_controller() {
    let (tx, rx) = mpsc::channel();
    let mut ui = open(model(
        vec![Frame::Screen(FIRST), Frame::Screen(SECOND)],
        Arc::new(move |action| {
            tx.send(action).unwrap();
            Ok(Outcome::Accepted)
        }),
    ));
    let text = "Review café 🍊";
    assert!(ui.input("terminal-input", Input::Edit(text.into())));
    let stale = button_action(&ui, "terminal-send");
    for (key, input) in [
        ("terminal-tab", TerminalInput::Tab),
        ("terminal-left", TerminalInput::Left),
        ("terminal-enter", TerminalInput::Enter),
    ] {
        assert!(ui.input(key, Input::Activate));
        finish(&mut ui);
        assert_eq!(
            rx.try_recv().unwrap(),
            MobileAction::TerminalInput {
                session: FIRST,
                input
            }
        );
        assert_eq!(draft(&ui).0, text, "terminal shortcut erased unsent text");
        ui.dispatch(stale.clone());
        assert!(ui.take_requests().is_empty());
    }
    ui.poll_local(|| {});
    assert_eq!(draft(&ui).0, "");
    assert!(rx.try_recv().is_err());
}

#[test]
fn phone_terminal_keeps_output_and_explicit_keys_reachable_in_a_short_window() {
    let model = model(
        vec![Frame::Screen(FIRST)],
        Arc::new(|_| panic!("unexpected input")),
    );
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(model), 844., 235.);
    assert!(ui.input("view-terminal", Input::Activate));
    ui.poll_local(|| {});
    for (width, height) in [(844., 235.), (280., 300.), (390., 844.)] {
        ui.resize(width, height);
        assert!(
            ui.node("terminal-screen").unwrap().bounds.height >= 44.,
            "terminal key rows hid the output"
        );
        for key in [
            "terminal-input",
            "terminal-back",
            "terminal-backspace",
            "terminal-send",
            "terminal-left",
            "terminal-down",
            "terminal-right",
        ] {
            let frame = ui.node(key).unwrap().bounds;
            assert!(
                frame.width >= 44. && frame.height >= 44.,
                "small {key}: {frame:?}"
            );
        }
    }
    assert!(ui.take_requests().is_empty());
}

#[test]
fn phone_terminal_options_remain_available_without_saved_prompt_storage() {
    let mut browser = model(
        vec![Frame::Observer],
        Arc::new(|_| panic!("unexpected input")),
    );
    browser
        .pages
        .connection
        .as_mut()
        .unwrap()
        .device
        .scopes
        .insert(MobileScope::Prompt);
    let mut ui = Session::with_scroll_areas(Paired::with_test_inbox(browser), 390., 844.);
    ui.dispatch(Action::Prompts(crate::companion::prompts::Edit::Options));
    assert!(
        ui.node("panel-title").is_some(),
        "thread options silently required saved prompt storage"
    );
    assert!(ui.node("saved-prompts").is_none());
    assert!(ui.input("view-terminal", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("terminal-screen").is_some());
    assert!(ui.node("terminal-input").is_none());
    assert!(ui.take_requests().is_empty());
}
