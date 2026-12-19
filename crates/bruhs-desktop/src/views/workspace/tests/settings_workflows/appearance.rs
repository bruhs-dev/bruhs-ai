use super::*;

#[gpui::test]
fn theme_card_hover_and_press_follow_the_target(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch};
    use bruhs_ui::theme::ThemeFamily;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    let card = rendered_bounds(cx, "settings-theme-Grove");
    let light = rendered_bounds(cx, "settings-theme-Grove-Light");
    let edit = rendered_bounds(cx, "theme-duplicate-Grove");
    assert!(card.contains(&light.center()) && card.contains(&edit.center()));
    let edge = gpui::point(card.left() + px(4.), light.center().y);
    for (position, target) in [(edge, card), (light.center(), light), (edit.center(), edit)] {
        cx.simulate_mouse_move(position, None, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let fills: Vec<_> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| {
                    quad.background == theme::fill_hover().into()
                        && quad.bounds.contains(&position.scale(scale))
                })
                .map(|quad| quad.bounds)
                .collect();
            assert_eq!(fills, [target.scale(scale)]);
        });
    }
    click_debug_selector(cx, "theme-duplicate-Grove");
    click_debug_selector(cx, "theme-editor-cancel");
    click_debug_selector(cx, "settings-theme-Grove-Light");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Grove);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Bruhs);
    });
    cx.simulate_click(edge, gpui::Modifiers::default());
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
    });
}

#[gpui::test]
fn appearance_zoom_steps_once_per_press(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-zoom-out");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.zoom, crate::zoom::zoom_out(1.)));
    super::super::keys::press(cx, "space");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.zoom, crate::zoom::zoom_out(crate::zoom::zoom_out(1.)))
    });
    click_debug_selector(cx, "settings-zoom-in");
    super::super::keys::press(cx, "enter");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.zoom, 1.));
    assert_no_rendered_bounds(cx, "settings-reset-zoom");
    click_debug_selector(cx, "settings-zoom-out");
    click_debug_selector(cx, "settings-reset-zoom");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.zoom, 1.));
    workspace.update(cx, |ws, cx| {
        ws.set_settings_slider_value(
            super::super::super::settings_ui::SettingsSlider::Contrast,
            75.,
            cx,
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-reset-contrast");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.appearance.contrast, 100));
    assert_no_rendered_bounds(cx, "settings-reset-contrast");
}

#[gpui::test]
async fn appearance_theme_halves_apply_independently_and_survive_restart(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::super::appearance::ColorScheme;
    use super::super::launch::{init, launch, quit, saved};
    use bruhs_ui::theme::{ThemeFamily, ThemeMode};
    use bruhs_ui::ActiveTheme;
    use gpui::WindowAppearance;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-scheme-dark");
    click_debug_selector(cx, "settings-theme-Grove");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Grove);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
    });
    click_debug_selector(cx, "settings-theme-Ocean-Light");
    cx.simulate_keystrokes("shift-tab shift-tab");
    super::super::keys::press(cx, "enter");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Ocean);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Ocean);
    });
    click_debug_selector(cx, "settings-theme-Grove");
    click_debug_selector(cx, "settings-theme-Bruhs-Light");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Bruhs);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
        assert_eq!(
            cx.theme().background,
            gpui::rgb(ThemeFamily::Grove.palette(ThemeMode::Dark).surface[0]).into()
        );
    });
    click_debug_selector(cx, "settings-scheme-dark");
    // The scheme radios are one Tab stop; Left moves to Light and chooses it.
    super::super::keys::press(cx, "left");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.appearance.scheme, ColorScheme::Light);
        assert_eq!(
            cx.theme().background,
            gpui::rgb(ThemeFamily::Bruhs.palette(ThemeMode::Light).surface[0]).into()
        );
    });
    click_debug_selector(cx, "settings-scheme-system");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &path);
    workspace.update_in(cx, |ws, w, cx| {
        assert_eq!(ws.appearance.scheme, ColorScheme::System);
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Bruhs);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
        let (family, mode) = match w.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => {
                (ThemeFamily::Bruhs, ThemeMode::Light)
            }
            _ => (ThemeFamily::Grove, ThemeMode::Dark),
        };
        assert_eq!(
            cx.theme().background,
            gpui::rgb(family.palette(mode).surface[0]).into()
        );
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Grove", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(
            ws.settings_section,
            super::super::super::SettingsSection::Appearance
        );
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Font smoothing", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-font-smoothing");
}

