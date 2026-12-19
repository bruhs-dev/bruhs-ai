use super::*;
use bruhs_models::logic::commands::COMPACT_UNAVAILABLE;

fn claude() -> (Session<Sidebar>, Log) {
    let (mut model, log) = test_model(None);
    let current = model.current.clone();
    model.threads.get_mut(&current).unwrap().model =
        crate::model_picker::Selection::new("claude/sonnet".into());
    (Session::new(model, 1280., 740.), log)
}

fn prompt(log: &Log, turn: usize) -> String {
    log.borrow()[turn].borrow().request.prompt.clone()
}

#[test]
fn the_ring_opens_the_context_menu_and_escape_returns_to_it() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(84_000)));
    let ring = ui.node("context-ring").unwrap();
    assert!(matches!(ring.control, Control::Button { .. }));
    assert_eq!(
        ring.control.accessibility_label(),
        Some("Context window, 42%, 84k of 200k")
    );
    assert!(ui.input("context-ring", Input::Activate));
    assert!(ui.dialog_bounds().is_some());
    assert_eq!(ui.take_focus(), Some("context-compact"));
    assert_eq!(
        ui.node("context-used").map(|n| n.control.name()),
        Some("42% used")
    );
    assert_eq!(
        ui.node("context-meter")
            .and_then(|n| n.control.accessibility_label()),
        None
    );
    assert_eq!(
        ui.node("context-compact").map(|n| n.control.name()),
        Some("Compact thread")
    );
    assert!(ui.node("context-keep-full").is_none(), "no stale cache yet");
    assert!(ui.dismiss_dialog());
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("context-ring"));
}

#[test]
fn compact_on_codex_explains_why_and_sends_nothing() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(84_000)));
    assert!(ui.input("context-ring", Input::Activate));
    assert_eq!(
        ui.node("context-compact")
            .and_then(|n| n.control.accessibility_label()),
        Some(COMPACT_UNAVAILABLE)
    );
    assert!(ui.input("context-compact", Input::Activate));
    assert_eq!(
        ui.node("context-notice").map(|n| n.control.name()),
        Some(COMPACT_UNAVAILABLE)
    );
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn compact_on_claude_sends_the_summary_turn_or_queues_it_behind_a_reply() {
    let (mut ui, log) = claude();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, 0, Event::Usage(usage(10, 1, Some(84_000))));
    assert!(ui.input("context-ring", Input::Activate));
    assert_eq!(
        ui.node("context-compact")
            .and_then(|n| n.control.accessibility_label()),
        Some("Summarize this Claude thread")
    );
    assert!(ui.input("context-compact", Input::Activate));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(log.borrow().len(), 1, "queued behind the running reply");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, None));
    assert_eq!(log.borrow().len(), 2);
    assert_eq!(prompt(&log, 1), "/compact");
    finish(&mut ui, &log, 1, "Summarized", usage(10, 1, Some(4_000)));
    assert!(ui.input("context-ring", Input::Activate));
    assert!(ui.input("context-compact", Input::Activate));
    assert_eq!(log.borrow().len(), 3);
    assert_eq!(prompt(&log, 2), "/compact");
}

fn claude_aged(ms: i64) -> (Session<Sidebar>, Log) {
    let (mut model, log) = test_model(None);
    let current = model.current.clone();
    model.threads.get_mut(&current).unwrap().model =
        crate::model_picker::Selection::new("claude/sonnet".into());
    model.live.as_mut().unwrap().context.clock = Some(std::rc::Rc::new(move || {
        crate::EpochMs::saturating_from_i64(crate::EpochMs::now().as_millis() + ms)
    }));
    (Session::new(model, 1280., 740.), log)
}

#[test]
fn a_warm_thread_offers_no_summary() {
    let (mut ui, log) = claude_aged(0);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    assert!(ui.input("context-ring", Input::Activate));
    assert!(ui.node("context-keep-full").is_none());
    assert!(ui.dismiss_dialog());
    send(&mut ui, "Next");
    assert_eq!(prompt(&log, 1), "Next");
}

fn keep_full(ui: &Session<Sidebar>) -> (String, bool) {
    let node = ui.node("context-keep-full").expect("keep full toggle");
    let Control::Button {
        style: Some(style), ..
    } = &node.control
    else {
        panic!("keep full is a button")
    };
    let pressed = node.control.toggled().expect("a toggle button");
    assert!(
        !node.control.is_checkbox(),
        "GPUI's Keep full thread is a pressed button"
    );
    assert_eq!(
        style.accessory.is_some(),
        pressed,
        "GPUI checks a kept thread"
    );
    let effect = if pressed {
        "Your next send keeps the full thread."
    } else {
        "This thread's cache expired, so your next send summarizes it first."
    };
    assert_eq!(
        node.control.accessibility_label(),
        Some(format!("Keep full thread, {effect}").as_str())
    );
    (node.control.name().to_owned(), pressed)
}

