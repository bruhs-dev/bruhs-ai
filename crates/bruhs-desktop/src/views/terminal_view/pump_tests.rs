use super::{PumpMessage, TermSize, TerminalStatus, TerminalView};
use bruhs_core::terminal::TerminalInfo;
use gpui::{AppContext as _, Entity, TestAppContext};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

fn detached_view(cx: &mut TestAppContext) -> Entity<TerminalView> {
    let info = TerminalInfo {
        id: "sess-pump".into(),
        cwd: None,
        title: "pump".into(),
        project_name: None,
        cols: 40,
        rows: 5,
        created_at_ms: 1,
    };
    cx.new(|cx| TerminalView::detached(info, TermSize { cols: 40, rows: 5 }, cx))
}

fn output(text: &str) -> PumpMessage {
    PumpMessage::Output(Arc::from(text.as_bytes()))
}

#[gpui::test]
fn a_drained_batch_is_applied_in_order_with_one_notify(cx: &mut TestAppContext) {
    let view = detached_view(cx);
    let notifies = Rc::new(Cell::new(0));
    let count = notifies.clone();
    let _observer = cx.update(|cx| cx.observe(&view, move |_, _| count.set(count.get() + 1)));

    let keep_going = view.update(cx, |view, cx| {
        view.apply_pump(vec![output("one "), output("two "), output("three")], cx)
    });
    cx.run_until_parked();

    assert!(keep_going);
    assert_eq!(notifies.get(), 1);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.snapshot(cx).0[0].text, "one two three");
        assert_eq!(view.status(), TerminalStatus::Live);
    });
}

#[gpui::test]
fn output_after_exit_in_the_same_batch_still_draws_what_came_before(cx: &mut TestAppContext) {
    let view = detached_view(cx);
    let keep_going = view.update(cx, |view, cx| {
        view.apply_pump(vec![output("bye"), PumpMessage::Closed], cx)
    });
    assert!(!keep_going);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.snapshot(cx).0[0].text, "bye");
        assert_eq!(view.status(), TerminalStatus::Ended);
    });
}

#[gpui::test]
fn falling_behind_ends_the_pump_for_a_resync(cx: &mut TestAppContext) {
    let view = detached_view(cx);
    let keep_going = view.update(cx, |view, cx| {
        view.apply_pump(vec![output("partial"), PumpMessage::Lagged], cx)
    });
    // Without a session there is nothing to resync from; with one, a new
    // pump starts from the scrollback replay.
    assert!(!keep_going);
}
