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

#[test]
fn scheduled_cards_reflow_prompt_and_keep_run_visible_across_resize() {
    struct Card(Rows);
    impl peel::App for Card {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).unwrap()
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let host = Arc::new(Host::default());
    let mut data = fixture();
    data.subscriptions[0].task_title = Some("Morning orchard report".into());
    let prompt = "Summarize yesterday’s harvest and flag any trees that need attention.";
    data.agents[0].instructions = prompt.into();
    *host.snapshot.lock().unwrap() = data.clone();
    data.runs = host.runs(&data.agents[0].id).unwrap();
    *host.snapshot.lock().unwrap() = data;
    let mut ui = open(&host);
    let key = row(&ui, 0).id;
    let mut heights = vec![];
    for width in [640., 1280., 640.] {
        ui.resize(width, 480.);
        let list = ui.node(LIST).unwrap();
        let Control::List { rows, .. } = &list.control else {
            panic!()
        };
        let height = rows
            .cell_height_at(0)
            .expect("Scheduled tasks need a measured row to keep prompt and last run visible");
        let card = Session::new(
            Card(rows.clone()),
            list.bounds.width - 56.,
            f64::from(height),
        );
        let title = card.node("schedule-title").unwrap().bounds;
        let content = card.node("schedule-prompt").unwrap();
        let timing = card.node("schedule-trigger").unwrap().bounds;
        let run = card.node("schedule-last-run").unwrap().bounds;
        assert!(title.width >= list.bounds.width - 88.);
        assert!(content.bounds.y >= title.y + title.height);
        assert!(timing.y >= content.bounds.y + content.bounds.height);
        assert!(run.y >= timing.y + timing.height);
        assert!(run.y + run.height <= f64::from(height));
        assert!(f64::from(height) <= list.bounds.height);
        let Control::Label { text, style, .. } = &content.control else {
            panic!()
        };
        assert_eq!(text, prompt);
        if width == 640. {
            let style = style.as_ref().unwrap();
            assert!(style.wrap_label && style.cell_lines.unwrap_or(0) > 1);
        }
        heights.push(height);
        assert_eq!(list.selected, Some(key));
        assert_eq!(row(&ui, 0).checked, Some(false));
        assert_eq!(
            row(&ui, 0).trailing.as_deref(),
            Some("Last run · Draft ready")
        );
    }
    assert!(heights[0] > heights[1] && heights[0] == heights[2]);
    assert!(ui.input(LIST, Input::ToggleCheck));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn scheduled_cards_preserve_read_only_history_and_remeasure_after_refresh() {
    let host = Arc::new(Host::default());
    *host.snapshot.lock().unwrap() = fixture();
    let mut reader = ui(&host, true);
    press(&mut reader, "settings-scheduled");
    finish(&mut reader);
    reader.resize(390., 720.);
    let height = |reader: &Session<Sidebar>| {
        let Control::List { rows, .. } = &reader.node(LIST).unwrap().control else {
            panic!()
        };
        assert!(!rows.items()[0].switch);
        assert!(rows.items()[0].checked.is_none());
        rows.cell_height_at(0)
            .expect("Read-only schedules should keep the task card layout")
    };
    let before = height(&reader);
    let old = row(&reader, 0).id;
    host.snapshot.lock().unwrap().agents[0].instructions =
        "Verify the new planting map. ".repeat(5);
    press(&mut reader, "automation-reload");
    finish(&mut reader);
    assert!(height(&reader) > before);
    assert_ne!(row(&reader, 0).id, old);
    assert!(!reader.input(LIST, Input::ToggleCheck));
    assert!(reader.input(LIST, Input::Extend));
    finish(&mut reader);
    assert!(doc(&reader, "automation-detail").contains("The orchard is ready."));
    press(&mut reader, "automation-back");
    assert_eq!(reader.take_focus(), Some(LIST));
    assert!(height(&reader) > before);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn scheduled_cards_give_wrapped_calendar_text_its_full_badge_height() {
    struct Badge(Rows);
    impl peel::App for Badge {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).unwrap()
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let host = Arc::new(Host::default());
    let mut data = fixture();
    data.sources[0].kind = SourceKind::Calendar {
        times: vec!["08:15".into(), "16:45".into()],
        weekdays: vec![1, 2, 3, 4, 5, 6],
        time_zone: "UTC".into(),
    };
    *host.snapshot.lock().unwrap() = data;
    let mut ui = open(&host);
    ui.resize(640., 480.);
    let list = ui.node(LIST).unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!()
    };
    let height = rows
        .cell_height_at(0)
        .expect("Scheduled tasks need a calendar badge");
    let card = Session::new(
        Badge(rows.clone()),
        list.bounds.width - 58.,
        f64::from(height),
    );
    let trigger = card.node("schedule-trigger").unwrap();
    assert_eq!(
        trigger.control.name(),
        "Mon, Tue, Wed, Thu, Fri, Sat at 08:15, 16:45 (UTC)"
    );
    assert!(
        trigger.bounds.height >= 32.,
        "Both lines of calendar text must fit the badge"
    );
    assert!(
        trigger.bounds.y + trigger.bounds.height <= card.node("schedule-state").unwrap().bounds.y
    );
}

#[test]
fn workflow_tabs_report_the_selected_page() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    for width in [1200., 390.] {
        ui.resize(width, 800.);
        for key in ["automation-tab-agents", "automation-tab-scheduled"] {
            press(&mut ui, key);
            let on: Vec<_> = ui
                .nodes()
                .iter()
                .filter(|n| n.key.starts_with("automation-tab-"))
                .filter(|n| n.control.toggled() == Some(true))
                .map(|n| n.key)
                .collect();
            assert_eq!(on, [key], "selected workflow tab");
        }
    }
}

