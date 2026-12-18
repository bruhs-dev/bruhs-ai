use super::{card, menu_row, popover_card, popover_header, CardVariant, MENU_ROW_HEIGHT_PX};
use crate::button::ButtonState;
use crate::icons;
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
            .flex_col()
            .gap_2()
            .child(
                card(CardVariant::Solid)
                    .debug_selector(|| "solid-card".to_owned())
                    .child("Card body"),
            )
            .child(
                popover_card("sample-popover")
                    .debug_selector(|| "sample-popover".to_owned())
                    .w(gpui::px(240.0))
                    .child(popover_header("Details"))
                    .child(div().p_1p5().child(menu_row(
                        "sample-row",
                        icons::CHECK,
                        "Action",
                        ButtonState::Enabled,
                    ))),
            )
    }
}

#[gpui::test]
fn card_popover_and_menu_row_render_with_consistent_geometry(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Sample);
    cx.run_until_parked();
    assert!(cx.debug_bounds("solid-card").is_some());
    let popover = cx.debug_bounds("sample-popover").expect("sample-popover");
    assert_eq!(popover.size.width, gpui::px(240.0));
    let row = cx.debug_bounds("sample-row").expect("sample-row");
    assert_eq!(row.size.height, gpui::px(MENU_ROW_HEIGHT_PX));
}

#[gpui::test]
fn component_rings_flip_polarity_between_dark_and_light_modes(cx: &mut TestAppContext) {
    use crate::theme::{self, Theme, ThemeMode};

    cx.update(|cx| {
        Theme::change(ThemeMode::Dark, None, cx);
        assert!(theme::ring_panel().l > 0.5);
        assert!(theme::ring_card().l > 0.5);
        assert!(theme::ring_floating().l > 0.5);

        Theme::change(ThemeMode::Light, None, cx);
        assert!(theme::ring_panel().l < 0.5);
        assert!(theme::ring_card().l < 0.5);
        assert!(theme::ring_floating().l < 0.5);

        Theme::change(ThemeMode::Dark, None, cx);
    });
}
