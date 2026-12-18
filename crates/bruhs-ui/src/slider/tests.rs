use super::*;
use gpui::{Context, TestAppContext};

#[test]
fn slider_math_snaps_clamps_and_formats() {
    assert_eq!(snap(12.4, Some(0.0), Some(100.0), 5.0), 10.0);
    assert_eq!(snap(12.6, Some(0.0), Some(100.0), 5.0), 15.0);
    assert_eq!(snap(-10.0, Some(0.0), Some(100.0), 1.0), 0.0);
    assert_eq!(snap(150.0, Some(0.0), Some(100.0), 1.0), 100.0);
    assert_eq!(format_value(42.0, 1.0), "42");
    assert_eq!(format_value(0.75, 0.05), "0.75");
    assert!((slider_fraction(50.0, 0.0, 100.0) - 0.5).abs() < 1e-6);
    assert_eq!(slider_value_at(8.0, 216.0, 0.0, 100.0, 1.0), 0.0);
    assert_eq!(slider_value_at(108.0, 216.0, 0.0, 100.0, 1.0), 50.0);
    assert_eq!(slider_value_at(208.0, 216.0, 0.0, 100.0, 1.0), 100.0);
}

struct SliderHarness {
    value: f64,
    disabled: bool,
    focus: FocusHandle,
}

impl gpui::Render for SliderHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        div().w(px(216.0)).child(
            Slider::new("test-slider", "Test slider", self.value, 0.0, 100.0, 5.0)
                .large_step(20.0)
                .disabled(self.disabled)
                .focus_handle(self.focus.clone())
                .on_change(Rc::new(move |next, _, cx| {
                    let _ = entity.update(cx, |this, cx| {
                        this.value = next;
                        cx.notify();
                    });
                })),
        )
    }
}

#[gpui::test]
fn slider_responds_to_pointer_and_keyboard_and_ignores_when_disabled(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| SliderHarness {
        value: 50.0,
        disabled: false,
        focus: cx.focus_handle().tab_stop(true),
    });
    cx.run_until_parked();

    // Focus and nudge via keyboard.
    view.update_in(cx, |h, window, cx| h.focus.focus(window, cx));
    cx.simulate_keystrokes("right");
    assert_eq!(view.read_with(cx, |h, _| h.value), 55.0);
    cx.simulate_keystrokes("shift-right");
    assert_eq!(view.read_with(cx, |h, _| h.value), 75.0);
    cx.simulate_keystrokes("home");
    assert_eq!(view.read_with(cx, |h, _| h.value), 0.0);
    cx.simulate_keystrokes("end");
    assert_eq!(view.read_with(cx, |h, _| h.value), 100.0);

    // Pointer click at track center sets 50.
    let bounds = cx.debug_bounds("test-slider").expect("slider bounds");
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 50.0);

    // Disabled slider ignores pointer clicks.
    view.update(cx, |h, cx| {
        h.disabled = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_click(
        gpui::point(bounds.left() + px(8.0), bounds.center().y),
        gpui::Modifiers::default(),
    );
    assert_eq!(view.read_with(cx, |h, _| h.value), 50.0);
}
