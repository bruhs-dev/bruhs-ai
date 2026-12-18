use super::*;
use bruhs_models::delivery::writer_catalog::WriterCatalog;
use bruhs_models::theme::Role as ThemeRole;

fn scheduled_task_workspace(
    cx: &mut gpui::TestAppContext,
    kind: bruhs_models::reactive::SourceKind,
) -> (
    Entity<Workspace>,
    &mut gpui::VisualTestContext,
    Entity<crate::views::reactive_automations::ReactiveAutomations>,
) {
    scheduled_task_workspace_with(cx, kind, |_| {})
}

fn scheduled_task_workspace_with(
    cx: &mut gpui::TestAppContext,
    kind: bruhs_models::reactive::SourceKind,
    configure: impl FnOnce(&mut bruhs_models::reactive::ReactiveSnapshot),
) -> (
    Entity<Workspace>,
    &mut gpui::VisualTestContext,
    Entity<crate::views::reactive_automations::ReactiveAutomations>,
) {
    use bruhs_models::reactive::{EventSource, ReactiveAgent, ReactiveSnapshot, Subscription};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = workspace.reactive_automations.clone();
        panel.update(cx, |panel, cx| {
            let mut snapshot = ReactiveSnapshot {
                agents: vec![ReactiveAgent {
                    id: "agent".into(),
                    name: "Weekly changes".into(),
                    instructions: "Summarize changes".into(),
                    model: "codex".into(),
                    project_path: "/repo".into(),
                    memory: String::new(),
                    enabled: true,
                }],
                sources: vec![EventSource {
                    id: "clock".into(),
                    name: "Daily".into(),
                    enabled: true,
                    kind,
                }],
                subscriptions: vec![Subscription {
                    id: "task".into(),
                    agent_id: "agent".into(),
                    source_id: "clock".into(),
                    enabled: true,
                    auto_run: true,
                    instructions: "Summarize".into(),
                    debounce_ms: 0,
                    throttle_ms: 0,
                    webhook_filters: Vec::new(),
                    webhook_prompt: None,
                    webhook_security: Default::default(),
                    webhook_dedupe: Default::default(),
                    task_title: None,
                    task_conversation: Default::default(),
                    task_checkout: Default::default(),
                    on_busy: Default::default(),
                }],
                ..Default::default()
            };
            configure(&mut snapshot);
            panel.show_snapshot_for_test(snapshot, cx);
        });
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::ScheduledTasks, cx);
        panel
    });
    cx.run_until_parked();
    (workspace, cx, panel)
}

fn reveal_task_field(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let control = rendered_bounds(cx, selector);
    if !scroll.contains(&control.center()) {
        cx.simulate_event(gpui::ScrollEvent {
            position: scroll.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(
                px(0.),
                scroll.center().y - control.center().y,
            )),
            ..Default::default()
        });
        cx.run_until_parked();
    }
}

fn open_task_timing(cx: &mut gpui::VisualTestContext) {
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    reveal_task_field(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-picker-toggle");
    assert_rendered_bounds(cx, "schedule-datetime-popup");
}

mod agenda;
mod appearance;
mod community;
mod peel_sidebar_prompts;
mod providers_and_voice;
mod rich_composer;
mod scheduled_tasks;
mod secrets_and_devices;
mod sources_and_defaults;
mod thread_details;
mod worktrees_and_agents;