#[gpui::test]
async fn custom_theme_import_conflicts_export_and_restart(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch, quit, saved};
    use bruhs_ui::ActiveTheme;
    use serde_json::{json, Value};

    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = dir.path().join("state.json");
    let source = json!({"bruhs-theme": 1, "id":"aurora", "name":"Aurora",
        "modes":{"dark":{"canvas":"#123456","accent-fill":"oklch(62% 0.2 280)","text":"#eee","terminal-text":"#dae9fa","terminal":"#112132","terminal-cursor":"#ff7900","terminal-selection":"#267bc488"}},
        "collection":{"id":"studio","label":"Studio"},"css":"/* preserved */ .dark [data-slot=sidebar] {background: #257c70;}"});
    let path = dir.path().join("aurora.json");
    std::fs::write(&path, source.to_string()).unwrap();
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &state);
    let open = |ws: &mut Workspace, w: &mut gpui::Window, cx: &mut gpui::Context<'_, Workspace>| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    };
    workspace.update_in(cx, open);
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    click_debug_selector(cx, "settings-scheme-dark");
    assert_rendered_bounds(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-choose-files");
    cx.simulate_path_prompt_response(move |opts| {
        assert!(opts.files && opts.multiple);
        Some(vec![path])
    });
    cx.run_until_parked();
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(cx.theme().background, gpui::rgb(0x123456).into());
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalCursor),
            Some(gpui::rgb(0xff7900).into())
        );
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalSelection),
            Some(gpui::rgba(0x267bc488).into())
        );
    });
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-json-input");
    cx.simulate_input(&source.to_string());
    click_debug_selector(cx, "theme-editor-save");
    click_debug_selector(cx, "theme-keep-both");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &state);
    workspace.read_with(cx, |ws, cx| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert!(library["light"].is_null());
        assert_eq!(library["dark"], "aurora");
        assert_eq!(library["themes"][1]["name"], "Aurora (1)");
        assert_eq!(library["themes"][0], source);
        assert_eq!(
            cx.theme().color_role("cssSidebarBackground"),
            Some(gpui::rgb(0x257c70).into())
        );
        assert_eq!(cx.theme().background, gpui::rgb(0x123456).into());
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalCursor),
            Some(gpui::rgb(0xff7900).into())
        );
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalSelection),
            Some(gpui::rgba(0x267bc488).into())
        );
    });
    workspace.update_in(cx, open);
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    workspace.update(cx, |ws, cx| {
        ws.settings_scroll
            .set_offset(gpui::point(px(0.), px(-420.)));
        cx.notify();
    });
    click_debug_selector(cx, "theme-export-custom-aurora");
    let exported = dir.path().join("export.json");
    cx.simulate_new_path_selection(|_| Some(exported.clone()));
    cx.run_until_parked();
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(exported).unwrap()).unwrap(),
        source
    );
    click_debug_selector(cx, "theme-remove-custom-aurora");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert!(library["dark"].is_null());
        assert_eq!(library["themes"].as_array().unwrap().len(), 1);
    });
}

#[gpui::test]
fn custom_theme_editor_creates_edits_and_validates_colors(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    click_debug_selector(cx, "theme-duplicate-Grove");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Forest");
    click_debug_selector(cx, "theme-edit-dark");
    click_debug_selector(cx, "theme-role-canvas");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("invalid");
    click_debug_selector(cx, "theme-editor-save");
    assert!(cx.debug_bounds("theme-editor-error").is_some());
    click_debug_selector(cx, "theme-role-canvas");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("#163925");
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["dark"], "forest");
        assert_eq!(library["themes"][0]["modes"]["dark"]["canvas"], "#163925");
    });
    workspace.update(cx, |ws, cx| {
        ws.settings_scroll
            .set_offset(gpui::point(px(0.), px(-420.)));
        cx.notify();
    });
    click_debug_selector(cx, "theme-edit-custom-forest");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Forest canopy");
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["themes"].as_array().unwrap().len(), 1);
        assert_eq!(library["themes"][0]["name"], "Forest canopy");
        assert_eq!(library["light"], "forest");
    });
}

