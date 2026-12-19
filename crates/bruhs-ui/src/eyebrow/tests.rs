use super::{eyebrow, eyebrow_text, EYEBROW_LINE_PX};
use gpui::{
    div, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext,
    Window,
};

#[test]
fn an_eyebrow_is_uppercase() {
    assert_eq!(eyebrow_text("Briefing"), "BRIEFING");
    assert_eq!(eyebrow_text("Up next"), "UP NEXT");
}

struct Group;

impl Render for Group {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .w(gpui::px(300.0))
            .flex()
            .flex_col()
            .child(eyebrow("Briefing").debug_selector(|| "eyebrow".into()))
            .child(div().debug_selector(|| "under".into()).h(gpui::px(20.0)))
    }
}

#[gpui::test]
fn an_eyebrow_takes_one_whole_pixel_line(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Group);
    cx.run_until_parked();
    let eyebrow = cx.debug_bounds("eyebrow").expect("eyebrow");
    let under = cx.debug_bounds("under").expect("under");
    assert_eq!(eyebrow.size.height, gpui::px(EYEBROW_LINE_PX));
    assert_eq!(under.origin.y, eyebrow.bottom());
}
