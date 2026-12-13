use super::*;
use crate::views::workspace::{KnowledgeLinkKind, OpenChatView, OpenTasksView};

#[gpui::test]
fn project_picker_connects_chat_tasks_and_knowledge_without_retargeting_a_thread(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    let id = workspace.update_in(cx, |ws, window, cx| {
        ws.select_thread_by_id(&code, cx);
        ws.open_tasks_view(&OpenTasksView, window, cx);
        let id = ws.selected_project_id.clone().unwrap();
        assert_eq!(ws.project_list.project_path(&id), Some("/tmp/alpha"));
        ws.open_task_create(window, cx);
        assert_eq!(ws.task_create_project_id.as_ref(), Some(&id));
        ws.task_create_title_input.update(cx, |input, cx| {
            input.set_value("Review changes", window, cx)
        });
        ws.create_task_from_title_input(window, cx);
        assert_eq!(ws.filtered_work_items().count(), 1);
        assert_eq!(ws.work_items[0].project_id.as_ref(), Some(&id));
        ws.delete_project_by_id(&id, cx);
        assert_eq!(ws.work_items.len(), 1);
        id
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, project_row_debug_selector(&id));
    assert_no_rendered_bounds(cx, project_delete_debug_selector(&id));
    click_debug_selector(cx, "desktop-choose-workspace-project");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.project_picker_visible());
        ws.apply_thread_project(
            Some(DesktopProjectLocation {
                path: "/tmp/other".into(),
                name: "Other".into(),
            }),
            window,
            cx,
        );
        assert_eq!(ws.active_view, AppView::Tasks);
        assert_eq!(ws.active_thread_id.as_ref(), Some(&code));
        assert_eq!(ws.active_thread().unwrap().project_path, "/tmp/alpha");
        assert_eq!(ws.filtered_work_items().count(), 0);
        ws.select_thread_by_id(&general, cx);
        assert!(ws.selected_project_id.is_none());
        ws.select_project(Some(id.clone()), cx);
        ws.open_chat_view(&OpenChatView, window, cx);
        assert_eq!(ws.active_thread_id.as_ref(), Some(&code));
        ws.open_knowledge_view(window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-project-new-document");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, cx| {
        let link = &ws.knowledge_documents[0].links[0];
        assert_eq!(link.kind, KnowledgeLinkKind::Project);
        assert_eq!(link.target_id, id);
        ws.project_list.set_title("/tmp/alpha", Some("Renamed"));
        ws.sync_project_records();
        assert_eq!(ws.selected_project_name(), "Renamed");
        assert_eq!(ws.knowledge_documents[0].links[0].label, "Renamed");
        let json = serde_json::to_vec(&ws.snapshot(cx)).unwrap();
        let state: PersistedWorkspaceState = serde_json::from_slice(&json).unwrap();
        assert_eq!(
            state.project_list.project_id("/tmp/alpha"),
            Some(id.as_str())
        );
        assert_eq!(state.work_items[0].project_id.as_ref(), Some(&id));
        assert_eq!(state.knowledge_documents[0].links[0].target_id, id);
        ws.detach_project("/tmp/alpha");
        assert!(ws.project_list.project_path(&id).is_none());
        assert!(ws.projects.iter().any(|p| p.id == id));
        assert_eq!(ws.work_items[0].project_id.as_ref(), Some(&id));
        assert_eq!(ws.knowledge_documents[0].links[0].target_id, id);
    });
}

#[gpui::test]
fn project_migration_keeps_personal_and_same_named_checkouts_distinct(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, _, cx| {
        ws.projects = vec![DesktopProject {
            id: "personal".into(),
            name: "demo".into(),
        }];
        ws.project_list = serde_json::from_value(serde_json::json!({
            "entries": [
                {"path":"/a/src/demo","name":"demo","created":1,"last_message":null},
                {"path":"/b/src/demo","name":"demo","created":2,"last_message":null}
            ]
        }))
        .unwrap();
        ws.active_project = Some(DesktopProjectLocation {
            path: "/b/src/demo".into(),
            name: "demo".into(),
        });
        ws.restore_project_list(cx);
        ws.restore_project_list(cx);
        let a = ws
            .project_list
            .project_id("/a/src/demo")
            .unwrap()
            .to_owned();
        let b = ws
            .project_list
            .project_id("/b/src/demo")
            .unwrap()
            .to_owned();
        assert_ne!(a, b);
        assert_eq!(ws.projects.len(), 3);
        assert_ne!(ws.projects[1].name, ws.projects[2].name);
        assert_eq!(ws.selected_project_id.as_ref(), Some(&b));
        ws.select_project(Some(a), cx);
        assert_eq!(ws.whiteboard_project(cx), "/a/src/demo");
        ws.select_project(Some("personal".into()), cx);
        assert!(ws.active_project.is_none());
        assert!(ws.selected_checkout().is_none());
    });
}

#[gpui::test]
fn project_workbench_filter_encodes_the_folder_in_the_fragment(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let path = "/tmp/Tea & Coffee #1+雪";
    workspace.update_in(cx, |ws, window, cx| {
        let project = DesktopProjectLocation {
            path: path.into(),
            name: "Tea".into(),
        };
        ws.active_project = Some(project.clone());
        ws.remember_project(project, cx);
        ws.activate_sidebar_view(AppView::Workbench, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, cx| {
        let url = ws
            .workbench_panel
            .as_ref()
            .unwrap()
            .read(cx)
            .current_url(cx)
            .unwrap();
        let url = reqwest::Url::parse(&url).unwrap();
        assert!(url.query().is_none());
        assert_eq!(
            url.fragment(),
            Some("project=%2Ftmp%2FTea+%26+Coffee+%231%2B%E9%9B%AA")
        );
    });
}

#[gpui::test]
fn project_task_links_restore_the_folder_and_clear_hidden_filters(cx: &mut gpui::TestAppContext) {
    use crate::views::workspace::tasks_sidebar_ui::TaskView;
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_thread_by_id(&code, cx);
        let id = ws.selected_project_id.clone().unwrap();
        let mut task = work_item("unifiedneedle", DesktopWorkItemStatus::Todo);
        task.project_id = Some(id.clone());
        ws.work_items = vec![task];
        for via_search in [false, true] {
            ws.create_project(cx);
            ws.select_task_view(TaskView::WaitingOn, cx);
            if via_search {
                let hit = ws.universal_search("unifiedneedle", cx).1.pop().unwrap();
                ws.open_universal_search_hit(hit, window, cx);
            } else {
                ws.open_calendar_task("unifiedneedle", window, cx);
            }
            assert_eq!(ws.selected_project_id.as_ref(), Some(&id));
            assert_eq!(ws.filtered_work_items().count(), 1);
            assert_eq!(ws.active_project.as_ref().unwrap().path, "/tmp/alpha");
            assert_eq!(ws.selected_work_item_id.as_deref(), Some("unifiedneedle"));
        }
    });
}

#[gpui::test]
fn personal_project_tools_do_not_use_a_background_chat_folder(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, _, cx| {
        ws.select_thread_by_id(&code, cx);
        ws.active_view = AppView::Tasks;
        ws.create_project(cx);
        assert_eq!(ws.whiteboard_project(cx), "");
        assert!(ws.active_settings_project(cx).is_none());
        assert!(ws.tool_project().is_none());
    });
}
