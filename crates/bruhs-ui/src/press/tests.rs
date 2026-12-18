use super::on_press_view;
use ::core::prelude::v1::test;
use gpui::{
    div, Context, FocusHandle, InteractiveElement, IntoElement, Keystroke, Modifiers,
    ParentElement, Render, StatefulInteractiveElement, Styled, TestAppContext, Window,
};
use std::{cell::Cell, rc::Rc};

struct Naive {
    presses: Rc<Cell<u32>>,
    focus: FocusHandle,
}

impl Render for Naive {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let click = Rc::clone(&self.presses);
        let key = Rc::clone(&self.presses);
        div().size_full().child(
            div()
                .id("naive")
                .track_focus(&self.focus)
                .tab_index(0)
                .size_10()
                .on_click(move |_, _, _| click.set(click.get() + 1))
                .on_key_down(move |event, window, _| {
                    if super::is_activation_key(event.keystroke.key.as_str()) {
                        window.prevent_default();
                        key.set(key.get() + 1);
                    }
                }),
        )
    }
}

struct Pressed {
    presses: u32,
    focus: FocusHandle,
}

impl Render for Pressed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(on_press_view(
            div()
                .id("pressed")
                .debug_selector(|| "pressed".into())
                .track_focus(&self.focus)
                .tab_index(0)
                .size_10(),
            cx,
            |this, _, _| this.presses += 1,
        ))
    }
}

fn press_key(cx: &mut gpui::VisualTestContext, key: &str) {
    let keystroke = Keystroke {
        modifiers: Modifiers::default(),
        key: key.into(),
        key_char: None,
    };
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn a_click_handler_and_a_key_handler_act_twice_per_keypress(cx: &mut TestAppContext) {
    let presses = Rc::new(Cell::new(0));
    let shared = Rc::clone(&presses);
    let (view, cx) = cx.add_window_view(|_, cx| Naive {
        presses: shared,
        focus: cx.focus_handle(),
    });
    let focus = view.read_with(cx, |v, _| v.focus.clone());
    cx.update(|window, cx| focus.focus(window, cx));
    press_key(cx, "enter");
    assert_eq!(presses.get(), 2, "gpui clicks a focused element on key up");
}

#[gpui::test]
fn on_press_acts_once_per_key_and_click(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Pressed {
        presses: 0,
        focus: cx.focus_handle(),
    });
    let focus = view.read_with(cx, |v, _| v.focus.clone());
    cx.update(|window, cx| focus.focus(window, cx));
    press_key(cx, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.presses), 1, "enter");
    press_key(cx, "space");
    assert_eq!(view.read_with(cx, |v, _| v.presses), 2, "space");
    press_key(cx, "a");
    assert_eq!(view.read_with(cx, |v, _| v.presses), 2, "other keys");
    let bounds = cx
        .debug_bounds("pressed")
        .map(|b| b.center())
        .unwrap_or_default();
    cx.simulate_click(bounds, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.presses), 3, "click");
}
