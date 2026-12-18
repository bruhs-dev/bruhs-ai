use super::super::tests::launch;
use super::*;
use ::core::prelude::v1::test;

#[gpui::test]
async fn project_name_edits_group_and_checkout_without_retargeting_threads(
    cx: &mut gpui::TestAppContext,
) {
    launch::init(cx);
    let mut second_launch = cx.clone();
    let temp = bruhs_os::temp::tempdir().unwrap();
    let saved = temp.path().join("workspace.json");
    let (ws, win) = launch::launch(cx, &saved);
    win.update(|window, _| window.activate_window());
    win.simulate_resize(gpui::size(px(1040.), px(820.)));
    let mut paths = Vec::new();
    for folder in ["one", "two"] {
        let path = temp.path().join(folder);
        std::fs::create_dir(&path).unwrap();
        for args in [
            vec!["init", "-q"],
            vec![
                "remote",
                "add",
                "origin",
                "https://example.org/team/editor.git",
            ],
        ] {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(&path)
                .status()
                .unwrap()
                .success());
        }
        let path = path.to_str().unwrap().to_owned();
        ws.update_in(win, |ws, w, cx| {
            ws.create_project_thread(
                DesktopProjectLocation {
                    path: path.clone(),
                    name: folder.into(),
                },
                w,
                cx,
            )
        });
        paths.push(path);
    }
    ws.update_in(win, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Projects, cx);
    });
    win.condition(&ws, |ws, _| {
        ws.grouped_projects().iter().any(|g| g.members.len() == 2)
    })
    .await;
    let row = ws.update_in(win, |ws, _, cx| {
        let group = ws
            .grouped_projects()
            .into_iter()
            .find(|g| g.members.len() == 2)
            .unwrap();
        let row = format!("settings-group-name-{}", element_key(&group.key));
        ws.settings_project_scope.clear();
        ws.reveal_settings_row(row.clone().into(), cx);
        row
    });
    let click = |win: &mut gpui::VisualTestContext, id: &str| {
        win.run_until_parked();
        let center = win
            .debug_bounds(role_settings_ui::project_value(id))
            .unwrap_or_else(|| panic!("missing {id}"))
            .center();
        win.simulate_click(center, Default::default());
        win.run_until_parked();
    };
    click(win, &format!("{row}-field"));
    win.simulate_keystrokes("cmd-a");
    win.simulate_input("  Studio editor  ");
    win.simulate_keystrokes("enter");
    win.condition(&ws, |ws, _| {
        !ws.project_names.busy && ws.project_list.title(&paths[0]) == Some("Studio editor")
    })
    .await;
    ws.read_with(win, |ws, cx| {
        for p in &paths {
            assert_eq!(ws.project_list.title(p), Some("Studio editor"));
        }
        assert!(ws
            .grouped_projects()
            .iter()
            .any(|g| g.label == "Studio editor" && g.members.len() == 2));
        assert_eq!(ws.matching_thread_items("Studio editor", cx).len(), 2);
    });
    launch::saved(&ws, win).await;
    launch::quit(&ws, win);
    let (ws, win) = launch::launch(&mut second_launch, &saved);
    win.update(|window, _| window.activate_window());
    win.simulate_resize(gpui::size(px(820.), px(640.)));
    ws.update_in(win, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Projects, cx);
        ws.settings_project_scope = paths[0].clone();
        ws.reveal_settings_row("settings-project-name".into(), cx);
    });
    click(win, "settings-project-name-field");
    win.simulate_keystrokes("cmd-a");
    win.simulate_keystrokes("backspace");
    win.simulate_keystrokes("enter");
    win.run_until_parked();
    ws.read_with(win, |ws, _| {
        assert_eq!(ws.project_list.title(&paths[0]), Some("Studio editor"))
    });
    assert!(
        win.debug_bounds("project-name-error").is_some(),
        "invalid input marked"
    );
    click(win, "settings-project-name-field");
    win.simulate_keystrokes("cmd-a");
    win.simulate_input("Editing");
    win.run_until_parked();
    assert!(
        win.debug_bounds("project-name-error").is_none(),
        "editing clears validation"
    );
    win.simulate_keystrokes("tab");
    win.condition(&ws, |ws, _| {
        ws.project_list.title(&paths[0]) == Some("Editing")
    })
    .await;
    ws.read_with(win, |ws, _| {
        assert_eq!(ws.project_list.title(&paths[0]), Some("Editing"));
        assert_eq!(ws.project_list.title(&paths[1]), Some("Studio editor"));
    });
    click(win, "settings-project-name-field");
    win.simulate_keystrokes("cmd-a");
    win.simulate_input("Unsubmitted draft");
    win.run_until_parked();
    names::rename(
        &saved,
        &Rename {
            expected: [(paths[0].clone(), Some("Editing".to_owned()))].into(),
            title: Some("Host edit".into()),
        },
        false,
    )
    .unwrap();
    ws.update_in(win, |ws, _, cx| {
        ws.apply_pending_project_names(names::pending(&saved).unwrap(), cx)
    });
    win.run_until_parked();
    win.simulate_keystrokes("tab");
    win.run_until_parked();
    ws.read_with(win, |ws, _| {
        assert_eq!(ws.project_list.title(&paths[0]), Some("Host edit"));
        assert!(ws
            .project_names
            .error
            .as_ref()
            .is_some_and(|error| error.contains("changed")));
    });
    launch::saved(&ws, win).await;
    ws.update_in(win, |ws, _, cx| {
        ws.reveal_settings_row("settings-project-name".into(), cx);
        cx.notify();
    });
    click(win, "settings-project-name-reset");
    win.condition(&ws, |ws, _| !ws.project_names.busy).await;
    ws.read_with(win, |ws, _| {
        assert!(
            ws.project_names.error.is_none(),
            "{:?}",
            ws.project_names.error
        )
    });
    ws.read_with(win, |ws, cx| {
        assert_eq!(ws.project_list.title(&paths[0]), None);
        assert!(ws
            .listed_projects()
            .iter()
            .any(|p| p.path == paths[0] && p.name == "one"));
        for p in &paths {
            assert!(ws
                .threads
                .iter()
                .any(|t| t.chat.read(cx).settings_project_path() == p));
        }
    });
    launch::saved(&ws, win).await;
}
