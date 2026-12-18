use super::*;

#[cfg(target_os = "macos")]
#[gpui::test]
fn browser_link_target_and_search_engine_reach_the_live_preview(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::super::SettingsSection::Browser, cx);
        workspace.select_settings_option("settings-browser-search-engine", "brave", window, cx);
        workspace.select_settings_option("settings-browser-zoom", "125", window, cx);
        workspace.select_settings_option("settings-browser-appearance", "dark", window, cx);
        workspace.select_settings_option("settings-browser-link-target", "app", window, cx);
        let saved = workspace
            .snapshot(cx)
            .browser_preferences
            .expect("browser settings saved");
        assert_eq!(saved.zoom_percent, 125);
        assert_eq!(saved.appearance.key(), "dark");
        assert_eq!(
            saved.address("rust borrow").as_deref(),
            Some("https://search.brave.com/search?q=rust%20borrow")
        );
        workspace.close_transient_surfaces();
        workspace.open_web_link(
            &bruhs_ui::text::OpenWebLink("https://example.org/docs".into()),
            window,
            cx,
        );
        assert!(workspace.preview_panel_visible);
        assert_eq!(
            workspace.preview_panel.read(cx).url(),
            Some("https://example.org/docs")
        );
    });
}

#[gpui::test]
fn scheduled_task_link_opens_its_saved_thread_with_an_empty_recent_history(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        crew::{BruhState, BruhStatus},
        ids::ThreadId,
        reactive::{SourceKind, TaskConversation},
    };
    let thread = ThreadId::new_v4();
    let (workspace, cx, panel) =
        scheduled_task_workspace_with(cx, SourceKind::Webhook, |snapshot| {
            snapshot.subscriptions[0].task_conversation = TaskConversation::Continue;
            snapshot.task_threads.insert("task".into(), thread.clone());
            snapshot.bruhs.push(BruhState {
                agent_id: "agent".into(),
                name: "Release assistant".into(),
                look: Default::default(),
                status: BruhStatus::Asleep,
                access: Default::default(),
                effort: None,
                next_wake_ms: None,
                unread: 0,
                computer: false,
                vault: Vec::new(),
                apps: Vec::new(),
                mail: Vec::new(),
            });
        });
    click_debug_selector(cx, "settings-enable-task-task");
    cx.simulate_keystrokes("shift-tab enter");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "task-thread-header");
    cx.simulate_input("Inspect the report");
    super::super::keys::press(cx, "enter");
    panel.read_with(cx, |panel, _| {
        assert_eq!(
            panel.sent_for_test().last(),
            Some(&bruhs_models::reactive::ReactiveCommand::ChatInTaskThread {
                task_id: "task".into(),
                thread_id: thread.clone(),
                message: "Inspect the report".into(),
            })
        );
    });
    workspace.update_in(cx, |ws, window, cx| {
        assert!(!ws.settings_visible());
        assert_eq!(ws.snapshot(cx).task_thread_view.unwrap().thread_id, thread);
        assert_eq!(panel.read(cx).task_thread().unwrap().thread_id, thread);
        ws.activate_sidebar_view(
            AppView::Bruh {
                agent_id: "agent".into(),
            },
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "task-thread-header");
    assert_rendered_bounds(cx, "desktop-bruh-header");
}

#[gpui::test]
fn scheduled_thread_delete_requires_confirmation_and_returns_to_settings_after_success(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        crew::{BruhState, BruhStatus},
        ids::ThreadId,
        reactive::{ReactiveCommand, SourceKind, TaskConversation},
    };
    let thread = ThreadId::new_v4();
    let (workspace, cx, panel) = scheduled_task_workspace_with(cx, SourceKind::Webhook, |s| {
        s.can_delete_task_threads = true;
        s.subscriptions[0].task_conversation = TaskConversation::Continue;
        let mut other = s.subscriptions[0].clone();
        other.id = "other".into();
        other.task_title = Some("Evening".into());
        s.subscriptions.push(other);
        for task in ["task", "other"] {
            s.task_threads.insert(task.into(), thread.clone());
        }
        s.bruhs.push(BruhState {
            agent_id: "agent".into(),
            name: "Release assistant".into(),
            status: BruhStatus::Asleep,
            look: Default::default(),
            access: Default::default(),
            effort: None,
            next_wake_ms: None,
            unread: 0,
            computer: false,
            vault: Vec::new(),
            apps: Vec::new(),
            mail: Vec::new(),
        });
    });
    click_debug_selector(cx, "task-open-thread-task");
    click_debug_selector(cx, "task-thread-actions");
    super::super::keys::press(cx, "escape");
    assert_no_rendered_bounds(cx, "task-thread-delete");
    super::super::keys::press(cx, "enter");
    assert_rendered_bounds(cx, "task-thread-delete");
    super::super::keys::press(cx, "enter");
    click_prompt_button(cx, 0);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "task-thread-header");
    panel.read_with(cx, |p, _| assert!(p.sent_for_test().is_empty()));
    let expected = ReactiveCommand::DeleteTaskThread {
        thread_id: thread.clone(),
        linked_tasks: ["task".to_string(), "other".to_string()]
            .into_iter()
            .collect(),
    };
    click_debug_selector(cx, "task-thread-actions");
    click_debug_selector(cx, "task-thread-delete");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    panel.read_with(cx, |p, _| {
        assert_eq!(p.sent_for_test(), std::slice::from_ref(&expected))
    });
    panel.update(cx, |p, cx| p.answer_last_for_test(Default::default(), cx));
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-dialog");
    assert_rendered_bounds(cx, "scheduled-tasks-empty");
    workspace.read_with(cx, |w, _| assert!(w.task_thread_view.is_none()));
}