#[test]
fn a_stale_claude_thread_summarizes_before_the_next_send_unless_kept_full() {
    let (mut ui, log) = claude_aged(2 * 3_600_000);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    assert!(ui.input("context-ring", Input::Activate));
    assert_eq!(keep_full(&ui), ("Keep full thread".to_owned(), false));
    assert!(ui.input("context-keep-full", Input::Activate));
    assert_eq!(keep_full(&ui), ("Keep full thread".to_owned(), true));
    assert!(ui.dismiss_dialog());
    send(&mut ui, "Kept whole");
    assert_eq!(prompt(&log, 1), "Kept whole");
    finish(&mut ui, &log, 1, "Answer", usage(10, 1, Some(250_000)));
    send(&mut ui, "Next idea");
    assert_eq!(log.borrow().len(), 3);
    assert_eq!(
        prompt(&log, 2),
        "/compact",
        "the draft waits for the summary"
    );
    assert!(ui.model().threads[&ui.model().current].draft.is_empty());
    finish(&mut ui, &log, 2, "Summarized", usage(10, 1, Some(4_000)));
    assert_eq!(log.borrow().len(), 4);
    assert_eq!(prompt(&log, 3), "Next idea");
}

fn claude_warm(ms: i64) -> (Session<Sidebar>, Log) {
    let (mut model, log) = test_model(None);
    let current = model.current.clone();
    model.threads.get_mut(&current).unwrap().model =
        crate::model_picker::Selection::new("claude/sonnet".into());
    let live = model.live.as_mut().unwrap();
    live.context.idle = bruhs_models::logic::compact::IdleSummary::WhileWarm;
    live.context.clock = Some(std::rc::Rc::new(move || {
        crate::EpochMs::saturating_from_i64(crate::EpochMs::now().as_millis() + ms)
    }));
    (Session::new(model, 1280., 740.), log)
}

fn warm_polls(ui: &mut Session<Sidebar>) -> Vec<Option<std::time::Duration>> {
    ui.take_requests()
        .into_iter()
        .filter(|request| request.key() == Some("warm-summary"))
        .map(|request| request.delay())
        .collect()
}

fn warm_poll(ui: &mut Session<Sidebar>) {
    ui.dispatch(Action::Context(crate::chat::context_meter::Event::WarmPoll));
}

const NEAR_LAPSE: i64 = 3_600_000 - 30_000;

#[test]
fn a_warm_summary_compacts_the_open_thread_just_before_its_cache_lapses() {
    let poll = Some(bruhs_models::logic::compact::IDLE_POLL);
    let (mut ui, log) = claude_warm(NEAR_LAPSE);
    assert_eq!(warm_polls(&mut ui), vec![poll], "armed at start");
    send(&mut ui, "Question");
    deliver(&mut ui, &log, 0, Event::Usage(usage(10, 1, Some(250_000))));
    warm_poll(&mut ui);
    assert_eq!(
        log.borrow().len(),
        1,
        "a running reply is never interrupted"
    );
    assert_eq!(warm_polls(&mut ui), vec![poll], "the poll keeps running");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    warm_poll(&mut ui);
    assert_eq!(log.borrow().len(), 2);
    assert_eq!(prompt(&log, 1), "/compact");
    finish(&mut ui, &log, 1, "Summarized", usage(10, 1, Some(4_000)));
    warm_poll(&mut ui);
    assert_eq!(log.borrow().len(), 2, "a small thread needs no summary");
}

#[test]
fn a_warm_summary_waits_for_a_large_thread_inside_the_lead_and_never_offers_mode() {
    let (mut ui, log) = claude_warm(NEAR_LAPSE);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(150_000)));
    warm_poll(&mut ui);
    assert_eq!(log.borrow().len(), 1, "under the token floor");

    let (mut ui, log) = claude_warm(10 * 60_000);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    warm_poll(&mut ui);
    assert_eq!(
        log.borrow().len(),
        1,
        "too early: the cache has long to live"
    );

    let (mut ui, log) = claude_warm(2 * 3_600_000);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    warm_poll(&mut ui);
    assert_eq!(log.borrow().len(), 1, "too late: the cache already lapsed");

    let (mut ui, log) = claude_aged(NEAR_LAPSE);
    assert!(warm_polls(&mut ui).is_empty(), "the offer mode never polls");
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    warm_poll(&mut ui);
    assert_eq!(log.borrow().len(), 1);
    assert!(warm_polls(&mut ui).is_empty());
}

#[test]
fn a_warm_summary_skips_codex_threads() {
    let (mut model, log) = test_model(None);
    let live = model.live.as_mut().unwrap();
    live.context.idle = bruhs_models::logic::compact::IdleSummary::WhileWarm;
    live.context.clock = Some(std::rc::Rc::new(|| {
        crate::EpochMs::saturating_from_i64(crate::EpochMs::now().as_millis() + NEAR_LAPSE)
    }));
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, Some(250_000)));
    warm_poll(&mut ui);
    assert_eq!(log.borrow().len(), 1);
}
