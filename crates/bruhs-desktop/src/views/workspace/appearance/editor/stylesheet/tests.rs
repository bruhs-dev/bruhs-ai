use super::{indent_edit, FileExt as _, Overlay, ThemeEditor};
use crate::views::workspace::{
    tests::thread_menu_workspace, OpenSettings, SettingsSection, Workspace,
};
use bruhs_ui::ActiveTheme;
use gpui::{px, Focusable};

#[test]
fn css_editor_indents_a_selection_and_unindents_the_caret() {
    let s = "α {\n  x: y;\n}";
    assert_eq!(
        indent_edit(s, 0..13, false),
        Some((0..12, "  α {\n    x: y;".into(), Some(0..16)))
    );
    assert_eq!(
        indent_edit(s, 7..7, true),
        Some((5..7, String::new(), Some(5..5)))
    );
}

#[gpui::test]
fn css_editor_previews_saves_reopens_and_clears(cx: &mut gpui::TestAppContext) {
    let (ws, cx, _, _) = thread_menu_workspace(cx);
    ws.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Appearance, cx);
        ws.create_theme(None, w, cx);
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    cx.simulate_input("Tide");
    let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
        cx.run_until_parked();
        if id == "theme-css-input" {
            let viewport = cx.debug_bounds("theme-edit-scroll").unwrap();
            let input = cx.debug_bounds(id).expect(id);
            if !viewport.contains(&input.center()) {
                ws.update_in(cx, |ws, _, cx| {
                    if let Some(Overlay::ThemeEditor(ThemeEditor { draft: Some(d), .. })) =
                        &ws.overlay
                    {
                        d.panel.read(cx).scroll.scroll_to_bottom();
                        cx.notify();
                    }
                });
                cx.run_until_parked();
            }
        }
        let at = cx.debug_bounds(id).expect(id).center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
    };
    let css = |ws: &Workspace| match &ws.overlay {
        Some(Overlay::ThemeEditor(ThemeEditor { draft: Some(d), .. })) => d.css.clone(),
        _ => panic!("theme editor closed"),
    };
    click(cx, "theme-css-toggle");
    click(cx, "theme-css-input");
    let viewport = cx.debug_bounds("theme-edit-scroll").unwrap();
    let field = cx.debug_bounds("theme-css-input").unwrap();
    ws.update_in(cx, |ws, w, cx| {
        assert!(
            css(ws).read(cx).input.focus_handle(cx).is_focused(w),
            "CSS input {field:?}, viewport {viewport:?}"
        );
    });
    cx.simulate_input("[data-slot=sidebar] {");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("background: #257c70;");
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        assert_eq!(
            css(ws).read(cx).value(cx).as_ref(),
            "[data-slot=sidebar] {\n  background: #257c70;"
        );
        assert_eq!(
            cx.theme().color_role("cssSidebarBackground"),
            Some(gpui::rgb(0x257c70).into())
        );
    });
    cx.simulate_keystrokes("enter shift-tab");
    cx.simulate_input("}");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    let source = ws.read_with(cx, |ws, cx| css(ws).read(cx).value(cx).to_string());
    assert_eq!(source, "[data-slot=sidebar] {\n  background: #257c70;\n}  ");
    let gradients = "[data-slot=sidebar] {background-image: radial-gradient(circle at left, transparent, #124), conic-gradient(from 30deg, #147, #892);}";
    cx.simulate_input(gradients);
    cx.run_until_parked();
    let source = format!("{source}{gradients}");
    ws.read_with(cx, |ws, cx| {
        assert_eq!(css(ws).read(cx).value(cx).as_ref(), source);
        assert!(crate::views::workspace::appearance::background_layer("Sidebar", cx).is_some());
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    ws.update_in(cx, |ws, w, cx| {
        let editor = css(ws).read(cx);
        assert!(!editor.indent && editor.input.focus_handle(cx).is_focused(w));
    });
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    ws.update_in(cx, |ws, w, cx| {
        assert!(!css(ws).read(cx).input.focus_handle(cx).is_focused(w))
    });
    click(cx, "theme-editor-save");
    ws.update_in(cx, |ws, w, cx| {
        let installed = ws.custom_themes.find("tide").expect("saved theme").clone();
        let exported = installed.json();
        let restored = super::InstalledTheme::parse(&exported).unwrap();
        assert_eq!(restored.file.css(), source);
        ws.start_theme_editor(Some((restored.file, true)), false, w, cx);
        assert!(css(ws).read(cx).expanded);
    });
    cx.run_until_parked();
    // Clear is in the scrollable editor body, below the code field.
    ws.update_in(cx, |ws, w, cx| {
        let editor = css(ws);
        let input = editor.read(cx).input.clone();
        input.update(cx, |input, cx| input.focus(w, cx));
    });
    cx.simulate_keystrokes("escape tab");
    cx.run_until_parked();
    // Use the button's keyboard activation after leaving the code field.
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| assert!(css(ws).read(cx).value(cx).is_empty()));
    click(cx, "theme-editor-cancel");
    ws.read_with(cx, |ws, cx| {
        assert_eq!(ws.custom_themes.find("tide").unwrap().file.css(), source);
        assert_eq!(
            cx.theme().color_role("cssSidebarBackground"),
            Some(gpui::rgb(0x257c70).into())
        );
    });

    ws.update_in(cx, |ws, w, cx| {
        let file = ws.custom_themes.find("tide").unwrap().file.clone();
        ws.start_theme_editor(Some((file, true)), false, w, cx);
    });
    click(cx, "theme-css-input");
    cx.simulate_keystrokes("cmd-a backspace");
    cx.run_until_parked();
    click(cx, "theme-editor-save");
    ws.read_with(cx, |ws, cx| {
        let installed = ws.custom_themes.find("tide").unwrap();
        let exported: serde_json::Value = serde_json::from_str(&installed.json()).unwrap();
        assert!(exported.get("css").is_none());
        assert!(cx.theme().color_role("cssSidebarBackground").is_none());
    });
}
