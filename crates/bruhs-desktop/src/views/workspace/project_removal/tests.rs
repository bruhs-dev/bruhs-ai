use super::super::tests::launch;
use super::*;
use ::core::prelude::v1::test;

#[gpui::test]
async fn checkout_removal_confirms_exact_threads_and_keeps_git_files(
    cx: &mut gpui::TestAppContext,
) {
    launch::init(cx);
    let mut next = cx.clone();
    let temp = bruhs_os::temp::tempdir().unwrap();
    let root = temp.path().join("editor");
    let sibling = temp.path().join("review");
    std::fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .status()
            .unwrap()
            .success())
    };
    git(&["init", "-q"]);
    git(&[
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=test@example.org",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-qm",
        "Initial",
    ]);
    git(&["worktree", "add", "--detach", sibling.to_str().unwrap()]);
    let managed = temp.path().join("topic");
    git(&["worktree", "add", "--detach", managed.to_str().unwrap()]);
    let file = managed.join("unsaved.txt");
    std::fs::write(&file, "uncommitted work").unwrap();
    let path = temp.path().join("desktop.json");
    let local = root.to_str().unwrap().to_owned();
    let review = sibling.to_str().unwrap().to_owned();
    let (ws, win) = launch::launch(cx, &path);
    win.update(|w, _| w.activate_window());
    win.simulate_resize(gpui::size(px(1040.), px(820.)));
    let (archived, keep) = ws.update_in(win, |ws, w, cx| {
        ws.cleanup_deleted_worktrees = true;
        let new = |ws: &mut Workspace, p: &str, w: &mut Window, cx: &mut Context<'_, Workspace>| {
            ws.create_project_thread(
                DesktopProjectLocation {
                    path: p.into(),
                    name: "Editor".into(),
                },
                w,
                cx,
            );
            ws.active_thread_id.clone().unwrap()
        };
        let archived = new(ws, &local, w, cx);
        ws.active_thread().unwrap().chat.update(cx, |chat, _| {
            chat.worktree_path = Some(managed.to_str().unwrap().into());
            chat.project_settings_root = Some(local.clone());
        });
        ws.archive_thread(&archived, cx);
        new(ws, &local, w, cx);
        let keep = new(ws, &review, w, cx);
        ws.project_list.set_title(&local, Some("My editor"));
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Projects, cx);
        ws.settings_project_scope = local.clone();
        ws.reveal_settings_row("settings-remove-checkout-row".into(), cx);
        (archived, keep)
    });
    launch::saved(&ws, win).await;
    let click = |ws: &Entity<Workspace>, win: &mut gpui::VisualTestContext| {
        win.run_until_parked();
        ws.update_in(win, |ws, _, cx| {
            let bottom = -ws.settings_scroll.max_offset().y;
            ws.settings_scroll.set_offset(gpui::point(px(0.), bottom));
            cx.notify();
        });
        win.run_until_parked();
        let b = win
            .debug_bounds("settings-remove-checkout")
            .expect("visible checkout action");
        win.simulate_click(b.center(), Default::default());
        win.run_until_parked();
        assert!(
            win.debug_bounds("bruhs-prompt").is_some(),
            "remove button bounds {b:?}"
        );
    };
    click(&ws, win);
    super::super::tests::click_prompt_button(win, 0);
    win.run_until_parked();
    ws.read_with(win, |ws, _| {
        assert!(ws.archived_threads.iter().any(|t| t.id() == archived))
    });
    click(&ws, win);
    ws.update_in(win, |ws, w, cx| {
        ws.create_project_thread(
            DesktopProjectLocation {
                path: local.clone(),
                name: "Editor".into(),
            },
            w,
            cx,
        );
    });
    super::super::tests::click_prompt_button(win, 1);
    win.run_until_parked();
    ws.read_with(win, |ws, _| {
        assert!(ws.removal_error().unwrap().contains("changed"))
    });
    launch::saved(&ws, win).await;
    launch::quit(&ws, win);
    let (ws, win) = launch::launch(&mut next, &path);
    win.update(|w, _| w.activate_window());
    win.simulate_resize(gpui::size(px(820.), px(640.)));
    ws.update_in(win, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Projects, cx);
        ws.settings_project_scope = local.clone();
        ws.reactive_automations.update(cx, |panel, _| {
            let offline = "http://127.0.0.1:9";
            panel.set_delivery_test_client(ServerClient::new(offline, offline).unwrap());
        });
        ws.reveal_settings_row("settings-remove-checkout-row".into(), cx);
    });
    click(&ws, win);
    super::super::tests::click_prompt_button(win, 1);
    win.condition(&ws, |ws, _| !ws.removal.busy).await;
    ws.read_with(win, |ws, cx| {
        assert!(ws.removal_error().is_none(), "{:?}", ws.removal_error());
        assert!(!ws.archived_threads.iter().any(|t| t.id() == archived));
        assert!(ws.threads.iter().any(|t| t.id == keep));
        assert!(ws
            .threads
            .iter()
            .all(|t| t.chat.read(cx).settings_project_path() != local));
        assert!(ws.listed_projects().iter().all(|p| p.path != local));
        assert!(ws.project_list.title(&local).is_none());
        assert!(ws.pending_scratch_cleanups.is_empty());
    });
    launch::saved(&ws, win).await;
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains(&archived) && saved.contains(&keep));
    assert_eq!(std::fs::read_to_string(file).unwrap(), "uncommitted work");
    git(&[
        "-C",
        managed.to_str().unwrap(),
        "rev-parse",
        "--is-inside-work-tree",
    ]);
    assert!(root.join(".git").exists() && sibling.join(".git").exists());
}
