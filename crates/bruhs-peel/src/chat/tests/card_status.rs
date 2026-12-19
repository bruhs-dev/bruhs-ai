use super::*;
use crate::appearance;
use peel::Item;

fn row(ui: &Session<Sidebar>, key: u64) -> Item {
    let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
        panic!("thread list")
    };
    rows.items()[rows.position(key).unwrap()].clone()
}

fn deliver(ui: &mut Session<Sidebar>, log: &Log, turn: usize, event: Event) {
    log.borrow()[turn].borrow_mut().send(event);
    ui.poll_local(|| {});
}

fn approval(id: &str) -> Event {
    Event::Permission(Permission::new(
        id.into(),
        "Read",
        &serde_json::json!({"file_path": "a.txt"}),
        |_| std::future::ready(true),
    ))
}

fn start() -> (Session<Sidebar>, Log) {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "first");
    assert!(ui.input("new", Input::Activate));
    (ui, log)
}

#[test]
fn a_background_card_shows_working_then_approval_then_ready_like_the_desktop() {
    let (mut ui, log) = start();
    let working = row(&ui, 0);
    assert_eq!(
        working.status,
        Some(appearance::fruit(0x5b9adf, 0x225b96)),
        "blueberry dot"
    );
    assert_eq!(working.trailing.as_deref(), Some("Working"));
    deliver(&mut ui, &log, 0, approval("read"));
    let waiting = row(&ui, 0);
    assert_eq!(waiting.trailing.as_deref(), Some("Waiting for approval"));
    assert_eq!(
        waiting.status,
        Some(appearance::fruit(
            bruhs_ui::tokens::DURIAN_400_DARK,
            0x7f5707
        ))
    );
    deliver(&mut ui, &log, 0, Event::Done);
    let ready = row(&ui, 0);
    assert_eq!(ready.trailing.as_deref(), Some("Ready"));
    assert_eq!(
        ready.status,
        Some(appearance::fruit(
            bruhs_ui::tokens::PANDAN_400_DARK,
            0x286924
        ))
    );
    assert!(ready.emphasized, "an unread title reads like the open one");
    assert!(ui.model().unread.contains(ui.model().id(0)));
    assert!(ui.input("threads", Input::Open(0)));
    let read = row(&ui, 0);
    assert!(read.status.is_none());
    assert_ne!(read.trailing.as_deref(), Some("Ready"));
    assert!(ui.model().unread.is_empty());
}

#[test]
fn a_turn_finishing_in_the_open_thread_leaves_it_read() {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "here");
    deliver(&mut ui, &log, 0, Event::Failed("boom".into()));
    assert!(ui.model().unread.is_empty());
    assert!(row(&ui, 0).status.is_none());
}

#[test]
fn settling_an_unread_thread_marks_it_read() {
    let (mut ui, log) = start();
    deliver(&mut ui, &log, 0, Event::Done);
    let id = ui.model().id(0).to_owned();
    assert!(
        ui.model().facts(&id).unread,
        "unread keeps it out of Settled"
    );
    assert!(ui.input("threads", Input::ContextMenu(0, "settle")));
    assert!(!ui.model().unread.contains(&id));
    assert!(ui.model().groups.settled.contains(&id));
}

#[test]
fn archiving_an_unread_thread_forgets_it() {
    let (mut ui, log) = start();
    deliver(&mut ui, &log, 0, Event::Done);
    assert!(!ui.model().unread.is_empty());
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    assert!(ui.model().unread.is_empty());
}

#[test]
fn delete_reads_in_the_danger_color() {
    let (ui, _log) = start();
    let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
        panic!("thread list")
    };
    assert_eq!(
        rows.danger_ink("delete-thread"),
        Some(appearance::danger_menu())
    );
    assert_eq!(rows.danger_ink("archive"), None);
}

#[test]
fn a_queued_turn_starting_in_the_background_reads_as_working_not_unread() {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "first");
    send(&mut ui, "queued");
    assert_eq!(log.borrow().len(), 1);
    assert!(ui.input("new", Input::Activate));
    deliver(&mut ui, &log, 0, Event::Done);
    assert_eq!(log.borrow().len(), 2, "the queued prompt drains");
    let card = row(&ui, 0);
    assert_eq!(card.trailing.as_deref(), Some("Working"));
    assert!(!card.emphasized, "a working title is not unread");
    assert!(ui.model().unread.is_empty());
    deliver(&mut ui, &log, 1, Event::Done);
    assert!(
        row(&ui, 0).emphasized,
        "it is unread again once it finishes"
    );
}

#[test]
fn only_the_working_dot_pulses_like_the_desktop() {
    let (mut ui, log) = start();
    assert!(row(&ui, 0).status_pulse, "working breathes");
    deliver(&mut ui, &log, 0, approval("read"));
    assert!(!row(&ui, 0).status_pulse, "waiting holds still");
    deliver(&mut ui, &log, 0, Event::Done);
    assert!(!row(&ui, 0).status_pulse, "ready holds still");
}
