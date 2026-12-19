use super::*;
use ::core::prelude::v1::test;

#[gpui::test]
async fn project_grouping_controls_match_real_origins_and_preserve_checkout_targets(
    cx: &mut gpui::TestAppContext,
) {
    cx.executor().allow_parking();
    let (ws, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    let temp = bruhs_os::temp::tempdir_in(project_picker_ui::project_picker_start_path()).unwrap();
    let mut paths = Vec::new();
    for (clone, remote) in [
        (
            "one",
            "https://someone:private@example.org/team/editor.git?token=private",
        ),
        ("two", "git@example.org:team/editor.git"),
        ("three", "ssh://git@example.org/other/editor.git"),
    ] {
        let dir = temp.path().join(clone);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        for args in [vec!["init", "-q"], vec!["remote", "add", "origin", remote]] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .status()
                .unwrap()
                .success());
        }
        paths.push(dir.join("src").to_str().unwrap().to_owned());
    }
    ws.update_in(cx, |ws, window, cx| {
        for path in &paths {
            // Projects list newest first by their wall-clock creation
            // millisecond. Space them so the order is always three, two,
            // one: paths[0] is then the last picker row, below the fold.
            std::thread::sleep(Duration::from_millis(2));
            ws.create_project_thread(
                DesktopProjectLocation {
                    path: path.clone(),
                    name: "src".into(),
                },
                window,
                cx,
            );
        }
        ws.open_settings(&OpenSettings, window, cx);
    });
    cx.condition(&ws, |ws, _| {
        paths
            .iter()
            .all(|p| ws.project_identities.values.contains_key(p))
    })
    .await;
    let key = ws.update(cx, |ws, _| {
        assert_eq!(
            ws.project_group_key(&paths[0]),
            ws.project_group_key(&paths[1])
        );
        assert_ne!(
            ws.project_group_key(&paths[0]),
            ws.project_group_key(&paths[2])
        );
        assert_eq!(
            ws.group_label(&paths[0]).as_deref(),
            Some("example.org/team/editor")
        );
        ws.project_group_key(&paths[0])
    });
    let click = |cx: &mut gpui::VisualTestContext, selector| {
        cx.run_until_parked();
        let center = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("missing rendered control {selector}"))
            .center();
        cx.simulate_click(center, gpui::Modifiers::default());
        cx.run_until_parked();
    };
    ws.update_in(cx, |ws, window, cx| {
        ws.project_list.grouping.mode = Mode::Separate;
        assert_ne!(
            ws.project_group_key(&paths[0]),
            ws.project_group_key(&paths[1])
        );
        ws.set_settings_section(SettingsSection::Projects, cx);
        for path in &paths[..2] {
            ws.settings_project_scope = path.clone();
            ws.select_settings_option(
                "settings-project-grouping-override",
                "repository_path",
                window,
                cx,
            );
        }
        assert_eq!(
            ws.project_group_key(&paths[0]),
            ws.project_group_key(&paths[1])
        );
        assert_ne!(ws.project_group_key(&paths[0]), key);
        let group = ws
            .grouped_projects()
            .into_iter()
            .find(|g| g.members.len() == 2)
            .unwrap();
        assert_eq!(group.label, "example.org/team/editor/src");
        let prefs = serde_json::to_string(&ws.snapshot(cx).project_list).unwrap();
        assert!(!prefs.contains("private"));
        ws.project_list = serde_json::from_str(&prefs).unwrap();
        for path in &paths[..2] {
            ws.settings_project_scope = path.clone();
            ws.select_settings_option("settings-project-grouping-override", "inherit", window, cx);
        }
        ws.set_settings_section(SettingsSection::Notifications, cx);
    });
    ws.update_in(cx, |ws, _, cx| {
        ws.project_list.grouping.mode = Mode::default();
        assert!(ws.project_list.grouping.is_default());
        ws.labs_sidebar.enabled = true;
        ws.close_transient_surfaces();
        cx.notify();
    });
    cx.run_until_parked();
    let selector = |prefix: &str, key: &str| -> &'static str {
        Box::leak(format!("{prefix}-{key}").into_boxed_str())
    };
    assert!(cx
        .debug_bounds(selector("desktop-sidebar-folder", &key))
        .is_some());
    ws.update_in(cx, |ws, window, cx| {
        ws.open_palette_picker(PalettePickerPage::Project, window, cx)
    });
    click(
        cx,
        selector("desktop-project-group", &element_key(&key).to_string()),
    );
    let row = selector(
        "desktop-project-recent",
        &element_key(&paths[0]).to_string(),
    );
    // The picker list scrolls above its footer, and a row under the footer
    // takes no clicks. Wheel the list until the row clears the footer.
    let revealed = (0..20).any(|_| {
        cx.run_until_parked();
        let bounds = cx
            .debug_bounds(row)
            .expect("expanded group shows its checkouts");
        let fold = cx
            .debug_bounds("desktop-palette-footer")
            .expect("picker footer")
            .top();
        if bounds.bottom() <= fold {
            return true;
        }
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(bounds.center().x, fold - gpui::px(8.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-16.))),
            ..Default::default()
        });
        false
    });
    assert!(revealed, "{row} never scrolled above the picker footer");
    click(cx, row);
    cx.condition(&ws, |ws, _| {
        ws.active_project.as_ref().is_some_and(|p| {
            Path::new(&p.path).canonicalize().ok() == Path::new(&paths[0]).canonicalize().ok()
        })
    })
    .await;
}