#[gpui::test]
fn scheduled_destination_search_selects_a_project_thread_and_preserves_its_agent(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        ids::ThreadId,
        reactive::{ReactiveCommand, SourceKind, TaskConversation},
    };
    let target = ThreadId::new_v4();
    let (_, cx, panel) =
        scheduled_task_workspace_with(cx, SourceKind::Schedule { every_ms: 60_000 }, |snapshot| {
            snapshot.selected_task_threads = Some(Default::default());
            snapshot.subscriptions[0].task_conversation = TaskConversation::Continue;
            for (id, project) in [("same", "/repo"), ("foreign", "/other")] {
                let mut agent = snapshot.agents[0].clone();
                agent.id = id.into();
                agent.project_path = project.into();
                agent.model = "claude-sonnet-4-6".into();
                let mut sub = snapshot.subscriptions[0].clone();
                sub.agent_id = id.into();
                sub.id = id.into();
                sub.task_title = Some(format!("{id} release audit"));
                snapshot.agents.push(agent);
                snapshot.subscriptions.push(sub);
                snapshot.task_threads.insert(
                    id.into(),
                    if id == "same" {
                        target.clone()
                    } else {
                        ThreadId::new_v4()
                    },
                );
            }
        });
    cx.simulate_resize(gpui::size(px(1040.), px(860.)));
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let trigger = rendered_bounds(cx, "task-destination-thread");
    cx.simulate_event(gpui::ScrollEvent {
        position: scroll.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(
            px(0.),
            scroll.center().y - trigger.center().y,
        )),
        ..Default::default()
    });
    cx.run_until_parked();
    click_debug_selector(cx, "task-destination-thread");
    cx.simulate_input("foreign");
    assert!(cx
        .debug_bounds("task-destination-thread-option-destination-0")
        .is_none());
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("release audit");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "task-destination-thread-option-destination-0");
    assert!(cx
        .debug_bounds("task-destination-thread-option-destination-1")
        .is_none());
    super::super::keys::press(cx, "enter");
    assert!(cx.debug_bounds("task-destination-thread-list").is_none());
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::SaveScheduledTask {
            automation,
            destination,
            ..
        }) = p.sent_for_test().last()
        else {
            panic!("missing task save")
        };
        assert_eq!(
            destination.as_ref(),
            Some(&bruhs_models::reactive::TaskDestinationEdit::Existing {
                thread_id: target.clone()
            })
        );
        assert_eq!(automation.agent.id, "same");
        assert_eq!(automation.agent.model, "claude-sonnet-4-6");
        assert_eq!(automation.agent.instructions, "Summarize changes");
        assert!(automation.subscription.instructions.contains("Summarize"));
    });
}

