use super::{Disclosure, Turn, DISCLOSURE_BODY_INDENT_PX, OPEN_TURN};
use ::core::prelude::v1::test;
use gpui::{
    div, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext,
    Window,
};
use std::time::{Duration, Instant};

struct Two;

impl Render for Two {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                Disclosure::new("shut").label("Shut").child(
                    div()
                        .id("shut-body")
                        .debug_selector(|| "shut-body".into())
                        .child("hidden"),
                ),
            )
            .child(
                Disclosure::new("open").label("Open").open(true).child(
                    div()
                        .id("open-body")
                        .debug_selector(|| "open-body".into())
                        .child("shown"),
                ),
            )
    }
}

#[gpui::test]
fn the_body_shows_only_while_open_and_starts_past_the_caret(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Two);
    cx.run_until_parked();
    assert!(cx.debug_bounds("shut-body").is_none());
    let summary = cx.debug_bounds("open").expect("summary");
    let body = cx.debug_bounds("open-body").expect("body");
    assert_eq!(
        body.origin.x - summary.origin.x,
        gpui::px(DISCLOSURE_BODY_INDENT_PX)
    );
    assert!(body.origin.y >= summary.origin.y + summary.size.height);
    assert_eq!(summary.size.height, gpui::px(40.0));
}

#[test]
fn a_turn_eases_to_its_target_and_reverses_from_where_it_is() {
    let start = Instant::now();
    let mut turn = Turn {
        open: true,
        from: 0.0,
        since: Some(start),
    };
    let (begin, moving) = turn.angle(start, false);
    assert_eq!(begin, 0.0);
    assert!(moving);
    let (mid, _) = turn.angle(start + Duration::from_millis(50), false);
    assert!(mid > 0.0 && mid < OPEN_TURN, "{mid}");
    let (end, moving) = turn.angle(start + Duration::from_millis(200), false);
    assert_eq!(end, OPEN_TURN);
    assert!(!moving);

    // Shut again mid-turn: it goes back from `mid`, not from fully open.
    let reversed = start + Duration::from_millis(50);
    turn.from = mid;
    turn.open = false;
    turn.since = Some(reversed);
    let (back, _) = turn.angle(reversed, false);
    assert!((back - mid).abs() < 1e-6, "{back}");
}

#[test]
fn under_reduced_motion_the_caret_lands_at_once() {
    let start = Instant::now();
    let turn = Turn {
        open: true,
        from: 0.0,
        since: Some(start),
    };
    assert_eq!(turn.angle(start, true), (OPEN_TURN, false));
}
