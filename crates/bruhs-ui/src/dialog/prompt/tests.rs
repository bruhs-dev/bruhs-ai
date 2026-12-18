use super::*;
use gpui::{KeyBinding, TestAppContext};

#[gpui::test]
fn prompt_keyboard_starts_on_cancel_wraps_and_restores_focus(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        cx.bind_keys([KeyBinding::new("escape", CloseOverlays, None)]);
    });
    let (trigger, cx) = cx.add_window_view(|_, cx| Trigger(cx.focus_handle()));
    let open = |window: &mut Window, cx: &mut App| {
        window.prompt(
            PromptLevel::Warning,
            "Delete thread?",
            Some("This deletes the chat history."),
            &[PromptButton::cancel("Cancel"), PromptButton::new("Delete")],
            cx,
        )
    };
    let mut response = trigger.update_in(cx, |trigger, window, cx| {
        trigger.0.focus(window, cx);
        open(window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("bruhs-prompt").is_some());
    assert!(!cx.has_pending_prompt());

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(response.try_recv().unwrap(), Some(0));
    assert!(cx.debug_bounds("bruhs-prompt").is_none());

    let mut response = trigger.update_in(cx, |trigger, window, cx| {
        assert!(trigger.0.is_focused(window));
        open(window, cx)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab shift-tab enter");
    cx.run_until_parked();
    assert_eq!(response.try_recv().unwrap(), Some(1));
    assert!(cx.debug_bounds("bruhs-prompt").is_none());

    let mut response = cx.update(open);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab escape");
    cx.run_until_parked();
    assert_eq!(response.try_recv().unwrap(), Some(0));
}

struct Trigger(FocusHandle);

impl Render for Trigger {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().id("trigger").track_focus(&self.0).tab_index(0)
    }
}
