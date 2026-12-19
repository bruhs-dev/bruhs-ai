use super::*;
use gpui::{point, size, Modifiers, TestAppContext, VisualTestContext};

struct Split {
    state: Entity<ResizableState>,
    range: Range<Pixels>,
    size: Pixels,
}

impl Render for Split {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(
            h_resizable("split")
                .with_state(&self.state)
                .child(resizable_panel().child(div().size_full()))
                .child(
                    resizable_panel()
                        .size(self.size)
                        .size_range(self.range.clone())
                        .child(div().size_full()),
                ),
        )
    }
}

fn split(cx: &mut TestAppContext, range: Range<Pixels>) -> (Entity<Split>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(move |_, cx| Split {
        state: cx.new(|_| ResizableState::default()),
        range,
        size: px(200.),
    });
    cx.simulate_resize(size(px(800.), px(400.)));
    cx.run_until_parked();
    (view, cx)
}

fn sizes(view: &Entity<Split>, cx: &mut VisualTestContext) -> Vec<Pixels> {
    cx.read(|cx| view.read(cx).state.read(cx).sizes().clone())
}

#[gpui::test]
fn the_sized_panel_starts_at_its_size_and_the_other_fills_the_rest(cx: &mut TestAppContext) {
    let (view, cx) = split(cx, px(100.)..px(500.));
    assert_eq!(sizes(&view, cx), vec![px(600.), px(200.)]);
}

#[gpui::test]
fn dragging_the_divider_resizes_and_reports_once_at_the_end(cx: &mut TestAppContext) {
    let (view, cx) = split(cx, px(100.)..px(500.));
    let state = cx.read(|cx| view.read(cx).state.clone());
    let resized = Rc::new(std::cell::Cell::new(0));
    let count = resized.clone();
    cx.update(|_, cx| {
        cx.subscribe(&state, move |_, _: &ResizablePanelEvent, _| {
            count.set(count.get() + 1)
        })
        .detach();
    });
    cx.simulate_mouse_down(
        point(px(600.), px(100.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(
        point(px(550.), px(100.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(
        point(px(500.), px(100.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    assert!(cx.read(|cx| state.read(cx).is_resizing()));
    cx.simulate_mouse_up(
        point(px(500.), px(100.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(sizes(&view, cx), vec![px(500.), px(300.)]);
    assert!(!cx.read(|cx| state.read(cx).is_resizing()));
    assert_eq!(resized.get(), 1);
}

#[gpui::test]
fn a_drag_stops_at_the_range(cx: &mut TestAppContext) {
    let (view, cx) = split(cx, px(100.)..px(250.));
    cx.simulate_mouse_down(
        point(px(600.), px(100.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(
        point(px(200.), px(100.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(px(200.), px(100.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(sizes(&view, cx)[1], px(250.));
}

#[gpui::test]
fn a_narrowed_range_moves_the_panel(cx: &mut TestAppContext) {
    let (view, cx) = split(cx, px(100.)..px(500.));
    view.update(cx, |split, cx| {
        split.range = px(320.)..px(320.);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(sizes(&view, cx), vec![px(480.), px(320.)]);
}

#[gpui::test]
fn a_drag_whose_button_came_up_unheard_ends_at_the_next_move(cx: &mut TestAppContext) {
    let (view, cx) = split(cx, px(100.)..px(500.));
    cx.simulate_mouse_down(
        point(px(600.), px(100.)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_move(
        point(px(580.), px(100.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    cx.simulate_mouse_move(
        point(px(560.), px(100.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    // No mouse up reaches the group; the next move has no button held.
    cx.simulate_mouse_move(point(px(300.), px(100.)), None, Modifiers::none());
    cx.run_until_parked();
    let state = cx.read(|cx| view.read(cx).state.clone());
    assert!(!cx.read(|cx| state.read(cx).is_resizing()));
    assert_eq!(sizes(&view, cx)[1], px(240.));
}

#[gpui::test]
fn a_size_the_caller_changes_takes_effect(cx: &mut TestAppContext) {
    let (view, cx) = split(cx, px(100.)..px(500.));
    view.update(cx, |split, cx| {
        split.size = px(260.);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(sizes(&view, cx)[1], px(260.));
}