#[gpui::test]
fn scheduled_tasks_manage_the_selected_subscription(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{ReactiveChange, ReactiveCommand, SourceKind};
    let (workspace, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Schedule {
            every_ms: 86_400_000,
        },
    );
    for (width, stacked) in [(820., true), (1040., false)] {
        cx.simulate_resize(gpui::size(px(width), px(820.)));
        cx.run_until_parked();
        let title = rendered_bounds(cx, "scheduled-task-name-task");
        let actions = rendered_bounds(cx, "task-actions-task");
        if stacked {
            assert!(actions.top() > title.bottom());
            assert!(actions.left() < title.right());
        } else {
            assert!(actions.left() > title.right());
        }
    }
    click_debug_selector(cx, "settings-enable-task-task");
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(), Some(ReactiveCommand::SetAutomationEnabled { id, enabled:false }) if id=="task")));
    click_debug_selector(cx, "task-actions-task");
    super::super::keys::press(cx, "down");
    super::super::keys::press(cx, "enter");
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(), Some(ReactiveCommand::RunScheduledTask { id, .. }) if id == "task")));
    assert!(cx.debug_bounds("scheduled-task-actions-menu").is_none());
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Delete");
    workspace.update_in(cx, |ws, _, cx| {
        ws.set_settings_section(super::super::super::SettingsSection::Notifications, cx);
        ws.set_settings_section(super::super::super::SettingsSection::ScheduledTasks, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("schedule-delete-confirm").is_none());
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Delete");
    super::super::keys::press(cx, "enter"); // Cancel has initial focus.
    cx.run_until_parked();
    panel.read_with(cx, |p, _| assert_eq!(p.sent_for_test().len(), 2));
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Delete");
    click_debug_selector(cx, "schedule-delete-confirm");
    cx.run_until_parked();
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(), Some(ReactiveCommand::Apply {change:ReactiveChange::DeleteSubscription { id }}) if id=="task")));
    click_debug_selector(cx, "reactive-New task");
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-schedule-fields-calendar").is_some());
    // All modes share one segmented control. The arrow keys move and choose.
    cx.simulate_resize(gpui::size(px(1040.), px(960.)));
    cx.run_until_parked();
    let first = rendered_bounds(cx, "task-schedule-type-0");
    assert!(rendered_bounds(cx, "scheduled-task-dialog-scroll").contains(&first.center()));
    let last = rendered_bounds(cx, "task-schedule-type-3");
    assert_eq!(first.top(), last.top());
    click_debug_selector(cx, "task-schedule-type-0");
    assert!(cx.debug_bounds("task-schedule-fields-calendar").is_some());
    super::super::keys::press(cx, "right");
    assert!(cx.debug_bounds("task-schedule-fields-once").is_some());
    super::super::keys::press(cx, "right");
    assert!(cx.debug_bounds("task-schedule-fields-schedule").is_some());
    click_debug_selector(cx, "task-schedule-type-3");
    assert!(cx.debug_bounds("task-schedule-days").is_none());
    super::super::keys::press(cx, "home");
    assert!(cx.debug_bounds("task-schedule-days").is_some());
    assert!(cx
        .debug_bounds("reactive-A command reports a change")
        .is_none());
    let dialog = rendered_bounds(cx, "scheduled-task-dialog");
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let submit = rendered_bounds(cx, "reactive-Create task");
    assert!(submit.top() >= scroll.bottom() && submit.bottom() <= dialog.bottom());
    cx.simulate_event(gpui::ScrollEvent {
        position: scroll.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-300.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(rendered_bounds(cx, "reactive-Create task"), submit);
    // Walking backwards through the first input wraps to the footer.
    let (start, _) = workspace.update_in(cx, |ws, _, cx| ws.active_modal_focus_bounds(cx));
    for key in ["shift-tab", "shift-tab", "tab", "tab"] {
        cx.simulate_keystrokes(key);
        assert!(
            cx.update(|window, cx| start.contains_focused(window, cx)),
            "{key} kept focus inside the task dialog"
        );
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("scheduled-task-dialog").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
    super::super::keys::press(cx, "enter");
    assert!(
        cx.debug_bounds("reactive-Create task").is_some(),
        "focus returns to New task"
    );
    click_debug_selector(cx, "reactive-Cancel");
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    assert!(cx.debug_bounds("reactive-Save task").is_some());
    click_debug_selector(cx, "scheduled-task-close");
    super::super::keys::press(cx, "enter");
    assert!(
        cx.debug_bounds("scheduled-task-actions-menu").is_some(),
        "focus returns to the row’s action button"
    );
    super::super::keys::press(cx, "enter");
    assert!(
        cx.debug_bounds("reactive-Save task").is_some(),
        "the menu focuses Edit"
    );
    click_debug_selector(cx, "reactive-Cancel");
    workspace.update_in(cx, |w, window, cx| {
        w.select_settings_option("settings-project-defaults-scope", "/other", window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-actions-task").is_none());
    assert!(cx.debug_bounds("scheduled-tasks-empty").is_some());
    workspace.update_in(cx, |w, window, cx| {
        w.select_settings_option("settings-project-defaults-scope", "/repo", window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-actions-task").is_some());
    click_debug_selector(cx, "reactive-New task");
    click_debug_selector(cx, "reactive-Create task");
    assert!(cx.debug_bounds("task-save-error").is_some());
    let dialog = rendered_bounds(cx, "scheduled-task-dialog");
    let outside = gpui::point(dialog.left() - px(2.), dialog.center().y);
    cx.simulate_click(outside, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("scheduled-task-dialog").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());

    workspace.update_in(cx, |w, _, cx| {
        w.recent_projects
            .push(super::super::super::DesktopProjectLocation {
                name: "Research".into(),
                path: "/other/research".into(),
            });
        w.project_defaults
            .entry("/other/research".into())
            .or_default()
            .model = Some("gpt-6-luna".into());
        cx.notify();
    });
    click_debug_selector(cx, "reactive-New task");
    cx.simulate_input("Daily research");
    click_debug_selector(cx, "scheduled-task-prompt");
    cx.simulate_input("Summarize today's changes.");
    reveal_task_field(cx, "task-project");
    click_debug_selector(cx, "task-project");
    assert!(cx.debug_bounds("task-project-list").is_some());
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("task-project-list").is_none(),
        "Tab dismisses the project list"
    );
    assert!(cx.debug_bounds("scheduled-task-dialog").is_some());
    click_debug_selector(cx, "task-project");
    cx.simulate_input("research");
    cx.run_until_parked();
    assert!(cx
        .debug_bounds("task-project-option-/other/research")
        .is_some());
    assert!(cx.debug_bounds("task-project-option-/repo").is_none());
    super::super::keys::press(cx, "enter");
    reveal_task_field(cx, "task-schedule-days-0");
    for day in [
        "task-schedule-days-0",
        "task-schedule-days-1",
        "task-schedule-days-2",
        "task-schedule-days-3",
        "task-schedule-days-4",
    ] {
        click_debug_selector(cx, day);
    }
    reveal_task_field(cx, "schedule-task-enabled");
    click_debug_selector(cx, "schedule-task-enabled");
    click_debug_selector(cx, "reactive-Create task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::SaveScheduledTask { automation, enabled: false, .. }) = p.sent_for_test().last() else {
            panic!("expected the task to be saved");
        };
        assert_eq!(automation.agent.project_path, "/other/research");
        assert_eq!(automation.agent.model, "gpt-6-luna");
        assert_eq!(automation.agent.name, "Daily research");
        assert_eq!(automation.subscription.task_title.as_deref(), Some("Daily research"));
        assert!(matches!(&automation.source.kind, SourceKind::Calendar {weekdays, ..} if weekdays == &[5]));
    });
}

#[gpui::test]
fn scheduled_time_picker_edits_the_first_run_in_its_saved_zone(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{ReactiveChange, ReactiveCommand, SourceKind};
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Calendar {
            times: vec!["13:22".into(), "17:40".into()],
            weekdays: vec![1, 4],
            time_zone: "Europe/Paris".into(),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(false));
    cx.simulate_resize(gpui::size(px(820.), px(640.)));
    cx.run_until_parked();
    open_task_timing(cx);
    super::super::keys::press(cx, "down");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "schedule-datetime-popup");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    super::super::keys::press(cx, "enter");
    super::super::keys::press(cx, "down");
    super::super::keys::press(cx, "right");
    super::super::keys::press(cx, "down");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "schedule-period");
    super::super::keys::press(cx, "home");
    super::super::keys::press(cx, "enter");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    super::super::keys::press(cx, "enter");
    assert_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "schedule-picker-toggle");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |panel, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected an edited task")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Calendar {
                times: vec!["02:23".into(), "17:40".into()],
                weekdays: vec![1, 4],
                time_zone: "Europe/Paris".into(),
            }
        );
    });
}

