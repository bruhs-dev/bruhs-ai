use super::{model_label, restore_into_draft, stash_preview};

#[test]
fn model_label_falls_back_to_id() {
    assert_eq!(model_label("claude-sonnet-4-6"), "Claude Sonnet 4.6");
    assert_eq!(model_label("mystery-model"), "mystery-model");
}

#[test]
fn stash_preview_and_restore_like_web() {
    assert_eq!(stash_preview("  first line\nsecond", 80), "first line");
    assert_eq!(stash_preview("abcdefghij", 5), "abcd…");
    assert_eq!(restore_into_draft("", "parked"), "parked");
    assert_eq!(restore_into_draft("draft  ", "parked"), "draft\nparked");
}
struct FocusGeometryHarness {
    chat: gpui::Entity<super::ChatView>,
    controls: [gpui::FocusHandle; 3],
}

impl gpui::Render for FocusGeometryHarness {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<'_, Self>,
    ) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        use gpui::{div, InteractiveElement};

        let controls = self.chat.update(cx, |chat, cx| {
            let enabled =
                |el| bruhs_ui::press::Control::new(el, bruhs_ui::press::Interactivity::Enabled);
            [
                enabled(chat.render_header_toggle(
                    super::HeaderToggle {
                        id: "focus-header",
                        selector: "focus-header",
                        icon_path: crate::assets::FILE_DIFF_ICON_PATH,
                        label: Some("Diff"),
                        aria: "Open diff",
                        active: false,
                        badge: None,
                    },
                    |_, _, _| {},
                    cx,
                )),
                enabled(chat.effort_row("default", "Default", true, None, cx)),
                chat.render_workspace_chip(cx),
            ]
        });
        div().size_full().flex().items_start().gap_4().children(
            controls.into_iter().enumerate().map(|(index, control)| {
                let selector = ["focus-header", "focus-effort", "focus-workspace"][index];
                control
                    .debug_selector(move || selector.to_string())
                    .track_focus(&self.controls[index])
                    .child(
                        gpui::div()
                            .debug_selector(move || format!("{selector}-content"))
                            .size(gpui::px(8.0)),
                    )
            }),
        )
    }
}

#[gpui::test]
fn native_composer_controls_keep_children_still_during_keyboard_focus(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;

    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        crate::theme::apply_bruhs_theme(cx);
        cx.set_global(crate::app_state::DesktopState::new().unwrap());
    });
    let (harness, cx) = cx.add_window_view(|window, cx| FocusGeometryHarness {
        chat: cx.new(|cx| super::ChatView::new(window, cx)),
        controls: std::array::from_fn(|_| cx.focus_handle()),
    });
    cx.run_until_parked();
    for (index, selector) in ["focus-header", "focus-effort", "focus-workspace"]
        .into_iter()
        .enumerate()
    {
        let before = cx.debug_bounds(selector).expect("production control");
        let content_selector = [
            "focus-header-content",
            "focus-effort-content",
            "focus-workspace-content",
        ][index];
        let children = cx.debug_bounds(content_selector).expect("control child");
        cx.simulate_mouse_move(before.center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds(selector), Some(before));
        assert_eq!(
            cx.debug_bounds(content_selector).unwrap(),
            children,
            "hover moved children of {selector}"
        );
        cx.simulate_keystrokes("right");
        harness.update_in(cx, |harness, window, cx| {
            harness.controls[index].focus(window, cx);
            assert!(window.last_input_was_keyboard());
            assert!(harness.controls[index].is_focused(window));
        });
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds(selector),
            Some(before),
            "focus resized {selector}"
        );
        assert_eq!(
            cx.debug_bounds(content_selector).unwrap(),
            children,
            "keyboard focus moved children of {selector}"
        );
    }
}
