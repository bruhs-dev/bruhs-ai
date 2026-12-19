use super::{dialog_backdrop, dialog_card};
use crate::native_blur::BlurScrimHandle;
use ::core::prelude::v1::test;
use gpui::{
    div, Context, InteractiveElement, IntoElement, ParentElement, Render, Role, Styled,
    TestAppContext, Window,
};

#[derive(Default)]
struct Sample(BlurScrimHandle);

impl Render for Sample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().relative().child(
            dialog_backdrop("sample-overlay").child(
                dialog_card("sample-dialog", "Sample", Role::Dialog, &self.0, cx)
                    .debug_selector(|| "sample-dialog".to_owned())
                    .w(gpui::px(420.0))
                    .p_4()
                    .child("Hello"),
            ),
        )
    }
}

#[gpui::test]
fn dialog_shell_renders_centered_card(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (sample, cx) = cx.add_window_view(|_, _| Sample::default());
    cx.run_until_parked();
    let bounds = cx.debug_bounds("sample-dialog").expect("sample-dialog");
    assert_eq!(bounds.size.width, gpui::px(420.0));
    assert!(bounds.size.height > gpui::px(0.0));
    assert_eq!(
        sample.read_with(cx, |sample, _| sample.0.clear_bounds()),
        Some(bounds)
    );
}