#[gpui::test]
fn scheduled_inline_fields_preserve_invalid_parts_and_edit_the_saved_minute(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        reactive::{ReactiveChange, ReactiveCommand, SourceKind},
        EpochMs,
    };
    let instant = |month, day, hour, minute| {
        EpochMs::new(
            bruhs_time::DateTime::new(2032, month, day, hour, minute, 0)
                .expect("a valid date")
                .in_local()
                .single()
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Once {
            due_at: instant(1, 31, 23, 59),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(false));
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    open_task_timing(cx);
    click_debug_selector(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-segment-month");
    super::super::keys::press(cx, "up");
    click_debug_selector(cx, "reactive-Save task");
    assert_rendered_bounds(cx, "task-save-error");
    panel.read_with(cx, |p, _| assert!(p.sent_for_test().is_empty()));

    click_debug_selector(cx, "schedule-segment-day");
    super::super::keys::press(cx, "up");
    click_debug_selector(cx, "schedule-segment-hour");
    super::super::keys::press(cx, "up");
    super::super::keys::press(cx, "right");
    super::super::keys::press(cx, "up");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    super::super::keys::press(cx, "p");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = p.sent_for_test().last()
        else {
            panic!("expected saved schedule")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Once {
                due_at: instant(2, 1, 12, 0)
            }
        );
    });
}

