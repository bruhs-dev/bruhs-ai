use super::{EmptyState, EMPTY_STATE_GAP_PX, EMPTY_STATE_Y_PX};
use gpui::{
    div, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext,
    Window,
};

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .w(gpui::px(600.0))
            .flex()
            .flex_col()
            .child(
                EmptyState::new()
                    .heading("No tasks yet")
                    .description("Tasks show here.")
                    .child(
                        div()
                            .id("action")
                            .debug_selector(|| "action".into())
                            .w(gpui::px(100.0))
                            .h(gpui::px(30.0)),
                    ),
            )
            .child(
                EmptyState::new().heading("Narrow").py(gpui::px(8.0)).child(
                    div()
                        .id("narrow")
                        .debug_selector(|| "narrow".into())
                        .h(gpui::px(30.0)),
                ),
            )
    }
}

#[gpui::test]
fn the_column_is_centred_and_a_caller_s_padding_wins(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Page);
    cx.run_until_parked();
    let action = cx.debug_bounds("action").expect("action");
    // Centred across 600px.
    assert_eq!(action.origin.x, gpui::px(250.0));
    // 64px, the heading's and the line's 20px, each with an 8px gap.
    let words = 2.0 * (20.0 + EMPTY_STATE_GAP_PX);
    assert_eq!(action.origin.y, gpui::px(EMPTY_STATE_Y_PX + words));
    let narrow = cx.debug_bounds("narrow").expect("narrow");
    let first = EMPTY_STATE_Y_PX + words + 30.0 + EMPTY_STATE_Y_PX;
    assert_eq!(
        narrow.origin.y,
        gpui::px(first + 8.0 + 20.0 + EMPTY_STATE_GAP_PX)
    );
}