#[test]
fn workflow_refresh_keeps_focus_through_a_load() {
    let host = Arc::new(Host::default());
    let mut ui = ui(&host, false);
    press(&mut ui, "settings-scheduled");
    for (moved, result) in [
        (None, None),
        (Some("automation-chat"), None),
        (None, Some("Synthetic failure")),
    ] {
        let key = ui.take_focus().unwrap();
        assert_eq!(key, "automation-reload");
        let enabled = |ui: &Session<Sidebar>| ui.node(key).unwrap().control.is_enabled();
        assert!(enabled(&ui), "focus landed on a disabled control");
        ui.set_focus(moved.or(Some(key)));
        press(&mut ui, key);
        if let Some(error) = result {
            assert_eq!(ui.take_requests().len(), 1, "one read at a time");
            ui.dispatch(edit(Edit::Loaded(Arc::new(service::Data {
                error: Some(error.into()),
                ..Default::default()
            }))));
        } else {
            finish(&mut ui);
        }
        assert_eq!(ui.take_focus(), None, "the load moved focus");
        assert!(enabled(&ui));
        press(&mut ui, key);
    }
}

#[test]
fn workflow_sidebar_rows_match_the_inbox_and_the_title_is_centered() {
    let host = Arc::new(Host::default());
    let ui = open(&host);
    let rows: Vec<_> = ui
        .nodes()
        .iter()
        .filter(|n| n.key.starts_with("automation-tab-"))
        .map(|n| n.bounds)
        .collect();
    assert!(rows.len() > 1);
    assert!(
        rows.iter().all(|r| (r.x, r.height) == (8., 30.)),
        "sidebar rows: {rows:?}"
    );
    assert!(rows.windows(2).all(|r| r[1].y - r[0].y == 34.));
    crate::appearance::tests::check_page_title(&ui.node("automation-heading").unwrap().control);
    let title = ui.node("automation-heading").unwrap().bounds;
    let chat = ui.node("automation-chat").unwrap().bounds;
    assert!(title.height < chat.height, "title fills the bar: {title:?}");
    assert_eq!(title.y * 2. + title.height, chat.y * 2. + chat.height);
}
