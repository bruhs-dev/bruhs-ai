use super::*;

fn row(ui: &Session<Sidebar>, index: usize) -> &Item {
    let Control::List { rows, .. } = &ui.node(LIST).expect("scheduled tasks").control else {
        panic!()
    };
    &rows.items()[index]
}

#[test]
fn scheduled_list_links_run_status_by_subscription_and_agent_without_exposing_private_run_text() {
    let host = Arc::new(Host::default());
    let mut data = fixture();
    *host.snapshot.lock().unwrap() = data.clone();
    let mut runs = host.runs(&data.agents[0].id).unwrap();
    let mut wrong_agent = runs[0].clone();
    wrong_agent.id = "different-run".into();
    wrong_agent.agent_id = "different-agent".into();
    wrong_agent.created_at = EpochMs::now();
    wrong_agent.status = RunStatus::Queued;
    runs[1].status = RunStatus::Queued;
    runs.insert(0, wrong_agent);
    data.runs = runs;
    *host.snapshot.lock().unwrap() = data;
    let ui = open(&host);
    let item = row(&ui, 0);
    let text = item.display_text(", ");
    assert!(
        text.contains("Check apples") && text.contains("Last run · Draft ready"),
        "{text}"
    );
    assert!(
        !text.contains("private") && !text.contains("orchard is ready") && !text.contains("Queued")
    );
}

#[test]
fn scheduled_menu_rejects_readonly_changes_and_stale_selection_before_opening_a_review() {
    let host = Arc::new(Host::default());
    *host.snapshot.lock().unwrap() = fixture();
    let mut reader = ui(&host, true);
    press(&mut reader, "settings-scheduled");
    finish(&mut reader);
    let first = row(&reader, 0).id;
    assert!(row(&reader, 0).checked.is_none());
    assert!(!reader.input(LIST, Input::ToggleCheck));
    assert!(!reader.input(LIST, Input::ContextMenu(first, "schedule-edit")));
    assert!(reader.input(LIST, Input::ContextMenu(first, "schedule-history")));
    finish(&mut reader);
    assert!(doc(&reader, "automation-detail").contains("orchard is ready"));
    assert!(reader.input("automation-history", Input::Cancel));
    assert_eq!(reader.take_focus(), Some(LIST));
    let mut owner = open(&host);
    let old = row(&owner, 0).id;
    press(&mut owner, "automation-reload");
    finish(&mut owner);
    assert!(!owner.input(LIST, Input::ContextMenu(old, "schedule-resume")));
    assert!(!owner.input(LIST, Input::Check(old, true)));
    let current = row(&owner, 0).id;
    assert!(!owner.input(LIST, Input::ContextMenu(current, "schedule-pause")));
    assert!(owner.input(LIST, Input::ContextMenu(current, "schedule-resume")));
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut owner, "automation-confirm");
    finish(&mut owner);
    assert!(owner.node("automation-form-error").is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn scheduled_list_row_menu_only_targets_the_selected_schedule_and_restores_the_right_row() {
    let host = Arc::new(Host::default());
    let mut data = fixture();
    let mut second = data.subscriptions[0].clone();
    second.id = "sibling".into();
    second.task_title = Some("Second harvest".into());
    second.instructions = "Only the second report".into();
    data.subscriptions.push(second);
    *host.snapshot.lock().unwrap() = data;
    let mut ui = open(&host);
    let second = row(&ui, 1).id;
    assert_eq!(
        row(&ui, 1).detail.as_deref(),
        Some("Only the second report")
    );
    assert!(ui.input(LIST, Input::ContextMenu(second, "schedule-edit")));
    finish(&mut ui);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.node(LIST).unwrap().selected, Some(second));
    assert!(ui.input(LIST, Input::ContextMenu(second, "schedule-delete")));
    assert!(doc(&ui, "automation-review-detail").contains("Second harvest"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn scheduled_menu_one_time_run_keeps_the_schedule_paused_and_rechecks_the_reviewed_version() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut ui = open(&host);
    let id = row(&ui, 0).id;
    assert!(ui.input(LIST, Input::ContextMenu(id, "schedule-run")));
    assert_eq!(ui.take_focus(), Some("automation-cancel"));
    assert!(doc(&ui, "automation-review-detail").contains("leave the schedule paused"));
    host.snapshot.lock().unwrap().subscriptions[0].instructions = "Other instructions".into();
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    assert!(ui.node("automation-form-error").is_some());
    *host.snapshot.lock().unwrap() = saved;
    press(&mut ui, "automation-confirm");
    assert!(!ui.input("automation-confirm", Input::Activate));
    finish(&mut ui);
    let task = row(&ui, 0);
    assert_eq!(task.checked, Some(false));
    assert_eq!(task.trailing.as_deref(), Some("Last run · Queued"));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[test]
fn scheduled_menu_keeps_webhook_and_disabled_parent_restrictions() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = false;
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut ui = open(&host);
    let old = row(&ui, 0).id;
    assert!(!ui.input(LIST, Input::ContextMenu(old, "schedule-run")));
    saved.sources[0].kind = SourceKind::Webhook;
    saved.subscriptions[0].webhook_prompt = Some("Review the matched changes".into());
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    saved.subscriptions[0].enabled = true;
    *host.snapshot.lock().unwrap() = saved;
    press(&mut ui, "automation-reload");
    finish(&mut ui);
    let task = row(&ui, 0);
    assert_eq!(task.detail.as_deref(), Some("Review the matched changes"));
    assert_eq!(task.footer.as_deref(), Some("Listening"));
    let id = task.id;
    assert!(!ui.input(LIST, Input::ContextMenu(id, "schedule-edit")));
    assert!(!ui.input(LIST, Input::ContextMenu(id, "schedule-run")));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}