#[gpui::test]
fn scheduled_inline_time_accepts_digits_and_preserves_typed_additional_times(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::reactive::{ReactiveChange, ReactiveCommand, SourceKind};
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Calendar {
            times: vec!["09:45".into()],
            weekdays: vec![3],
            time_zone: "Europe/Paris".into(),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(true));
    cx.simulate_resize(gpui::size(px(820.), px(640.)));
    cx.run_until_parked();
    open_task_timing(cx);
    click_debug_selector(cx, "schedule-picker-toggle");
    assert_no_rendered_bounds(cx, "schedule-segment-am/pm");
    click_debug_selector(cx, "schedule-segment-hour");
    for key in ["1", "7", "3", "2"] {
        super::super::keys::press(cx, key);
    }
    click_debug_selector(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-entry-mode");
    assert_no_rendered_bounds(cx, "schedule-segmented-field");
    cx.simulate_keystrokes("end");
    cx.simulate_input(", 19:15");
    cx.run_until_parked();
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = p.sent_for_test().last()
        else {
            panic!("expected saved calendar")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Calendar {
                times: vec!["17:32".into(), "19:15".into()],
                weekdays: vec![3],
                time_zone: "Europe/Paris".into()
            }
        );
    });
}

#[gpui::test]
fn scheduled_date_picker_steps_months_and_saves_the_local_instant(cx: &mut gpui::TestAppContext) {
    use bruhs_models::{
        reactive::{ReactiveChange, ReactiveCommand, SourceKind},
        EpochMs,
    };
    let instant = |month, day, hour, minute| {
        EpochMs::new(
            bruhs_time::DateTime::new(2032, month, day, hour, minute, 0)
                .expect("a valid date")
                .in_local()
                .single()
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Once {
            due_at: instant(1, 31, 12, 30),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(true));
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    open_task_timing(cx);
    assert_no_rendered_bounds(cx, "schedule-period");
    click_debug_selector(cx, "schedule-select-month");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "schedule-datetime-popup");
    assert_no_rendered_bounds(cx, "schedule-months");
    click_debug_selector(cx, "schedule-select-month");
    click_debug_selector(cx, "schedule-next-year");
    click_debug_selector(cx, "schedule-month-2");
    assert_rendered_bounds(cx, "desktop-date-picker-day-2033-02-28");
    click_debug_selector(cx, "schedule-select-month");
    click_debug_selector(cx, "schedule-previous-year");
    click_debug_selector(cx, "schedule-month-1");
    click_debug_selector(cx, "desktop-date-picker-next");
    click_debug_selector(cx, "desktop-date-picker-day-2032-02-29");
    super::super::keys::press(cx, "right");
    assert_rendered_bounds(cx, "desktop-date-picker-day-2032-03-01");
    let minutes = rendered_bounds(cx, "schedule-minutes");
    let choice = rendered_bounds(cx, "schedule-minutes-32");
    assert!(
        minutes.contains(&choice.center()),
        "minute option {choice:?} must be visible inside {minutes:?}"
    );
    click_debug_selector(cx, "schedule-minutes-32");
    super::super::keys::press(cx, "enter");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |panel, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected an edited task")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Once {
                due_at: instant(3, 1, 12, 32)
            }
        );
    });
}

