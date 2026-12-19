use super::*;
use crate::slider::format_value;
use gpui::{Context, TestAppContext};

struct StepperHarness {
    value: f64,
    disabled: bool,
    input: Entity<InputState>,
}

impl gpui::Render for StepperHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        Stepper::new(
            "test-stepper",
            "Delay seconds",
            self.input.clone(),
            self.value,
            0.0,
            10.0,
            5.0,
            Rc::new(move |next, window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    this.value = next;
                    this.input.update(cx, |input, cx| {
                        input.set_value(format_value(next, 5.0), window, cx);
                    });
                    cx.notify();
                });
            }),
        )
        .suffix("s")
        .disabled(self.disabled)
    }
}

#[gpui::test]
fn stepper_steps_clamps_and_respects_disabled(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value("5"));
        StepperHarness {
            value: 5.0,
            disabled: false,
            input,
        }
    });
    cx.run_until_parked();

    let inc = cx
        .debug_bounds("test-stepper-increase")
        .expect("increase button");
    let dec = cx
        .debug_bounds("test-stepper-decrease")
        .expect("decrease button");

    cx.simulate_click(inc.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 10.0);
    // At max, clicking increase again stays clamped at 10.
    cx.simulate_click(inc.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 10.0);

    cx.simulate_click(dec.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 5.0);
    cx.simulate_click(dec.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 0.0);
    // At min, clicking decrease again stays clamped at 0.
    cx.simulate_click(dec.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 0.0);

    // Disabled stepper ignores clicks.
    view.update(cx, |h, cx| {
        h.value = 5.0;
        h.disabled = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_click(inc.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.value), 5.0);
}
