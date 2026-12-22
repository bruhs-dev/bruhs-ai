use super::*;
use bruhs_models::delivery::writer_catalog::WriterCatalog;
use peel::{Control, Input, Session, Shortcut};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Mutex,
};

const PROJECT: &str = "/synthetic/orchard";

#[derive(Default)]
struct Host {
    snapshot: Mutex<ReactiveSnapshot>,
    conversations: Mutex<Vec<TaskThreadChoice>>,
    hide_binding: AtomicBool,
    untrusted: AtomicBool,
    unavailable: AtomicBool,
    fail: AtomicBool,
    sent: AtomicUsize,
    manual: Mutex<Vec<String>>,
    lose_receipt: AtomicBool,
    wrong_page: AtomicBool,
}

impl AutomationHost for Host {
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        Ok(self.snapshot.lock().unwrap().clone())
    }
    fn models(&self, project: &str) -> Result<WriterCatalog, String> {
        assert_eq!(project, PROJECT);
        Ok(if self.unavailable.load(Ordering::SeqCst) {
            WriterCatalog::default()
        } else {
            WriterCatalog::saved_model_metadata()
        })
    }
    fn task_threads(&self, project: &str, query: &str) -> Result<Vec<TaskThreadChoice>, String> {
        assert!(self.trusted(project));
        let needle = query.to_lowercase();
        Ok(self
            .conversations
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.title.to_lowercase().contains(&needle))
            .cloned()
            .collect())
    }
    fn base_branches(&self, project: &str) -> Result<Vec<String>, String> {
        assert_eq!(project, PROJECT);
        assert!(self.trusted(project));
        Ok(vec![
            "main".into(),
            "release/🍎".into(),
            "release/winter".into(),
        ])
    }
    fn trusted(&self, project: &str) -> bool {
        project == PROJECT && !self.untrusted.load(Ordering::SeqCst)
    }
    fn scheduled_thread_runs(
        &self,
        agent: &str,
        thread: &str,
        before: Option<&str>,
    ) -> Result<Vec<ReactiveRun>, String> {
        let saved = self.snapshot.lock().unwrap();
        assert_eq!(agent, saved.agents[0].id);
        let mut rows: Vec<_> = saved
            .runs
            .iter()
            .filter(|run| run.thread_id.as_str() == thread)
            .cloned()
            .collect();
        if let Some(before) = before {
            let position = rows.iter().position(|run| run.id == before).unwrap();
            rows.drain(..=position);
        }
        rows.truncate(HISTORY_LIMIT);
        if self.wrong_page.load(Ordering::SeqCst) {
            drop(saved);
            rows.extend(self.runs(agent)?);
        }
        Ok(rows)
    }
    fn runs(&self, agent: &str) -> Result<Vec<ReactiveRun>, String> {
        let snapshot = self.snapshot.lock().unwrap();
        let id = &snapshot.subscriptions[0].id;
        assert_eq!(agent, snapshot.agents[0].id);
        let run = |subscription: &str, result: &str| {
            serde_json::from_value(serde_json::json!({
            "id":subscription,"agent_id":agent,"subscription_id":subscription,
            "status":"completed","thread_id":"synthetic-thread","prompt":"never show private payload",
            "created_at":1000,"updated_at":2000,"not_before":1000,"result":result
        })).unwrap()
        };
        Ok(vec![
            run(id, "The orchard is ready."),
            run("other", "private sibling result"),
        ])
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        self.sent.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            return Err("Not saved".into());
        }
        let mut data = self.snapshot.lock().unwrap();
        match command {
            ReactiveCommand::ChatInTaskThread {
                task_id,
                thread_id,
                message,
            } => {
                assert_eq!(data.task_threads.get(&task_id), Some(&thread_id));
                let run = serde_json::from_value(serde_json::json!({
                    "id":"reply", "agent_id":data.agents[0].id, "subscription_id":task_id,
                    "thread_id":thread_id, "owner_message":message, "prompt":message,
                    "trigger":{"type":"chat"}, "status":"queued", "created_at":2000,"updated_at":2000,"not_before":2000
                })).unwrap();
                data.runs.push(run);
                if self.lose_receipt.swap(false, Ordering::SeqCst) {
                    return Err("Interrupted".into());
                }
            }
            ReactiveCommand::Apply {
                change: ReactiveChange::DeleteSubscription { id },
            } => {
                data.subscriptions.retain(|item| item.id != id);
            }
            ReactiveCommand::RunScheduledTask { id, run_id } => {
                self.manual.lock().unwrap().push(run_id.clone());
                assert_eq!(id, data.subscriptions[0].id);
                assert!(data.agents[0].enabled && data.sources[0].enabled);
                if !data.runs.iter().any(|run| run.id == run_id) {
                    let run = serde_json::from_value(serde_json::json!({
                        "id":run_id, "agent_id": data.agents[0].id, "subscription_id":id,
                        "trigger":{"type":"manual_task"}, "status":"queued", "thread_id":"synthetic",
                        "prompt":"private input", "created_at":1000,"updated_at":1000,"not_before":1000
                    })).unwrap();
                    data.runs.push(run);
                }
                if self.lose_receipt.swap(false, Ordering::SeqCst) {
                    return Err("Lost receipt".into());
                }
            }
            ReactiveCommand::SaveScheduledTask {
                automation,
                enabled,
                signing_secret: None,
                destination,
            } => {
                if let Some(change) = destination {
                    let (thread_id, desktop) = match change {
                        TaskDestinationEdit::Desktop { thread_id } => (thread_id, true),
                        TaskDestinationEdit::Existing { thread_id } => (thread_id, false),
                        TaskDestinationEdit::FirstRun { .. } => panic!("unexpected detach"),
                    };
                    let choice = self
                        .conversations
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|c| c.thread_id == thread_id)
                        .unwrap()
                        .clone();
                    assert_eq!(desktop, choice.desktop_model.is_some());
                    assert_eq!(automation.agent.id, choice.agent_id);
                    assert_eq!(automation.subscription.agent_id, choice.agent_id);
                    assert_eq!(automation.subscription.task_checkout, choice.checkout);
                    if !self.hide_binding.load(Ordering::SeqCst) {
                        let id = automation.subscription.id.clone();
                        data.task_threads.insert(id.clone(), thread_id);
                        data.selected_task_threads
                            .as_mut()
                            .unwrap()
                            .insert(id, choice);
                    }
                }
                assert_eq!(enabled, automation.enabled());
                assert!(!automation.subscription.auto_run);
                data.agents.retain(|a| a.id != automation.agent.id);
                data.sources.retain(|s| s.id != automation.source.id);
                data.subscriptions
                    .retain(|s| s.id != automation.subscription.id);
                data.agents.push(automation.agent);
                data.sources.push(automation.source);
                data.subscriptions.push(automation.subscription);
            }
            ReactiveCommand::SetAutomationEnabled { id, enabled } => {
                assert_eq!(id, data.subscriptions[0].id);
                data.subscriptions[0].enabled = enabled;
                if enabled {
                    data.agents[0].enabled = true;
                    data.sources[0].enabled = true;
                }
            }
            _ => panic!("unexpected service action"),
        }
        Ok(data.clone())
    }
}

