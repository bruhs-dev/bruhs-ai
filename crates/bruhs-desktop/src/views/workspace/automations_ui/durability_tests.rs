use super::{
    theme, AgentAccess, AgentDomain, AutomationState, DesktopState, SaveStatus, Workspace,
};
use gpui::AppContext;

#[gpui::test]
fn approval_starts_only_the_reviewed_workflow_not_a_newer_proposal(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.automation_state = AutomationState::default();
        for domain in [
            AgentDomain::Tasks,
            AgentDomain::Calendar,
            AgentDomain::Capture,
        ] {
            workspace
                .automation_state
                .permissions
                .set(domain, AgentAccess::Write, true);
        }
        workspace.preview_focus_automation(cx);
        let reviewed = workspace.automation_state.workflows[0].id.clone();
        workspace.preview_focus_automation(cx);
        workspace.start_reviewed_automation(&reviewed, cx);
        assert_eq!(workspace.automation_state.jobs.len(), 1);
        assert_eq!(workspace.automation_state.jobs[0].workflow_id, reviewed);
        assert_eq!(
            workspace.automation_state.workflows[1].status,
            bruhs_models::WorkflowStatus::Previewed
        );
    });
}

#[gpui::test]
fn unsaved_native_workflow_cannot_start_advance_or_undo(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.automation_state = AutomationState::default();
        workspace.work_items.clear();
        workspace.calendar_events.clear();
        workspace.captures.clear();
        for domain in [
            AgentDomain::Tasks,
            AgentDomain::Calendar,
            AgentDomain::Capture,
        ] {
            workspace
                .automation_state
                .permissions
                .set(domain, AgentAccess::Write, true);
        }
        workspace.preview_focus_automation(cx);
        workspace.save_status = SaveStatus::Saving;
        workspace.start_latest_automation(cx);
        assert!(workspace.automation_state.jobs.is_empty());

        workspace.save_status.finish(Ok(()));
        workspace.start_latest_automation(cx);
        let job_id = workspace.automation_state.jobs[0].id.clone();
        for status in [
            SaveStatus::Saving,
            SaveStatus::Failed("disk full".into()),
            SaveStatus::RecoveryRequired("corrupt original".into()),
            SaveStatus::Conflict,
        ] {
            workspace.save_status = status;
            workspace.run_latest_automation_step(cx);
            assert!(workspace.work_items.is_empty());
            assert_eq!(workspace.automation_state.jobs[0].next_step, 0);
        }

        workspace.save_status.finish(Ok(()));
        for _ in 0..3 {
            workspace.run_latest_automation_step(cx);
        }
        assert_eq!(workspace.automation_state.jobs[0].id, job_id);
        assert_eq!(workspace.automation_state.jobs[0].next_step, 3);
        let before = workspace.snapshot(cx);
        workspace.save_status = SaveStatus::Failed("disk full".into());
        workspace.rollback_latest_automation(cx);
        assert_eq!(workspace.work_items.len(), 1);
        assert_eq!(workspace.calendar_events.len(), 1);
        assert_eq!(workspace.captures.len(), 1);
        assert_eq!(workspace.automation_state, before.automation_state);
    });
}

