use super::*;
use std::{cell::Cell, rc::Rc};

#[gpui::test]
fn missing_preference_uses_static_feedback(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| assert!(reduce_motion(cx)));
}

#[test]
fn entrance_curve_is_front_loaded_and_ends_at_rest() {
    assert_eq!(ease_entrance(0.0), 0.0);
    assert_eq!(ease_entrance(1.0), 1.0);
    assert_eq!(ease_entrance(2.0), 1.0, "past the end it stays at rest");
    // cubic-bezier(0, 0, 0, 1): most of the change is in the first tenth.
    assert!(ease_entrance(0.1) > 0.4);
    assert!(ease_entrance(0.5) > 0.85);
    assert_eq!(enter_progress(Duration::ZERO, Duration::ZERO), 1.0);
    assert_eq!(
        enter_progress(Duration::from_millis(300), DIALOG_ENTER),
        1.0
    );
}

struct Entering {
    opened: bool,
    clicks: usize,
}

impl gpui::Render for Entering {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<'_, Self>) -> impl IntoElement {
        use gpui::prelude::*;
        gpui::div()
            .size_full()
            .flex()
            .flex_col()
            .child(gpui::div().h(gpui::px(40.0)))
            .when(self.opened, |el| {
                el.child(
                    enter(gpui::div().id("entering"), NOTICE_ENTER)
                        .rise(ENTER_DISTANCE_PX)
                        .debug_selector(|| "entering".to_owned())
                        .h(gpui::px(30.0))
                        .on_click(cx.listener(|this, _, _, _| this.clicks += 1)),
                )
            })
    }
}

fn open_entering(
    cx: &mut gpui::TestAppContext,
    reduced: bool,
) -> (gpui::Entity<Entering>, &mut gpui::VisualTestContext) {
    cx.update(|cx| set_reduced_motion(reduced, cx));
    let (view, cx) = cx.add_window_view(|_, _| Entering {
        opened: true,
        clicks: 0,
    });
    cx.run_until_parked();
    (view, cx)
}

fn top(cx: &mut gpui::VisualTestContext) -> f32 {
    f32::from(cx.debug_bounds("entering").expect("entering").origin.y)
}

/// Delivers the next frame, says how many frames were asked for, and redraws.
fn next_frame(cx: &mut gpui::VisualTestContext) -> usize {
    let requested = cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    requested
}

#[gpui::test]
fn enter_rises_into_place_without_holding_clicks(cx: &mut gpui::TestAppContext) {
    let (view, cx) = open_entering(cx, false);
    // Frame 1: below its place, and already taking clicks.
    let first = top(cx);
    assert_eq!(first, 40.0 + ENTER_DISTANCE_PX);
    let bounds = cx.debug_bounds("entering").expect("entering");
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |v, _| v.clicks), 1);

    cx.executor().advance_clock(NOTICE_ENTER / 4);
    assert!(next_frame(cx) > 0, "a running entrance asks for frames");
    let partway = top(cx);
    assert!(partway > 40.0 && partway < first, "{partway}");

    cx.executor().advance_clock(NOTICE_ENTER);
    next_frame(cx);
    assert_eq!(top(cx), 40.0);
    assert_eq!(next_frame(cx), 0, "a finished entrance stops asking");

    // Closing drops its start, so opening again enters again.
    view.update(cx, |v, cx| {
        v.opened = false;
        cx.notify();
    });
    cx.run_until_parked();
    view.update(cx, |v, cx| {
        v.opened = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(top(cx), 40.0 + ENTER_DISTANCE_PX);
}

#[gpui::test]
fn reduced_motion_lands_at_once(cx: &mut gpui::TestAppContext) {
    let (_, cx) = open_entering(cx, true);
    assert_eq!(top(cx), 40.0);
    assert_eq!(next_frame(cx), 0, "nothing animates, so no frames");
}

#[gpui::test]
fn preference_changes_are_coalesced_and_read_on_the_ui_thread(cx: &mut gpui::TestAppContext) {
    let setting = Rc::new(Cell::new(false));
    let probe_setting = setting.clone();
    let (sender, receiver) = async_channel::bounded(1);
    let task = cx.update(|cx| {
        init(cx); // Test builds never install the macOS observer or getter.
        listen(cx, receiver, move || probe_setting.get())
    });
    sender.try_send(()).unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(!reduce_motion(cx)));
    sender.try_send(()).unwrap();
    assert!(sender.try_send(()).is_err());
    setting.set(true);
    cx.run_until_parked();
    cx.update(|cx| assert!(reduce_motion(cx)));
    setting.set(false);
    sender.try_send(()).unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(!reduce_motion(cx)));
    drop(task);
    cx.run_until_parked();
    assert!(
        sender.is_closed(),
        "dropping the monitor must release its receiver"
    );
}

#[test]
fn ease_standard_starts_quick_and_settles() {
    use super::ease_standard;
    assert_eq!(ease_standard(0.0), 0.0);
    assert!((ease_standard(1.0) - 1.0).abs() < 1e-4);
    // cubic-bezier(0.2, 0, 0, 1) is past 0.8 by the halfway mark.
    assert!(ease_standard(0.5) > 0.8, "{}", ease_standard(0.5));
    let mut last = 0.0;
    for i in 1..=20_u8 {
        let y = ease_standard(f32::from(i) / 20.0);
        assert!(y >= last);
        last = y;
    }
}