fn ui(host: &Arc<Host>, readonly: bool) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    let thread = model.threads.get_mut(&model.current).unwrap();
    thread.project = Some(model.projects.len());
    model.projects.push(crate::projects::Project {
        name: "Orchard".into(),
        path: PROJECT.into(),
    });
    thread.reply.set_project_path(Some(PROJECT.into()));
    model.dock.automations.host = Some(host.clone());
    if readonly {
        model.dock.library.source = Some(bruhs_os::temp::tempdir().unwrap().path().join("empty"));
    }
    let mut ui = Session::new(model, 1200., 800.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    ui
}
fn finish(ui: &mut Session<Sidebar>) {
    let mut work = ui.take_requests();
    assert_eq!(work.len(), 1);
    assert!(ui.complete(work.pop().unwrap().run().unwrap()));
}
fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn change(ui: &mut Session<Sidebar>, key: Key, text: &str) {
    assert!(ui.input(key, Input::Edit(text.into())), "{key}");
}
fn doc(ui: &Session<Sidebar>, key: Key) -> String {
    let Control::Document { text, .. } = &ui.node(key).unwrap().control else {
        panic!("missing detail")
    };
    text.text()
}
fn open(host: &Arc<Host>) -> Session<Sidebar> {
    let mut ui = ui(host, false);
    press(&mut ui, "settings-scheduled");
    finish(&mut ui);
    ui
}
fn start(ui: &mut Session<Sidebar>) {
    press(ui, "automation-new");
    finish(ui);
    change(ui, "automation-title", "Orchard report");
    change(ui, "automation-prompt", "Review the harvest.");
    press(ui, "automation-review");
}
fn fixture() -> ReactiveSnapshot {
    let mut form = Editor::new(
        1,
        &ReactiveSnapshot::default(),
        None,
        PROJECT.into(),
        WriterCatalog::saved_model_metadata().models[0].id.clone(),
    );
    form.models.push(form.model.clone());
    form.change(Field::Title, "Harvest".into());
    form.change(Field::Prompt, "Check apples".into());
    let Intent::Save(task, None) = form.build().unwrap() else {
        panic!()
    };
    ReactiveSnapshot {
        agents: vec![task.agent],
        sources: vec![task.source],
        subscriptions: vec![task.subscription],
        ..Default::default()
    }
}