#[gpui::test]
async fn stale_native_workspace_keeps_recovery_and_disables_retry(cx: &mut gpui::TestAppContext) {
    use std::{cell::RefCell, fs, rc::Rc};
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let cell = Rc::new(RefCell::new(None));
    let capture = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let first = cx.new(|cx| Workspace::new(window, cx));
        let stale = cx.new(|cx| Workspace::new(window, cx));
        *capture.borrow_mut() = Some((first, stale.clone()));
        bruhs_ui::Root::new(stale, window, cx)
    });
    let (first, stale) = cell.borrow().clone().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "bruhs-native-stale-ui-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("state.json");
    for workspace in [&first, &stale] {
        workspace.update_in(cx, |workspace, _, _| {
            workspace.persistence_test_path = Some(path.clone());
            workspace.automation_state = AutomationState::default();
        });
    }
    first.update_in(cx, |workspace, _, cx| {
        workspace.preview_focus_automation(cx)
    });
    cx.condition(&first, |workspace, _| workspace.save_status.is_saved())
        .await;
    let durable = fs::read(&path).unwrap();
    stale.update_in(cx, |workspace, _, cx| {
        workspace.preview_focus_automation(cx)
    });
    cx.condition(&stale, |workspace, _| {
        workspace.save_status == SaveStatus::Conflict
    })
    .await;
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-save-status").is_some());
    assert!(cx.debug_bounds("desktop-copy-recovery").is_some());
    assert!(cx.debug_bounds("desktop-retry-save").is_none());
    stale.update_in(cx, |workspace, _, cx| {
        assert_eq!(workspace.automation_state.workflows.len(), 1);
        workspace.persist_and_notify(cx);
        assert_eq!(workspace.save_status, SaveStatus::Conflict);
    });
    cx.run_until_parked();
    assert_eq!(fs::read(&path).unwrap(), durable);
    assert!(!path.with_file_name("state.json.bak").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[gpui::test]
async fn native_workflow_write_failure_then_retry_commits_record_and_checkpoint_together(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::{desktop_state_backup_path, load_desktop_state_from_path};
    use std::{cell::RefCell, fs, rc::Rc};

    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let cell = Rc::new(RefCell::new(None));
    let capture = cell.clone();
    let (_root, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *capture.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = cell.borrow().clone().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "bruhs-native-commit-{}",
        bruhs_models::Uuid::new_v4()
    ));
    let path = dir.join("state.json");
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.persistence_test_path = Some(path.clone());
        workspace.automation_state = AutomationState::default();
        workspace.work_items.clear();
        workspace.calendar_events.clear();
        workspace.captures.clear();
        for domain in [
            AgentDomain::Tasks,
            AgentDomain::Calendar,
            AgentDomain::Capture,
        ] {
            workspace
                .automation_state
                .permissions
                .set(domain, AgentAccess::Write, true);
        }
        workspace.preview_focus_automation(cx);
        assert_eq!(workspace.save_status, SaveStatus::Saving);
    });
    cx.condition(&workspace, |workspace, _| workspace.save_status.is_saved())
        .await;
    workspace.update_in(cx, |workspace, _, cx| workspace.start_latest_automation(cx));
    cx.condition(&workspace, |workspace, _| workspace.save_status.is_saved())
        .await;

    let durable_before = fs::read(&path).unwrap();
    let backup = desktop_state_backup_path(&path);
    let retained_backup = dir.join("retained-backup.json");
    fs::rename(&backup, &retained_backup).unwrap();
    fs::create_dir(&backup).unwrap();
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.run_latest_automation_step(cx);
        assert_eq!(workspace.work_items.len(), 1);
        assert_eq!(workspace.save_status, SaveStatus::Saving);
        // A double activation cannot create the next domain record.
        workspace.run_latest_automation_step(cx);
        assert_eq!(workspace.automation_state.jobs[0].next_step, 1);
    });
    cx.condition(&workspace, |workspace, _| {
        matches!(workspace.save_status, SaveStatus::Failed(_))
    })
    .await;
    assert_eq!(fs::read(&path).unwrap(), durable_before);
    workspace.update_in(cx, |workspace, _, cx| {
        workspace.run_latest_automation_step(cx);
        assert_eq!(workspace.automation_state.jobs[0].next_step, 1);
        workspace.active_view = super::AppView::Calendar;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-save-status").is_some());
    let copy = cx.debug_bounds("desktop-copy-recovery").unwrap();
    cx.simulate_click(copy.center(), gpui::Modifiers::default());
    let recovery = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    let recovery: super::PersistedWorkspaceState = serde_json::from_str(&recovery).unwrap();
    assert_eq!(recovery.work_items.len(), 1);
    assert_eq!(recovery.automation_state.jobs[0].next_step, 1);
    fs::remove_dir(&backup).unwrap();
    fs::rename(retained_backup, backup).unwrap();
    let retry = cx.debug_bounds("desktop-retry-save").unwrap();
    cx.simulate_click(retry.center(), gpui::Modifiers::default());
    cx.condition(&workspace, |workspace, _| workspace.save_status.is_saved())
        .await;
    let saved = load_desktop_state_from_path(&path).unwrap().unwrap();
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-save-status").is_none());
    assert_eq!(saved.work_items.len(), 1);
    assert_eq!(saved.automation_state.jobs[0].next_step, 1);
    workspace.update_in(cx, |workspace, _, _| {
        assert_eq!(saved.work_items[0].id, workspace.work_items[0].id);
        assert_eq!(saved.automation_state, workspace.automation_state);
    });
    fs::remove_dir_all(dir).unwrap();
}
