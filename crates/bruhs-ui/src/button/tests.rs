use gpui::{
    div, px, Context, FocusHandle, InteractiveElement, IntoElement, Modifiers, MouseButton,
    ParentElement, Render, Styled, TestAppContext, Window,
};

use super::{
    is_web_button_activation_key, WebButtonSize, WEB_BUTTON_DISABLED_OPACITY, WEB_BUTTON_GAP_PX,
    WEB_BUTTON_LINE_HEIGHT, WEB_BUTTON_OUTLINE_RING_OPACITY, WEB_BUTTON_RADIUS_PX,
};

#[test]
fn activation_keys_should_match_web_button_keyboard_behavior() {
    assert!(is_web_button_activation_key("enter"));
    assert!(is_web_button_activation_key("space"));
    assert!(!is_web_button_activation_key("escape"));
}

struct ButtonHarness {
    focus: FocusHandle,
}

impl Render for ButtonHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().flex().items_start().child(
            super::web_button(
                "alignment-button",
                super::WebButtonVariant::Ghost,
                super::WebButtonSize::Default,
                super::ButtonState::Enabled,
            )
            .track_focus(&self.focus)
            .debug_selector(|| "alignment-button".to_string())
            .child(
                div()
                    .debug_selector(|| "alignment-label".to_string())
                    .child("Open"),
            ),
        )
    }
}

#[gpui::test]
fn button_label_stays_centered_without_hover_or_focus_layout_shift(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| ButtonHarness {
        focus: cx.focus_handle(),
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds("alignment-button").expect("button");
    let label = cx.debug_bounds("alignment-label").expect("label");
    assert!((f32::from(label.center().x - bounds.center().x)).abs() <= 0.5);
    assert!((f32::from(label.center().y - bounds.center().y)).abs() <= 0.5);

    cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("alignment-button"), Some(bounds));
    assert_eq!(cx.debug_bounds("alignment-label"), Some(label));

    cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("alignment-button"), Some(bounds));
    cx.simulate_mouse_up(bounds.center(), MouseButton::Left, Modifiers::default());
    cx.simulate_keystrokes("right");
    view.update_in(cx, |view, window, cx| view.focus.focus(window, cx));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("alignment-button"), Some(bounds));
    assert_eq!(cx.debug_bounds("alignment-label"), Some(label));
    assert!(bounds.size.height >= px(32.0));
}

fn luminance(color: gpui::Hsla) -> f32 {
    let c = color.to_rgb();
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

#[test]
fn a_pressed_primary_button_keeps_its_label_readable() {
    let (fill, label) = (
        luminance(crate::theme::accent_fill_active()),
        luminance(crate::theme::longan_950()),
    );
    let ratio = (fill + 0.05) / (label + 0.05);
    assert!(ratio >= 4.5, "pressed primary label {ratio:.2}:1");
}

struct Variants;

impl Render for Variants {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        use super::WebButtonVariant::*;
        div().flex().children(
            [Primary, Soft, Ghost, Outline, Destructive, SoftDanger]
                .into_iter()
                .enumerate()
                .map(|(index, variant)| {
                    super::web_button(
                        ("variant", index),
                        variant,
                        WebButtonSize::Default,
                        super::ButtonState::Enabled,
                    )
                    .child("Delete")
                }),
        )
    }
}

#[gpui::test]
fn every_variant_renders(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Variants);
    cx.run_until_parked();
}

#[test]
fn desktop_web_button_metrics_should_match_web_reference() {
    assert_eq!(crate::theme::UI_FONT_FAMILY, "Monaspace Argon");
    assert_eq!(WEB_BUTTON_GAP_PX, 6.0);
    assert_eq!(WEB_BUTTON_RADIUS_PX, 8.0);
    assert_eq!(WEB_BUTTON_LINE_HEIGHT, 1.5);
    assert_eq!(WEB_BUTTON_DISABLED_OPACITY, 0.6);
    assert_eq!(WebButtonSize::Default.metrics(), (32.0, 12.0, 5.0, 13.0));
    assert_eq!(WebButtonSize::Small.metrics(), (28.0, 8.0, 4.0, 12.0));
    assert_eq!(WebButtonSize::IconDefault.metrics(), (32.0, 8.0, 8.0, 14.0));
    assert_eq!(WebButtonSize::IconSmall.metrics(), (28.0, 6.0, 6.0, 12.0));
    assert_eq!(WEB_BUTTON_OUTLINE_RING_OPACITY, 0.15);
}
