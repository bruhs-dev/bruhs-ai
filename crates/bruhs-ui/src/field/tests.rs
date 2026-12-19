use super::{Field, FIELD_GAP_PX};
use gpui::{
    div, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext,
    Window,
};

struct Form;

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                Field::new()
                    .label("Name")
                    .help("Shown in the sidebar.")
                    .child(
                        div()
                            .id("plain")
                            .debug_selector(|| "plain".into())
                            .h(gpui::px(32.0)),
                    ),
            )
            .child(
                Field::new()
                    .help("Hidden while wrong.")
                    .error(Some("Required."))
                    .child(
                        div()
                            .id("wrong")
                            .debug_selector(|| "wrong".into())
                            .h(gpui::px(32.0)),
                    ),
            )
    }
}

#[gpui::test]
fn the_label_sits_a_gap_above_the_control(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Form);
    cx.run_until_parked();
    let plain = cx.debug_bounds("plain").expect("control");
    // A 20px label line, then the gap.
    assert_eq!(plain.origin.y, gpui::px(20.0 + FIELD_GAP_PX));
    // The help line and a gap under the control, then the next field,
    // which has no label: its control starts at its top.
    let wrong = cx.debug_bounds("wrong").expect("control");
    assert_eq!(
        wrong.origin.y,
        plain.origin.y + plain.size.height + gpui::px(FIELD_GAP_PX + 20.0)
    );
}

#[test]
fn an_error_takes_the_help_s_place_and_empty_words_draw_nothing() {
    let field = Field::new().help("Note").error(Some("Wrong"));
    assert_eq!(field.error.as_deref(), Some("Wrong"));
    let field = Field::new().help("").error(Some(""));
    assert!(field.help.is_none() && field.error.is_none());
    let field = Field::new().error(None::<&str>);
    assert!(field.error.is_none());
}