#[test]
fn settings_and_apps_open_the_same_list_and_restore_keyboard_navigation() {
    let host = Arc::new(Host::default());
    let mut ui = ui(&host, false);
    if cfg!(target_os = "macos") {
        assert!(ui.input("settings-browser", Input::Down));
        assert_eq!(ui.take_focus(), Some("settings-scheduled"));
        assert!(ui.input("settings-scheduled", Input::Up));
        assert_eq!(ui.take_focus(), Some("settings-browser"));
    }
    assert!(ui.input("settings-scheduled", Input::Down));
    assert_eq!(ui.take_focus(), Some("settings-projects"));
    assert!(ui.input("settings-projects", Input::Up));
    assert_eq!(ui.take_focus(), Some("settings-scheduled"));
    change(&mut ui, "settings-search", "recurring jobs");
    press(&mut ui, "settings-results");
    finish(&mut ui);
    assert!(ui.node("automation-new").is_some());
    press(&mut ui, "automation-tab-agents");
    assert!(ui.node("automation-new").is_none());
    ui.resize(390., 720.);
    press(&mut ui, "automation-tab-scheduled");
    assert!(ui.node("automation-new").is_some());
    ui.resize(1200., 800.);
    press(&mut ui, "automation-chat");
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Up));
    assert_eq!(ui.node("apps-list").unwrap().selected, Some(11));
    press(&mut ui, "apps-list");
    finish(&mut ui);
    assert!(ui.node("automation-empty").is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn schedule_create_review_edit_resume_pause_and_history_are_isolated() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    start(&mut ui);
    let review = doc(&ui, "automation-review-detail");
    assert!(review.contains("Orchard report") && review.contains("Weekdays at 09:00"));
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-every");
    change(&mut ui, "automation-time", "60");
    press(&mut ui, "automation-review");
    let review = doc(&ui, "automation-review-detail");
    assert!(review.contains("Every hour"));
    assert!(review.contains("Each event waits for your review"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("automation-title"));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("automation-discard").is_some());
    press(&mut ui, "automation-cancel");
    press(&mut ui, "automation-daily");
    press(&mut ui, "automation-sat");
    press(&mut ui, "automation-sun");
    change(&mut ui, "automation-time", "25:99");
    press(&mut ui, "automation-review");
    assert!(ui.node("automation-form-error").is_some());
    change(&mut ui, "automation-time", "09:10");
    change(&mut ui, "automation-zone", "America/Chicago");
    press(&mut ui, "automation-review");
    let review = doc(&ui, "automation-review-detail");
    assert!(review.contains("Every day at 09:10 (America/Chicago)"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    press(&mut ui, "automation-confirm");
    assert!(!ui.input("automation-confirm", Input::Activate));
    finish(&mut ui);
    assert_eq!(
        ui.node("automation-toggle").unwrap().control.name(),
        "Resume"
    );
    let id = host.snapshot().unwrap().subscriptions[0].id.clone();
    press(&mut ui, "automation-toggle");
    assert!(ui.dismiss_dialog());
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
    press(&mut ui, "automation-toggle");
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(
        ui.node("automation-toggle").unwrap().control.name(),
        "Pause"
    );
    press(&mut ui, "automation-edit");
    finish(&mut ui);
    change(&mut ui, "automation-prompt", "Updated harvest.");
    press(&mut ui, "automation-review");
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    let updated = host.snapshot().unwrap();
    let task = service::setup(&updated, &id).unwrap();
    assert!(task.enabled());
    assert_eq!(task.agent.instructions, "Updated harvest.");
    assert_eq!(
        record::schedule(&task.source.kind),
        "Every day at 09:10 (America/Chicago)"
    );
    press(&mut ui, "automation-history");
    finish(&mut ui);
    let history = doc(&ui, "automation-detail");
    assert!(history.contains("The orchard is ready."));
    assert!(!history.contains("private"));
    press(&mut ui, "automation-history");
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-toggle");
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(
        ui.node("automation-toggle").unwrap().control.name(),
        "Resume"
    );
    assert_eq!(host.sent.load(Ordering::SeqCst), 4);
    press(&mut ui, "automation-toggle");
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(ui.node("automation-form-error").is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 4);
}

#[test]
fn stale_or_untrusted_schedules_never_reach_the_service_and_preserve_drafts() {
    let host = Arc::new(Host::default());
    *host.snapshot.lock().unwrap() = fixture();
    let mut ui = open(&host);
    press(&mut ui, LIST);
    press(&mut ui, "automation-edit");
    finish(&mut ui);
    change(&mut ui, "automation-prompt", "Unsent change");
    press(&mut ui, "automation-review");
    let saved = host.snapshot().unwrap();
    host.snapshot.lock().unwrap().subscriptions[0].auto_run = true;
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(ui.node("automation-form-error").is_some());
    assert!(doc(&ui, "automation-review-detail").contains("Unsent change"));
    *host.snapshot.lock().unwrap() = saved;
    host.unavailable.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    host.unavailable.store(false, Ordering::SeqCst);
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    host.untrusted.store(false, Ordering::SeqCst);
    host.fail.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(doc(&ui, "automation-review-detail").contains("Unsent change"));
    press(&mut ui, "automation-cancel");
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-discard");
    assert!(doc(&ui, "automation-detail").contains("Check apples"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[test]
fn read_only_snapshot_and_duplicate_records_do_not_offer_edits() {
    let host = Arc::new(Host::default());
    let mut snapshot = fixture();
    *host.snapshot.lock().unwrap() = snapshot.clone();
    let mut ui = ui(&host, true);
    press(&mut ui, "settings-scheduled");
    finish(&mut ui);
    assert!(ui.node("automation-new").is_none());
    press(&mut ui, LIST);
    assert!(ui.node("automation-edit").is_none());
    assert!(ui.node("automation-toggle").is_none());
    snapshot.agents.push(snapshot.agents[0].clone());
    *host.snapshot.lock().unwrap() = snapshot;
    press(&mut ui, "automation-reload");
    finish(&mut ui);
    assert!(ui.node(LIST).is_none());
    assert!(ui.node("automation-error").is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn linked_task_review_uses_the_destination_model_and_keeps_the_agent_unchanged() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.subscriptions[0].task_checkout = TaskCheckout::Project;
    let id = saved.subscriptions[0].id.clone();
    let agent = saved.agents[0].clone();
    let model = WriterCatalog::saved_model_metadata().models[1].id.clone();
    let choice = TaskThreadChoice {
        thread_id: bruhs_models::ids::ThreadId::try_from("synthetic-thread").unwrap(),
        title: "Harvest conversation".into(),
        checkout: TaskCheckout::Project,
        agent_id: agent.id.clone(),
        desktop_model: Some(model.clone()),
        agent_model: None,
    };
    saved.selected_task_threads = Some([(id, choice)].into());
    *host.snapshot.lock().unwrap() = saved;
    let mut ui = open(&host);
    press(&mut ui, LIST);
    press(&mut ui, "automation-edit");
    finish(&mut ui);
    assert!(!ui.input("automation-model", Input::Activate));
    assert!(ui.node("automation-checkout-worktree").is_none());
    assert!(ui.node("automation-workspace-fixed").is_some());
    assert!(ui.node("automation-destination").is_none());
    assert!(ui.node("automation-destination-fixed").is_some());
    change(
        &mut ui,
        "automation-prompt",
        "Updated task instructions only",
    );
    press(&mut ui, "automation-review");
    let review = doc(&ui, "automation-review-detail");
    assert!(review.contains(&model) && review.contains("Harvest conversation"));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    let saved = host.snapshot().unwrap();
    assert_eq!(saved.agents[0], agent);
    assert_eq!(
        saved.subscriptions[0].instructions,
        "Updated task instructions only"
    );
}

#[test]
fn untrusted_project_explanation_survives_typing_and_stale_model_checks() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    press(&mut ui, "automation-new");
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.dismiss_dialog());
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-new");
    finish(&mut ui);
    assert!(!ui.complete(stale));
    change(&mut ui, "automation-title", "Harvest review");
    press(&mut ui, "automation-once");
    assert!(ui
        .node("automation-form-error")
        .unwrap()
        .control
        .name()
        .contains("trusted"));
    assert!(!ui.input("automation-review", Input::Activate));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn general_chat_home_is_not_a_scheduled_project_even_when_it_has_an_absolute_path() {
    let host = Arc::new(Host::default());
    let mut model = crate::chat::build(
        String::new(),
        Some(PROJECT.into()),
        "codex/fixture".into(),
        Box::new(|_| unreachable!()),
    );
    assert!(model.threads[&model.current].project.is_none());
    model.dock.automations.host = Some(host.clone());
    let mut ui = Session::new(model, 1200., 800.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-scheduled");
    finish(&mut ui);
    assert!(
        !ui.input("automation-new", Input::Activate),
        "general chat offered a task in the home directory"
    );
    assert!(ui.node("automation-title").is_none());
    assert!(ui.take_requests().is_empty());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn apple_crew_apps_picker_opens_the_first_bruh_without_sending_or_changing_the_chat() {
    let mut state = fixture();
    state.protocol = bruhs_models::crew::CREW_PROTOCOL;
    state.agents[0].enabled = true;
    state.bruhs.push(
        serde_json::from_value(serde_json::json!({
            "agent_id":state.agents[0].id,"name":state.agents[0].name,
            "look":{},"access":{},"status":"asleep"
        }))
        .unwrap(),
    );
    let host = Arc::new(Host::default());
    *host.snapshot.lock().unwrap() = state;
    let mut ui = ui(&host, false);
    press(&mut ui, "settings-close");
    change(&mut ui, "draft", "keep the chat draft");
    press(&mut ui, "apps");
    assert!(
        ui.input("apps-list", Input::Open(13)),
        "missing Crew app destination"
    );
    finish(&mut ui);
    finish(&mut ui);
    assert!(doc(&ui, "crew-transcript").contains("The orchard is ready."));
    assert!(ui.node("crew-write").is_some());
    press(&mut ui, "crew-chat");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "keep the chat draft"
    );
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn crew_routines_keep_the_selected_agent_and_store_only_the_routine_prompt() {
    let host = Arc::new(Host::default());
    let mut state = fixture();
    state.protocol = bruhs_models::crew::CREW_PROTOCOL;
    let agent = &mut state.agents[0];
    agent.enabled = true;
    agent.memory = "Retain this shared memory.".into();
    let original = agent.clone();
    let previous = state.subscriptions[0].clone();
    state.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":original.id,"name":original.name,"look":{},"access":{},"status":"asleep"})).unwrap());
    *host.snapshot.lock().unwrap() = state;
    let mut ui = ui(&host, false);
    press(&mut ui, "settings-close");
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some("draft")));
    finish(&mut ui);
    finish(&mut ui);
    change(&mut ui, "crew-write", "Keep my note.");
    assert!(
        ui.input("crew-routines", Input::Activate),
        "Crew is missing Routines"
    );
    finish(&mut ui);
    assert!(ui.node("crew-write").is_none());
    assert!(ui.node("automation-list").is_some());
    press(&mut ui, "automation-new");
    finish(&mut ui);
    assert!(!ui.input("automation-model", Input::Activate));
    change(&mut ui, "automation-title", "Check pears");
    change(&mut ui, "automation-prompt", "Review the pear harvest.");
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("Review the pear harvest."));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
    let after = host.snapshot().unwrap();
    assert_eq!(after.agents.as_slice(), std::slice::from_ref(&original));
    let saved = after
        .subscriptions
        .iter()
        .find(|s| s.task_title.as_deref() == Some("Check pears"))
        .unwrap();
    assert_eq!(after.subscriptions.len(), 2);
    assert!(after.subscriptions.contains(&previous));
    assert_eq!(saved.agent_id, original.id);
    assert_eq!(saved.instructions, "Review the pear harvest.");
    assert!(!saved.enabled && !saved.auto_run);
    press(&mut ui, "crew-conversation");
    assert_eq!(
        ui.node("crew-write").unwrap().control.accessibility_label(),
        Some("Message this bruh")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn crew_routines_hide_other_agents_and_refuse_a_changed_identity_during_review() {
    let host = Arc::new(Host::default());
    let mut state = fixture();
    state.protocol = bruhs_models::crew::CREW_PROTOCOL;
    state.agents[0].enabled = true;
    let mut other = fixture();
    state.agents.append(&mut other.agents);
    state.sources.append(&mut other.sources);
    state.subscriptions.append(&mut other.subscriptions);
    state.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":state.agents[0].id,"name":state.agents[0].name,"look":{},"access":{},"status":"asleep"})).unwrap());
    *host.snapshot.lock().unwrap() = state;
    let mut ui = ui(&host, false);
    press(&mut ui, "settings-close");
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some("draft")));
    finish(&mut ui);
    finish(&mut ui);
    assert!(
        ui.input("crew-routines", Input::Activate),
        "Missing agent-scoped routine list"
    );
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("automation-list").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    start(&mut ui);
    host.snapshot.lock().unwrap().agents[0].instructions = "Changed elsewhere".into();
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    assert!(ui.node("automation-form-error").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_routines_resume_rechecks_grants_but_allows_unread_counts_to_change() {
    let host = Host::default();
    let mut state = fixture();
    state.protocol = bruhs_models::crew::CREW_PROTOCOL;
    state.agents[0].enabled = true;
    let id = &state.subscriptions[0].id;
    state.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":state.agents[0].id,"name":state.agents[0].name,"look":{},"access":{},"status":"asleep","computer":true})).unwrap());
    let mut changed = state.clone();
    changed.bruhs[0].computer = false;
    *host.snapshot.lock().unwrap() = changed;
    assert!(
        service::commit(&host, &state, id, Intent::Toggle(true)).is_err(),
        "Resume accepted a changed computer grant"
    );
    host.snapshot.lock().unwrap().bruhs.clear();
    assert!(service::commit(&host, &state, id, Intent::Toggle(true)).is_err());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    let mut updated = state.clone();
    updated.bruhs[0].unread = 42;
    *host.snapshot.lock().unwrap() = updated;
    assert!(service::commit(&host, &state, id, Intent::Toggle(true)).is_ok());
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[test]
fn apple_scheduled_task_calendar_selects_days_and_preserves_multiple_times() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    start(&mut ui);
    let review = doc(&ui, "automation-review-detail");
    assert!(
        review.contains("Weekdays at 09:00"),
        "Scheduled tasks should start on weekdays at 09:00, got {review}"
    );
    assert!(ui.dismiss_dialog());
    for (key, source, target) in [
        (Input::Left, "automation-tue", "automation-mon"),
        (Input::End, "automation-mon", "automation-sun"),
        (Input::Home, "automation-sun", "automation-mon"),
        (Input::Right, "automation-mon", "automation-tue"),
    ] {
        assert!(ui.input(source, key));
        assert_eq!(ui.take_focus(), Some(target));
    }
    change(&mut ui, "automation-time", "08:15, 16:45");
    change(&mut ui, "automation-zone", "Europe/Paris");
    press(&mut ui, "automation-sat");
    press(&mut ui, "automation-sun");
    press(&mut ui, "automation-review");
    assert!(
        doc(&ui, "automation-review-detail").contains("Every day at 08:15, 16:45 (Europe/Paris)")
    );
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(
        matches!(&host.snapshot().unwrap().sources[0].kind,SourceKind::Calendar{weekdays,..} if weekdays.is_empty())
    );
    press(&mut ui, "automation-edit");
    finish(&mut ui);
    press(&mut ui, "automation-once");
    press(&mut ui, "automation-daily");
    for key in [
        "automation-mon",
        "automation-wed",
        "automation-thu",
        "automation-fri",
        "automation-sat",
        "automation-sun",
        "automation-tue",
    ] {
        press(&mut ui, key);
    }
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("Tue at 08:15, 16:45 (Europe/Paris)"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[test]
fn apple_scheduled_task_fractional_minutes_survive_changing_the_trigger() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    start(&mut ui);
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-every");
    change(&mut ui, "automation-time", "0.5");
    press(&mut ui, "automation-review");
    assert!(ui.node("automation-form-error").is_some());
    change(&mut ui, "automation-time", "1.25");
    press(&mut ui, "automation-once");
    press(&mut ui, "automation-every");
    press(&mut ui, "automation-review");
    assert!(
        ui.node("automation-review-detail").is_some(),
        "Fractional minutes were rejected"
    );
    assert!(doc(&ui, "automation-review-detail").contains("Every 75 seconds"));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(
        host.snapshot().unwrap().sources[0].kind,
        SourceKind::Schedule { every_ms: 75_000 }
    );
}

#[test]
fn apple_scheduled_task_preserves_legacy_seconds_and_exact_once_instants() {
    for (kind, timing, expected) in [
        (
            SourceKind::Schedule { every_ms: 5500 },
            Timing::Every,
            "5.500",
        ),
        (
            SourceKind::Schedule { every_ms: 90000 },
            Timing::Every,
            "1.5",
        ),
        (
            SourceKind::Once {
                due_at: EpochMs::new(4_102_444_801_234).unwrap(),
            },
            Timing::Once,
            "",
        ),
    ] {
        let mut saved = fixture();
        saved.sources[0].kind = kind.clone();
        let task = service::setup(&saved, &saved.subscriptions[0].id).unwrap();
        let mut form = Editor::new(2, &saved, Some(task), PROJECT.into(), String::new());
        assert!(
            form.timing == timing,
            "Existing schedules cannot be edited in their original units"
        );
        if expected.is_empty() {
            assert!(!form.schedule().is_empty())
        } else {
            assert_eq!(form.schedule(), expected)
        }
        form.models.push(form.model.clone());
        form.timing = Timing::Daily;
        assert_eq!(form.schedule(), "09:00");
        form.timing = timing;
        let Intent::Save(task, None) = form.build().unwrap() else {
            panic!()
        };
        assert_eq!(task.source.kind, kind);
    }
}

#[test]
fn apple_scheduled_task_reviews_and_restores_the_chosen_workspace() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    start(&mut ui);
    let review = doc(&ui, "automation-review-detail");
    assert!(
        review.contains("Dedicated worktree") && review.contains("main (prefer remote)"),
        "Scheduled task lacks a dedicated worktree by default"
    );
    assert!(ui.dismiss_dialog());
    change(&mut ui, "automation-base", "bad..branch");
    press(&mut ui, "automation-review");
    assert!(ui.node("automation-form-error").is_some());
    change(&mut ui, "automation-base", "release");
    press(&mut ui, "automation-prefer-remote");
    press(&mut ui, "automation-checkout-project");
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("Shared project folder"));
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-checkout-existing");
    change(&mut ui, "automation-path", "/synthetic/untrusted");
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail")
        .contains("Registered checkout at /synthetic/untrusted"));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    assert!(ui
        .node("automation-form-error")
        .unwrap()
        .control
        .name()
        .contains("not trusted"));
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-checkout-worktree");
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("release (use local)"));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(
        host.snapshot().unwrap().subscriptions[0].task_checkout,
        TaskCheckout::Worktree {
            base_branch: "release".into(),
            start_from_remote: false
        }
    );
    press(&mut ui, "automation-edit");
    finish(&mut ui);
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("release (use local)"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[test]
fn apple_scheduled_task_base_branch_picker_preserves_the_draft_when_cancelled() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    start(&mut ui);
    assert!(ui.dismiss_dialog());
    change(&mut ui, "automation-base", "orchard");
    assert!(
        ui.input("automation-choose-base", Input::Activate),
        "Scheduled task needs a searchable base branch picker"
    );
    assert_eq!(ui.take_focus(), Some("automation-search-base"));
    change(&mut ui, "automation-search-base", "release");
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("automation-choose-base"));
    ui.complete(late);
    assert!(ui.node("automation-search-base").is_none());
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("orchard (prefer remote)"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn apple_scheduled_task_base_branch_picker_matches_keys_and_rechecks_project_access() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    start(&mut ui);
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-choose-base");
    change(&mut ui, "automation-search-base", "no-such-branch");
    finish(&mut ui);
    assert!(ui.node("automation-branches").is_none());
    assert!(ui
        .node("automation-branch-status")
        .unwrap()
        .control
        .name()
        .contains("No branch matches"));
    change(&mut ui, "automation-search-base", "RELEASE/");
    assert!(ui.input("automation-search-base", Input::Down));
    press(&mut ui, "automation-search-base");
    assert_eq!(ui.take_focus(), Some("automation-base"));
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains("release/winter (prefer remote)"));
    assert!(ui.dismiss_dialog());
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-choose-base");
    finish(&mut ui);
    assert!(ui
        .node("automation-branch-status")
        .unwrap()
        .control
        .name()
        .contains("trusted project"));
    assert!(ui.node("automation-branches").is_none());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn apple_scheduled_task_conversations_review_the_selected_mode_and_keep_workspace_edits() {
    for (index, mode) in TaskConversation::ALL.into_iter().enumerate() {
        let host = Arc::new(Host::default());
        let mut ui = open(&host);
        start(&mut ui);
        assert!(ui.dismiss_dialog());
        change(&mut ui, "automation-base", "feature/🍎");
        assert!(
            ui.input("automation-destination", Input::Activate),
            "Missing scheduled task conversation destination"
        );
        assert_eq!(ui.take_focus(), Some("automation-destinations"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("automation-destination"));
        press(&mut ui, "automation-destination");
        assert!(ui.input("automation-destinations", Input::Open(3)));
        assert!(ui.node("automation-base").is_none());
        assert!(ui.node("automation-choose-base").is_none());
        press(&mut ui, "automation-destination");
        assert!(ui.input("automation-destinations", Input::Open(index as u64)));
        assert_eq!(ui.node("automation-base").is_some(), !mode.is_agent());
        press(&mut ui, "automation-review");
        let text = doc(&ui, "automation-review-detail");
        assert!(text.contains(mode.label()), "{text}");
        assert_eq!(text.contains("feature/🍎"), !mode.is_agent());
        assert_eq!(host.sent.load(Ordering::SeqCst), 0);
        press(&mut ui, "automation-confirm");
        finish(&mut ui);
        let task = host.snapshot().unwrap().subscriptions.remove(0);
        assert_eq!(task.task_conversation, mode);
        assert_eq!(task.task_checkout == TaskCheckout::Project, mode.is_agent());
        assert!(!task.enabled && !task.auto_run);
        assert_eq!(host.sent.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn apple_scheduled_task_branch_modal_retains_the_model_result() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    press(&mut ui, "automation-new");
    let models = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "automation-choose-base");
    assert!(ui.node("automation-search-base").is_some());
    ui.complete(models);
    assert!(ui.dismiss_dialog());
    change(&mut ui, "automation-title", "Orchard report");
    change(&mut ui, "automation-prompt", "Review the harvest.");
    assert!(
        ui.input("automation-review", Input::Activate),
        "Opening the branch picker discarded the pending model result"
    );
    assert!(ui.node("automation-review-detail").is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn apple_destination_dialog_receives_pending_model_and_keeps_the_deletion_warning() {
    let host = Arc::new(Host::default());
    host.snapshot.lock().unwrap().can_delete_task_threads = true;
    let mut ui = open(&host);
    press(&mut ui, "automation-new");
    let models = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "automation-destination");
    assert!(ui.complete(models));
    assert!(ui.input("automation-destinations", Input::Open(2)));
    assert!(ui.node("automation-destination-delete").is_some());
    change(&mut ui, "automation-title", "Morning report");
    change(&mut ui, "automation-prompt", "Check the harvest.");
    press(&mut ui, "automation-review");
    assert!(doc(&ui, "automation-review-detail").contains(TaskConversation::FreshSession.label()));
    assert!(ui.dismiss_dialog());
    press(&mut ui, "automation-destination");
    assert!(ui.input("automation-destinations", Input::Open(0)));
    assert!(ui.node("automation-destination-delete").is_none());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn apple_schedule_finds_existing_threads_only_on_a_capable_project() {
    for supported in [false, true] {
        let host = Arc::new(Host::default());
        host.snapshot.lock().unwrap().selected_task_threads = supported.then(Default::default);
        let mut ui = open(&host);
        start(&mut ui);
        assert!(ui.dismiss_dialog());
        assert!(ui.node("automation-thread").is_none());
        press(&mut ui, "automation-destination");
        assert!(ui.input("automation-destinations", Input::Open(1)));
        if supported {
            assert!(
                ui.input("automation-thread", Input::Activate),
                "Missing the existing thread picker for a persistent schedule"
            );
            assert_eq!(ui.take_focus(), Some("automation-thread-query"));
            assert!(ui.dismiss_dialog());
            assert_eq!(ui.take_focus(), Some("automation-thread"));
            assert!(ui.take_requests().is_empty());
        } else {
            assert!(ui.node("automation-thread").is_none());
            assert!(ui.take_requests().is_empty());
        }
        press(&mut ui, "automation-review");
        assert!(doc(&ui, "automation-review-detail").contains("Review the harvest."));
        assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    }
}

fn thread_picker_host(desktop: bool) -> Arc<Host> {
    let host = Arc::new(Host::default());
    let mut agent = fixture().agents.remove(0);
    agent.id = "late".into();
    agent.instructions = "Keep the agent rules".into();
    let model = agent.model.clone();
    let choice = TaskThreadChoice {
        thread_id: bruhs_models::ids::ThreadId::try_from("late").unwrap(),
        agent_id: agent.id.clone(),
        title: "Harvest · late 🍎".into(),
        checkout: TaskCheckout::Project,
        desktop_model: desktop.then(|| model.clone()),
        agent_model: (!desktop).then_some(model),
    };
    host.conversations.lock().unwrap().push(choice);
    *host.snapshot.lock().unwrap() = ReactiveSnapshot {
        selected_task_threads: Some(Default::default()),
        agents: if desktop { vec![] } else { vec![agent] },
        ..Default::default()
    };
    host
}

fn open_thread_picker(host: &Arc<Host>) -> Session<Sidebar> {
    let mut ui = open(host);
    start(&mut ui);
    assert!(ui.dismiss_dialog());
    change(&mut ui, "automation-base", "feature/🍎");
    press(&mut ui, "automation-destination");
    assert!(ui.input("automation-destinations", Input::Open(1)));
    press(&mut ui, "automation-thread");
    ui
}

#[test]
fn schedule_search_binds_the_reviewed_project_thread_without_overwriting_its_agent() {
    for desktop in [false, true] {
        let host = thread_picker_host(desktop);
        let before = host.snapshot().unwrap();
        let mut ui = open_thread_picker(&host);
        let stale = ui.take_requests().pop().unwrap().run().unwrap();
        change(&mut ui, "automation-thread-query", "JUNE");
        assert!(!ui.complete(stale));
        finish(&mut ui);
        finish(&mut ui);
        assert!(ui.node("automation-threads").is_none());
        change(&mut ui, "automation-thread-query", "HARVEST");
        finish(&mut ui);
        finish(&mut ui);
        press(&mut ui, "automation-thread-query");
        assert!(ui.node("automation-base").is_none());
        assert!(!ui.input("automation-model", Input::Activate));
        press(&mut ui, "automation-review");
        let review = doc(&ui, "automation-review-detail");
        assert!(review.contains("Harvest · late 🍎"), "{review}");
        assert!(review.contains("Review the harvest."));
        assert!(review.contains("Never perform writes"));
        assert!(!review.contains("feature/🍎"));
        assert_eq!(host.sent.load(Ordering::SeqCst), 0);
        press(&mut ui, "automation-confirm");
        finish(&mut ui);
        assert!(ui.node("automation-confirm").is_none());
        let saved = host.snapshot().unwrap();
        assert_eq!(host.sent.load(Ordering::SeqCst), 1);
        if desktop {
            assert_eq!(
                saved.agents[0].instructions,
                "Continue the selected desktop conversation."
            );
        } else {
            assert_eq!(saved.agents, before.agents);
        }
        let task = &saved.subscriptions[0];
        assert!(!task.enabled && !task.auto_run);
        assert_eq!(saved.task_threads[&task.id].as_str(), "late");
        assert_eq!(task.task_checkout, TaskCheckout::Project);
        assert!(task.instructions.contains("Review the harvest."));
    }
}

#[test]
fn schedule_rejects_stale_or_unconfirmed_thread_bindings_and_preserves_the_draft() {
    for kind in [
        "trust",
        "owner",
        "removed",
        "duplicate",
        "capability",
        "unconfirmed",
    ] {
        let host = thread_picker_host(false);
        let mut ui = open_thread_picker(&host);
        finish(&mut ui);
        press(&mut ui, "automation-thread-query");
        press(&mut ui, "automation-review");
        match kind {
            "trust" => host.untrusted.store(true, Ordering::SeqCst),
            "owner" => host.snapshot.lock().unwrap().agents[0].instructions.clear(),
            "removed" => host.conversations.lock().unwrap().clear(),
            "duplicate" => {
                let mut choices = host.conversations.lock().unwrap();
                let copy = choices[0].clone();
                choices.push(copy);
            }
            "capability" => host.snapshot.lock().unwrap().selected_task_threads = None,
            _ => host.hide_binding.store(true, Ordering::SeqCst),
        }
        press(&mut ui, "automation-confirm");
        finish(&mut ui);
        assert_eq!(
            host.sent.load(Ordering::SeqCst),
            usize::from(kind == "unconfirmed"),
            "{kind}"
        );
        assert!(ui.node("automation-form-error").is_some(), "{kind}");
        assert!(ui.dismiss_dialog());
        press(&mut ui, "automation-thread");
        press(&mut ui, "automation-thread-clear");
        press(&mut ui, "automation-review");
        let text = doc(&ui, "automation-review-detail");
        assert!(
            text.contains("feature/🍎") && text.contains("Review the harvest."),
            "{text}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_run_now_reviews_a_paused_schedule_without_resuming_it() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    assert!(!saved.subscriptions[0].enabled);
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut ui = open(&host);
    press(&mut ui, LIST);
    assert!(
        ui.node("automation-run").is_some(),
        "Missing Run now on the selected paused schedule"
    );
    press(&mut ui, "automation-run");
    assert_eq!(ui.take_focus(), Some("automation-cancel"));
    let detail = doc(&ui, "automation-review-detail");
    assert!(detail.contains("Check apples") && detail.contains("Harvest"));
    assert!(ui.dismiss_dialog());
    assert_eq!(host.snapshot().unwrap(), saved);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_run_now_checks_the_target_and_recovers_the_same_request_after_interruption() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut ui = open(&host);
    press(&mut ui, LIST);
    press(&mut ui, "automation-run");
    let review = doc(&ui, "automation-review-detail");
    assert!(review.contains("leave the schedule paused") && !review.contains("Each event waits"));
    host.snapshot.lock().unwrap().subscriptions[0].instructions = "Other instructions".into();
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(ui.node("automation-form-error").is_some());
    *host.snapshot.lock().unwrap() = saved.clone();
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    host.untrusted.store(false, Ordering::SeqCst);
    host.lose_receipt.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    assert!(!ui.input("automation-confirm", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("automation-form-error").is_some());
    let accepted = host.snapshot().unwrap();
    assert_eq!(accepted.runs.len(), 1);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
    assert_eq!(host.snapshot().unwrap(), accepted);
    assert_eq!(accepted.subscriptions, saved.subscriptions);
    assert_eq!(accepted.sources, saved.sources);
    assert_eq!(accepted.agents, saved.agents);
    let details = doc(&ui, "automation-detail");
    assert!(details.contains("Queued") && !details.contains("private input"));

    press(&mut ui, "automation-run");
    host.lose_receipt.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    host.snapshot.lock().unwrap().runs.pop();
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    let requests = host.manual.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_ne!(requests[0], requests[1]);
    assert_eq!(requests[1], requests[2]);
    assert_eq!(host.snapshot().unwrap().runs.len(), 2);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_run_now_excludes_webhooks_read_only_history_and_disabled_parents() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    saved.subscriptions[0].enabled = true;
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut readonly = ui(&host, true);
    press(&mut readonly, "settings-scheduled");
    finish(&mut readonly);
    press(&mut readonly, LIST);
    assert!(readonly.node("automation-run").is_none());
    assert!(readonly.node("automation-delete").is_none());
    let mut ui = open(&host);
    press(&mut ui, LIST);
    press(&mut ui, "automation-run");
    assert!(doc(&ui, "automation-review-detail").contains("without changing the regular schedule"));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(host.snapshot().unwrap().subscriptions, saved.subscriptions);
    press(&mut ui, "automation-history");
    finish(&mut ui);
    assert!(ui.node("automation-run").is_none());
    assert!(ui.node("automation-delete").is_none());
    for (agent, source, webhook) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut task = saved.clone();
        task.agents[0].enabled = agent;
        task.sources[0].enabled = source;
        if webhook {
            task.sources[0].kind = SourceKind::Webhook;
        }
        *host.snapshot.lock().unwrap() = task;
        let mut ui = open(&host);
        press(&mut ui, LIST);
        assert!(ui.node("automation-run").is_none());
    }
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_schedule_delete_starts_on_cancel_and_keeps_the_selected_task() {
    let host = Arc::new(Host::default());
    let saved = fixture();
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut ui = open(&host);
    press(&mut ui, LIST);
    assert!(
        ui.node("automation-delete").is_some(),
        "Missing Delete on the selected schedule"
    );
    press(&mut ui, "automation-delete");
    assert_eq!(ui.take_focus(), Some("automation-cancel"));
    let review = doc(&ui, "automation-review-detail");
    assert!(review.contains("Harvest") && review.contains("past runs"));
    press(&mut ui, "automation-cancel");
    assert_eq!(ui.take_focus(), Some("automation-delete"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    assert_eq!(host.snapshot().unwrap(), saved);
    press(&mut ui, "automation-delete");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("automation-delete"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_delete_rechecks_the_schedule_and_only_removes_the_confirmed_subscription() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    let mut sibling = saved.subscriptions[0].clone();
    sibling.id = "sibling".into();
    sibling.task_title = Some("Another task".into());
    saved.subscriptions.push(sibling.clone());
    *host.snapshot.lock().unwrap() = saved.clone();
    let mut ui = open(&host);
    press(&mut ui, LIST);
    press(&mut ui, "automation-delete");
    let Control::Button { action: old, .. } = &ui.node("automation-confirm").unwrap().control
    else {
        panic!()
    };
    let old = old.clone();
    press(&mut ui, "automation-cancel");
    press(&mut ui, "automation-delete");
    ui.dispatch(old);
    assert!(ui.take_requests().is_empty());
    host.snapshot.lock().unwrap().subscriptions[0].instructions = "Changed".into();
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(ui.node("automation-form-error").is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    *host.snapshot.lock().unwrap() = saved.clone();
    host.fail.store(true, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(ui.node("automation-form-error").is_some());
    assert_eq!(host.snapshot().unwrap(), saved);
    host.fail.store(false, Ordering::SeqCst);
    press(&mut ui, "automation-confirm");
    assert!(!ui.input("automation-confirm", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(LIST));
    let after = host.snapshot().unwrap();
    assert_eq!(after.subscriptions, [sibling]);
    assert_eq!(after.agents, saved.agents);
    assert_eq!(after.sources, saved.sources);
    assert_eq!(host.sent.load(Ordering::SeqCst), 2);
    press(&mut ui, LIST);
    assert!(doc(&ui, "automation-detail").contains("Another task"));
    press(&mut ui, "automation-delete");
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("automation-new"));
    assert!(ui.node("automation-empty").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn apple_schedule_actions_have_room_beside_the_sidebar_at_640_points() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    *host.snapshot.lock().unwrap() = saved;
    let mut ui = open(&host);
    press(&mut ui, LIST);
    ui.resize(640., 480.);
    for key in [
        "automation-history",
        "automation-edit",
        "automation-run",
        "automation-toggle",
    ] {
        let bounds = ui.node(key).unwrap().bounds;
        assert!(
            bounds.width >= 80.,
            "Schedule action title clipped at 640 points: {key} {bounds:?}"
        );
    }
    let top = ui.node("automation-history").unwrap().bounds.y;
    assert!(ui.node("automation-run").unwrap().bounds.y > top);
    ui.resize(1280., 820.);
    assert_eq!(
        ui.node("automation-history").unwrap().bounds.y,
        ui.node("automation-run").unwrap().bounds.y
    );
}

#[cfg(target_os = "macos")]
#[test]
fn apple_schedule_opens_the_saved_conversation_even_without_a_recent_run() {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    saved.subscriptions[0].task_conversation = TaskConversation::Continue;
    let id = saved.subscriptions[0].id.clone();
    saved.task_threads.insert(
        id,
        bruhs_models::ids::ThreadId::try_from("never-run").unwrap(),
    );
    assert!(saved.runs.is_empty());
    *host.snapshot.lock().unwrap() = saved;
    let mut ui = open(&host);
    press(&mut ui, LIST);
    assert!(
        ui.node("automation-open-thread").is_some(),
        "The saved schedule has no Open thread action"
    );
    press(&mut ui, "automation-open-thread");
    finish(&mut ui);
    assert!(ui.node("automation-message").is_some());
    assert!(!doc(&ui, "automation-messages").contains("private sibling"));
    press(&mut ui, "automation-thread-back");
    assert_eq!(ui.take_focus(), Some("automation-open-thread"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[cfg(target_os = "macos")]
mod linked;

#[cfg(target_os = "macos")]
#[test]
fn scheduled_list_switch_reviews_before_changing_and_returns_to_the_same_task() {
    let host = Arc::new(Host::default());
    *host.snapshot.lock().unwrap() = fixture();
    let mut ui = open(&host);
    let row = ui.node(LIST).unwrap().selected.unwrap();
    assert!(
        ui.input(LIST, Input::ToggleCheck),
        "Space should review resuming the selected scheduled task"
    );
    assert_eq!(
        ui.node("automation-confirm").unwrap().control.name(),
        "Resume"
    );
    assert_eq!(ui.take_focus(), Some("automation-cancel"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(ui.node(LIST).unwrap().selected, Some(row));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    assert!(ui.input(LIST, Input::Check(row, true)));
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(LIST));
    assert!(host.snapshot().unwrap().subscriptions[0].enabled);
    assert!(!ui.input(LIST, Input::Check(row, true)));
    assert!(ui.input(LIST, Input::ToggleCheck));
    assert_eq!(
        ui.node("automation-confirm").unwrap().control.name(),
        "Pause"
    );
    press(&mut ui, "automation-confirm");
    finish(&mut ui);
    assert!(!host.snapshot().unwrap().subscriptions[0].enabled);
    assert_eq!(host.sent.load(Ordering::SeqCst), 2);
}

#[cfg(target_os = "macos")]
#[test]
fn scheduled_list_history_opens_in_one_step_and_returns_to_the_list() {
    let host = Arc::new(Host::default());
    *host.snapshot.lock().unwrap() = fixture();
    let mut ui = open(&host);
    assert!(
        ui.input(LIST, Input::Extend) && ui.node("automation-loading").is_some(),
        "Shift Return should load the selected schedule’s run history"
    );
    finish(&mut ui);
    let history = doc(&ui, "automation-detail");
    assert!(history.contains("The orchard is ready.") && !history.contains("private"));
    press(&mut ui, "automation-back");
    assert_eq!(ui.take_focus(), Some(LIST));
    assert!(ui.node(LIST).is_some());
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[cfg(target_os = "macos")]
mod scheduled;