#[gpui::test]
fn scheduled_date_picker_can_clear_and_choose_today(cx: &mut gpui::TestAppContext) {
    use bruhs_models::{
        reactive::{ReactiveChange, ReactiveCommand, SourceKind},
        EpochMs,
    };
    use bruhs_time::{Timestamp, Zoned};
    let instant = bruhs_time::DateTime::new(2032, 1, 12, 8, 11, 0)
        .expect("a valid date")
        .in_local()
        .single()
        .unwrap();
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Once {
            due_at: EpochMs::new(instant.as_millis()).unwrap(),
        },
    );
    cx.simulate_resize(gpui::size(px(820.), px(640.)));
    cx.run_until_parked();
    open_task_timing(cx);
    click_debug_selector(cx, "schedule-clear-date");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "reactive-Save task");
    assert_rendered_bounds(cx, "task-save-error");
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
    click_debug_selector(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-today");
    click_debug_selector(cx, "schedule-picker-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |panel, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected a task for today")
        };
        let SourceKind::Once { due_at } = automation.source.kind else {
            panic!("expected a one-time schedule")
        };
        assert_eq!(
            Timestamp::from_millis(due_at.as_millis())
                .unwrap()
                .to_local()
                .date(),
            Zoned::now().date()
        );
    });
}
