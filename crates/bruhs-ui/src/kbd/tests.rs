use super::{kbd, KBD_HEIGHT_PX, KBD_MIN_WIDTH_PX};
use ::core::prelude::v1::test;
use gpui::{
    div, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext,
    Window,
};

struct Sample;

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_start()
            .child(kbd("/").debug_selector(|| "kbd-slash".to_owned()))
    }
}

#[gpui::test]
fn kbd_renders_at_keycap_height(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Sample);
    cx.run_until_parked();
    let bounds = cx.debug_bounds("kbd-slash").expect("kbd-slash");
    assert!(bounds.size.width >= gpui::px(KBD_MIN_WIDTH_PX));
    assert_eq!(bounds.size.height, gpui::px(KBD_HEIGHT_PX));
}
