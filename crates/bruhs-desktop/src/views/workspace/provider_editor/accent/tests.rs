use super::Hsv;

#[gpui::test]
fn tab_moves_between_color_channels_and_home_sets_brightness(cx: &mut gpui::TestAppContext) {
    use crate::views::workspace::{tests::thread_menu_workspace, OpenSettings};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        let mut editor = super::ProviderEditor::new(None, w, cx);
        editor.accent.observe_hex(w, cx);
        editor.page = super::Page::Details;
        ws.provider_editor = Some(editor);
        cx.notify();
    });
    cx.run_until_parked();
    let trigger = cx.debug_bounds("acp-accent-trigger").unwrap();
    cx.simulate_click(trigger.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, _| {
        let color = &ws.provider_editor.as_ref().unwrap().accent;
        assert!(color.open && color.sliders.saturation_focus.is_focused(w));
    });
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.simulate_keystrokes("home");
    workspace.update_in(cx, |ws, w, _| {
        let color = &ws.provider_editor.as_ref().unwrap().accent;
        assert!(color.sliders.brightness_focus.is_focused(w));
        assert_eq!(color.selected, Some(0x000000));
    });
    cx.simulate_keystrokes("end shift-tab");
    workspace.update_in(cx, |ws, w, _| {
        let color = &ws.provider_editor.as_ref().unwrap().accent;
        assert!(color.sliders.saturation_focus.is_focused(w));
        assert_eq!(color.sliders.hsv.value, 1.);
    });
    cx.simulate_keystrokes("escape");
    workspace.update_in(cx, |ws, w, _| {
        let color = &ws.provider_editor.as_ref().unwrap().accent;
        assert!(!color.open);
        assert!(color.trigger.is_focused(w));
    });
}

#[test]
fn hex_survives_reopening_and_gray_preserves_the_last_hue() {
    for color in [
        0, 0xffffff, 0x010101, 0xff0000, 0x00ff00, 0x0000ff, 0x17b89a, 0xfefdfc,
    ] {
        assert_eq!(Hsv::from_rgb(color, 0.33).rgb(), color);
    }
    for gray in [0, 0x888888, 0xffffff] {
        assert_eq!(Hsv::from_rgb(gray, 0.75).hue, 0.75);
    }
}
