use super::{
    ColorRole, FileExt as _, OpenSettings, Overlay, SettingsSection, ThemeEditor, Workspace,
};
use crate::views::workspace::tests::thread_menu_workspace;
use gpui::px;

#[gpui::test]
fn theme_swatch_edits_previews_and_cancels(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Appearance, cx);
        ws.create_theme(None, w, cx);
    });
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        cx.run_until_parked();
        let center = cx.debug_bounds(selector).expect(selector).center();
        cx.simulate_click(center, Default::default());
        cx.run_until_parked();
    };
    let colors = |ws: &Workspace| {
        let Some(Overlay::ThemeEditor(ThemeEditor { draft: Some(d), .. })) = &ws.overlay else {
            panic!("editor closed")
        };
        d.file.colors_for(d.mode).unwrap().clone()
    };
    let before = workspace.read_with(cx, |ws, _| colors(ws));
    click(cx, "theme-picker-accent-fill");
    let pop = cx.debug_bounds("theme-color-picker").unwrap();
    assert!(pop.left() >= px(0.) && pop.right() <= px(820.) && pop.size.width > px(250.));
    click(cx, "color-picker-field");
    click(cx, "color-picker-hue");
    assert_ne!(workspace.read_with(cx, |ws, _| colors(ws)), before);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("theme-color-picker").is_none());
    assert_eq!(workspace.read_with(cx, |ws, _| colors(ws)), before);
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("theme-color-picker").is_some());
    for idx in 1..=4 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        workspace.update_in(cx, |ws, w, cx| {
            let p = ws
                .active_theme_color_picker()
                .expect("picker open")
                .read(cx);
            assert!(
                p.focus_order(cx)[idx].is_focused(w),
                "Tab should reach control {idx}"
            );
        });
    }
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("rgb(12, 107, 241)");
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| colors(ws)[&ColorRole::AccentFill].clone()),
        "#0c6bf1"
    );
    cx.simulate_keystrokes("shift-tab cmd-a");
    cx.simulate_input("#fe1201");
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| colors(ws)[&ColorRole::AccentFill].clone()),
        "#fe1201"
    );
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("#oops");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        let Some(Overlay::ThemeEditor(ThemeEditor { draft: Some(d), .. })) = &ws.overlay else {
            panic!()
        };
        let p = d.picker.as_ref().unwrap().read(cx);
        assert_eq!(p.hex.read(cx).value().as_ref(), "#fe1201");
        assert_eq!(p.rgb.read(cx).value().as_ref(), "254, 18, 1");
    });
    let outside = cx.debug_bounds("theme-role-accent-fill").unwrap().center();
    assert!(!cx
        .debug_bounds("theme-color-picker")
        .unwrap()
        .contains(&outside));
    click(cx, "theme-role-accent-fill");
    assert!(cx.debug_bounds("theme-color-picker").is_none());
    workspace.update_in(cx, |ws, w, cx| {
        ws.toggle_advanced_colors(w, cx);
        let Some(Overlay::ThemeEditor(ThemeEditor { draft: Some(d), .. })) = &ws.overlay else {
            panic!()
        };
        let field = d
            .fields
            .iter()
            .find(|f| f.role == ColorRole::Surface)
            .unwrap()
            .input
            .clone();
        field.update(cx, |f, cx| f.set_value("#12345680", w, cx));
        ws.edit_theme_color(&field, ColorRole::Surface, w, cx);
        ws.open_swatch(ColorRole::Surface, "Panel", w, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab tab cmd-a");
    cx.simulate_input("#987654");
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| colors(ws)[&ColorRole::Surface].clone()),
        "#98765480"
    );
}