#[gpui::test]
async fn theme_editor_previews_filters_and_restores_the_saved_palette(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::launch::{init, launch, quit, saved};
    use bruhs_ui::ActiveTheme;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = dir.path().join("theme-state.json");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &state);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    click_debug_selector(cx, "settings-scheme-dark");
    assert_rendered_bounds(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-add-theme");
    assert_rendered_bounds(cx, "theme-editor-panel");
    let panel = rendered_bounds(cx, "theme-editor-panel");
    assert_eq!(panel.center(), gpui::point(px(520.), px(410.)));
    let drag = |cx: &mut gpui::VisualTestContext, id, dx, dy| {
        let start = rendered_bounds(cx, id).center();
        let end = start + gpui::point(px(dx), px(dy));
        cx.simulate_event(gpui::MouseDownEvent {
            position: start,
            button: gpui::MouseButton::Left,
            click_count: 1,
            modifiers: Default::default(),
            first_mouse: false,
        });
        cx.run_until_parked();
        cx.simulate_event(gpui::MouseMoveEvent {
            position: end,
            pressed_button: Some(gpui::MouseButton::Left),
            modifiers: Default::default(),
        });
        cx.simulate_event(gpui::MouseUpEvent {
            position: end,
            button: gpui::MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
        });
        cx.run_until_parked();
    };
    drag(cx, "theme-drag-handle", -112., -90.);
    assert_eq!(
        rendered_bounds(cx, "theme-editor-panel").origin,
        panel.origin - gpui::point(px(112.), px(90.))
    );
    drag(cx, "theme-resize-handle", 66., 50.);
    let resized = rendered_bounds(cx, "theme-editor-panel");
    assert_eq!(
        resized.size,
        gpui::size(panel.size.width + px(66.), panel.size.height + px(50.))
    );
    assert_no_rendered_bounds(cx, "theme-minimize");
    assert_no_rendered_bounds(cx, "theme-inspect");
    assert!(cx.debug_bounds("theme-role-surface-raised").is_none());
    let type_in = |cx: &mut gpui::VisualTestContext, selector: &'static str, value: &str| {
        click_debug_selector(cx, selector);
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(value);
        cx.run_until_parked();
    };
    type_in(cx, "theme-role-canvas", "#16283a");
    type_in(cx, "theme-role-accent-fill", "#62b8aa");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::AccentFill),
            Some(gpui::rgb(0x62b8aa).into())
        );
        assert!(cx.theme().role(ThemeRole::Accent).is_some());
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalCursor),
            cx.theme().role(ThemeRole::Accent),
            "the guided colors set every role: the cursor is the accent mark"
        );
        assert!(cx.theme().role(ThemeRole::Sidebar).is_some());
        assert!(ws.custom_themes.empty());
    });
    click_debug_selector(cx, "theme-advanced-colors");
    type_in(cx, "theme-filter-colors", "no such color");
    assert!(cx.debug_bounds("theme-no-colors").is_some());
    type_in(cx, "theme-filter-colors", "terminal");
    assert!(cx.debug_bounds("theme-role-canvas").is_none());
    assert!(cx.debug_bounds("theme-role-terminal-scrollbar").is_some());
    type_in(cx, "theme-role-terminal", "#fafafa");
    workspace.read_with(cx, |_, cx| {
        let background = cx.theme().role(ThemeRole::Terminal);
        assert_eq!(background, Some(gpui::rgb(0xfafafa).into()));
        let text = cx.theme().role(ThemeRole::TerminalText).unwrap();
        assert!(
            text.l < 0.5,
            "terminal text {text:?} set for the dark canvas moves to stay readable on a light terminal"
        );
    });
    click_debug_selector(cx, "theme-advanced-colors");
    type_in(cx, "theme-role-accent-fill", "#408080");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::Terminal),
            Some(gpui::rgb(0xfafafa).into())
        );
    });
    click_debug_selector(cx, "theme-advanced-colors");
    assert_rendered_bounds(cx, "theme-role-canvas");
    click_debug_selector(cx, "theme-editor-cancel");
    workspace.read_with(cx, |ws, cx| {
        assert!(ws.custom_themes.empty());
        assert!(cx.theme().role(ThemeRole::Terminal).is_none());
    });

    click_debug_selector(cx, "settings-add-theme");
    assert_rendered_bounds(cx, "theme-editor-panel");
    cx.simulate_input("Coast");
    cx.run_until_parked();
    type_in(cx, "theme-role-accent-fill", "#c09e40");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-editor-cancel");
    assert_rendered_bounds(cx, "theme-editor-panel");
    click_debug_selector(cx, "theme-edit-light");
    type_in(cx, "theme-role-accent-fill", "#254728");
    click_debug_selector(cx, "theme-edit-dark");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::AccentFill),
            Some(gpui::rgb(0xc09e40).into())
        )
    });
    click_debug_selector(cx, "theme-editor-save");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &state);
    workspace.read_with(cx, |_, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::AccentFill),
            Some(gpui::rgb(0xc09e40).into())
        )
    });
}

