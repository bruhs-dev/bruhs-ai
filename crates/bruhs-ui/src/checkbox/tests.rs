use super::*;
use gpui::{
    actions, Context, KeyBinding, Modifiers, MouseButton, TestAppContext, VisualTestContext,
};
use std::cell::RefCell;

actions!(checkbox_test, [FocusNext]);

struct Form {
    checked: bool,
    changes: Rc<RefCell<Vec<bool>>>,
    disabled: bool,
    focus: gpui::FocusHandle,
    touch: Option<ChoiceKind>,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let changes = self.changes.clone();
        let view = cx.entity().downgrade();
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .child(
                Checkbox::new("due")
                    .label("Due tomorrow")
                    .checked(self.checked)
                    .disabled(self.disabled)
                    .when_some(self.touch, |el, kind| el.touch_row(kind))
                    .on_click(move |checked, _, cx| {
                        changes.borrow_mut().push(*checked);
                        let checked = *checked;
                        let _ = view.update(cx, |form, cx| {
                            form.checked = checked;
                            cx.notify();
                        });
                    }),
            )
    }
}

fn form(
    cx: &mut TestAppContext,
    disabled: bool,
    touch: Option<ChoiceKind>,
) -> (Rc<RefCell<Vec<bool>>>, &mut VisualTestContext) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let shared = changes.clone();
    cx.update(|cx| cx.bind_keys([KeyBinding::new("tab", FocusNext, None)]));
    let (form, cx) = cx.add_window_view(move |_, cx| Form {
        checked: false,
        changes: shared,
        disabled,
        touch,
        focus: cx.focus_handle(),
    });
    // gpui dispatches no keys until something in the window has focus.
    cx.update(|window, cx| {
        let focus = form.read(cx).focus.clone();
        focus.focus(window, cx);
    });
    (changes, cx)
}

#[gpui::test]
fn a_click_on_the_box_or_its_label_toggles_it(cx: &mut TestAppContext) {
    let (changes, cx) = form(cx, false, None);
    cx.simulate_click(gpui::point(px(12.0), px(12.0)), Modifiers::none());
    cx.simulate_click(gpui::point(px(60.0), px(12.0)), Modifiers::none());
    assert_eq!(*changes.borrow(), vec![true, false]);
}

#[gpui::test]
fn space_toggles_the_focused_box_once(cx: &mut TestAppContext) {
    let (changes, cx) = form(cx, false, None);
    cx.simulate_keystrokes("tab space");
    assert_eq!(*changes.borrow(), vec![true]);
}

#[gpui::test]
fn a_disabled_checkbox_ignores_presses(cx: &mut TestAppContext) {
    let (changes, cx) = form(cx, true, None);
    cx.simulate_mouse_down(
        gpui::point(px(12.0), px(12.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        gpui::point(px(12.0), px(12.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    assert!(changes.borrow().is_empty());
}

#[gpui::test]
fn tapping_the_bottom_of_a_radio_row_keeps_it_selected(cx: &mut TestAppContext) {
    let (changes, cx) = form(cx, false, Some(ChoiceKind::Radio));
    for _ in 0..2 {
        cx.simulate_click(gpui::point(px(60.), px(40.)), Modifiers::none());
    }
    assert_eq!(*changes.borrow(), vec![true, true]);
}

#[gpui::test]
fn tapping_the_bottom_of_a_checkbox_row_toggles_once(cx: &mut TestAppContext) {
    let (changes, cx) = form(cx, false, Some(ChoiceKind::Checkbox));
    for _ in 0..2 {
        cx.simulate_click(gpui::point(px(60.), px(40.)), Modifiers::none());
    }
    assert_eq!(*changes.borrow(), vec![true, false]);
}

struct Mixed {
    changes: Rc<RefCell<Vec<bool>>>,
}

impl Render for Mixed {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let changes = self.changes.clone();
        div()
            .size_full()
            .child(
                Checkbox::new("all")
                    .label("Select all")
                    .checked(true)
                    .indeterminate(true)
                    .on_click(move |checked, _, _| changes.borrow_mut().push(*checked)),
            )
            .child(Checkbox::new("terms").label("Accept").invalid(true))
    }
}

#[gpui::test]
fn a_mixed_box_asks_for_checked(cx: &mut TestAppContext) {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let shared = changes.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Mixed { changes: shared });
    cx.simulate_click(gpui::point(px(12.0), px(12.0)), Modifiers::none());
    assert_eq!(*changes.borrow(), vec![true]);
}

fn relative_luminance(color: gpui::Rgba) -> f32 {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn contrast_ratio(fg: gpui::Hsla, bg: gpui::Hsla) -> f32 {
    let bg_rgb = bg.to_rgb();
    let fg_rgb = fg.to_rgb();
    let alpha = fg_rgb.a.clamp(0.0, 1.0);
    let composited = gpui::Rgba {
        r: fg_rgb.r * alpha + bg_rgb.r * (1.0 - alpha),
        g: fg_rgb.g * alpha + bg_rgb.g * (1.0 - alpha),
        b: fg_rgb.b * alpha + bg_rgb.b * (1.0 - alpha),
        a: 1.0,
    };
    let l1 = relative_luminance(composited);
    let l2 = relative_luminance(bg_rgb);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

#[gpui::test]
fn unchecked_checkbox_border_clears_wcag_non_text_contrast(cx: &mut TestAppContext) {
    use crate::theme::{Theme, ThemeFamily, ThemeMode};

    for family in ThemeFamily::ALL {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| {
                    Theme::use_family(family, mode, None, cx);
                    let border = unchecked_border_color();
                    for (surface_name, surface) in [
                        ("canvas", theme::longan_950()),
                        ("panel", theme::longan_900()),
                        ("card", theme::longan_800()),
                    ] {
                        let ratio = contrast_ratio(border, surface);
                        assert!(
                            ratio >= 3.0,
                            "{family:?} {mode:?} on {surface_name}: unchecked checkbox border contrast {ratio:.2}:1 < 3.0:1"
                        );
                    }
                });
        }
    }
    cx.update(|cx| Theme::use_family(ThemeFamily::Bruhs, ThemeMode::Dark, None, cx));
}
