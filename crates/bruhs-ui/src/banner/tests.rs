use super::{banner, BannerStyle, BannerTone, BANNER_STRIP_MIN_HEIGHT_PX};
use crate::button::{web_button, ButtonState, WebButtonSize, WebButtonVariant};
use ::core::prelude::v1::test;
use gpui::{div, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

struct Sample;

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                banner(
                    "inline-warn",
                    BannerTone::Warning,
                    "Claude is not authenticated.",
                )
                .debug_selector("inline-warn-banner")
                .action(
                    web_button(
                        "sample-login",
                        WebButtonVariant::Primary,
                        WebButtonSize::Small,
                        ButtonState::Enabled,
                    )
                    .child("Log in"),
                ),
            )
            .child(
                banner("strip-err", BannerTone::Error, "Could not save settings.")
                    .style(BannerStyle::Strip)
                    .detail("Disk is full.")
                    .debug_selector("strip-err-banner"),
            )
    }
}

#[gpui::test]
fn inline_and_strip_banners_render_with_expected_geometry(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Sample);
    cx.run_until_parked();
    let inline = cx
        .debug_bounds("inline-warn-banner")
        .expect("inline-warn-banner");
    assert!(inline.size.height > gpui::px(0.0));
    let strip = cx
        .debug_bounds("strip-err-banner")
        .expect("strip-err-banner");
    assert!(strip.size.height >= gpui::px(BANNER_STRIP_MIN_HEIGHT_PX));
}