#[gpui::test]
async fn vscode_theme_batch_pairs_files_keeps_valid_imports_and_restores_selection(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::launch::{init, launch, quit, saved};
    use bruhs_ui::ActiveTheme;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = dir.path().join("state.json");
    let file = |name: &str, contents: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, contents).unwrap();
        path
    };
    let imported = [
        file(
            "coast-dark.json",
            r##"{ // both files have the extension's display name
            "name":"Coast", "colors":{"editor.background":"#122131",}, }"##,
        ),
        file(
            "coast-light.json",
            r##"{ "name":"Coast", "type":"hc-light",
            "colors":{"editor.background":"#f0faf7","focusBorder":"#287050"} }"##,
        ),
        file("busted.json", r#"{"tokenColors":[]}"#),
    ];
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &state);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    click_debug_selector(cx, "settings-scheme-dark");
    assert_rendered_bounds(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-choose-files");
    cx.simulate_path_prompt_response(move |_| Some(imported.into()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("theme-editor-error").is_some());
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert!(library["dark"].is_null());
        assert_eq!(library["themes"].as_array().unwrap().len(), 1);
        let pair = &library["themes"][0];
        assert_eq!(pair["id"], "coast");
        assert_eq!(pair["modes"]["light"]["canvas"], "#f0faf7");
        assert_eq!(pair["modes"]["dark"]["canvas"], "#122131");
    });
    click_debug_selector(cx, "theme-editor-cancel");
    assert_rendered_bounds(cx, "theme-editor-panel");
    click_debug_selector(cx, "theme-editor-cancel");
    workspace.update(cx, |ws, cx| {
        ws.settings_scroll
            .set_offset(gpui::point(px(0.), px(-420.)));
        cx.notify();
    });
    click_debug_selector(cx, "settings-theme-custom-coast");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &state);
    workspace.read_with(cx, |ws, cx| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["dark"], "coast");
        assert_eq!(library["light"], "coast");
        assert_eq!(cx.theme().background, gpui::rgb(0x122131).into());
    });
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    click_debug_selector(cx, "settings-scheme-light");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(cx.theme().background, gpui::rgb(0xf0faf7).into());
    });
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-json-input");
    cx.simulate_input(
        r##"{ /* paste a separate dark palette */ "name":"Night",
        "colors":{"editor.background":"#112031",}, }"##,
    );
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, cx| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["dark"], "night");
        assert_eq!(library["light"], "coast");
        assert_eq!(cx.theme().background, gpui::rgb(0xf0faf7).into());
    });
}

#[gpui::test]
fn vscode_batch_installs_new_files_before_resolving_an_existing_theme(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::launch::{init, launch};
    use serde_json::json;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::super::SettingsSection::Appearance, cx);
    });
    let original = json!({"bruhs-theme":1,"id":"coast","name":"Coast",
        "modes":{"dark":{"canvas":"#222222"}},"collection":{"id":"studio","label":"Studio"}});
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-json-input");
    cx.simulate_input(&original.to_string());
    click_debug_selector(cx, "theme-editor-save");
    let paths = ["Coast", "Grotto"].map(|name| {
        let path = dir.path().join(format!("{name}.json"));
        let content = json!({"name":name,"type":"light","colors":{"editor.background":"#fafaf1"}});
        std::fs::write(&path, content.to_string()).unwrap();
        path
    });
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    let position = rendered_bounds(cx, "theme-file-drop").center();
    let paths = gpui::ExternalPaths(paths.into_iter().collect());
    cx.simulate_event(gpui::FileDropEvent::Entered { position, paths });
    cx.simulate_event(gpui::FileDropEvent::Pending { position });
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        let lib = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(lib["themes"].as_array().unwrap().len(), 2);
        assert_eq!(lib["themes"][0], original);
        assert_eq!(lib["themes"][1]["id"], "grotto");
    });
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, _| {
        let lib = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(lib["themes"][0]["modes"]["light"]["canvas"], "#fafaf1");
        assert_eq!(lib["themes"][0]["collection"], original["collection"]);
        assert!(lib["dark"].is_null() && lib["light"].is_null());
    });
}
