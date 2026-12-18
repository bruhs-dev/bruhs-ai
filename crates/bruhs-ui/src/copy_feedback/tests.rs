use super::{CopyFeedback, COPIED_VISIBLE_MS};
use gpui::{AppContext as _, TestAppContext};
use std::time::Duration;

struct Holder(CopyFeedback);

fn copy(holder: &gpui::Entity<Holder>, key: &'static str, cx: &mut TestAppContext) {
    holder.update(cx, |holder, cx| {
        CopyFeedback::show(holder, |holder| &mut holder.0, key, cx);
    });
}

fn shown(holder: &gpui::Entity<Holder>, key: &str, cx: &mut TestAppContext) -> bool {
    holder.read_with(cx, |holder, _| holder.0.is_shown(key))
}

#[gpui::test]
fn a_copy_shows_its_check_for_a_moment_and_a_second_copy_restarts_it(cx: &mut TestAppContext) {
    let holder = cx.new(|_| Holder(CopyFeedback::default()));
    copy(&holder, "a", cx);
    assert!(shown(&holder, "a", cx));
    assert!(!shown(&holder, "b", cx));

    cx.executor()
        .advance_clock(Duration::from_millis(COPIED_VISIBLE_MS / 2));
    copy(&holder, "a", cx);
    cx.executor()
        .advance_clock(Duration::from_millis(COPIED_VISIBLE_MS / 2));
    cx.run_until_parked();
    assert!(
        shown(&holder, "a", cx),
        "the second copy restarts the moment"
    );

    cx.executor()
        .advance_clock(Duration::from_millis(COPIED_VISIBLE_MS / 2));
    cx.run_until_parked();
    assert!(!shown(&holder, "a", cx));

    // Copying another button moves the check there.
    copy(&holder, "a", cx);
    copy(&holder, "b", cx);
    assert!(!shown(&holder, "a", cx));
    assert!(shown(&holder, "b", cx));
}
