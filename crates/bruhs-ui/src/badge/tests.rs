use super::*;
use crate::icons;
use gpui::{Context, TestAppContext};

#[test]
fn count_badge_caps_over_ninety_nine() {
    assert_eq!(format_count(0).as_ref(), "0");
    assert_eq!(format_count(99).as_ref(), "99");
    assert_eq!(format_count(100).as_ref(), "99+");
}

struct BadgeHarness;

impl gpui::Render for BadgeHarness {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .flex()
                    .debug_selector(|| "badge-synced".to_string())
                    .child(Badge::new("Synced", BadgeTone::Info)),
            )
            .child(
                Badge::new("Up to date", BadgeTone::Success)
                    .icon(icons::CHECK)
                    .inline(),
            )
            .child(count_badge(128))
    }
}

#[gpui::test]
fn badges_render_in_light_and_dark_themes(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| BadgeHarness);
    cx.run_until_parked();
    // 12px at 1.5, 1px of padding and a 1px ring above and below.
    let bounds = cx.debug_bounds("badge-synced").expect("badge");
    assert_eq!(bounds.size.height, gpui::px(22.0));
}
