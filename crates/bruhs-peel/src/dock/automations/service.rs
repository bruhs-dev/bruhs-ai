use super::*;
use bruhs_models::{
    crew::agent_run_level, delivery::writer_catalog::WriterCatalog, ids::validate_id,
};
use serde::Deserialize;
use std::{collections::HashSet, path::Path};

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub enum ScreenUpdate {
    Frame(Arc<[u8]>),
    State(bruhs_models::local_tools::ComputerState),
    Closed,
}

#[cfg(target_os = "macos")]
pub trait ComputerFeed: Send + Sync {
    fn next(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ScreenUpdate> + Send + '_>>;
    fn ack(&self);
    fn send(&self, input: bruhs_models::local_tools::ComputerInput);
}

#[cfg(target_os = "macos")]
pub type FeedConnector = Arc<dyn Fn(&str) -> Option<Arc<dyn ComputerFeed>> + Send + Sync>;

/// Access to the owner's background service. All calls run off the UI thread.
pub trait AutomationHost: Send + Sync {
    #[cfg(target_os = "macos")]
    fn feed_connector(&self) -> Option<FeedConnector> {
        None
    }
    #[cfg(target_os = "macos")]
    fn computer(
        &self,
        _id: &str,
        _request: Option<bruhs_models::local_tools::ComputerRequest>,
    ) -> Result<bruhs_models::local_tools::ComputerState, String> {
        Err("Computer is unavailable on this service.".into())
    }
    #[cfg(target_os = "macos")]
    fn notification_zone(&self) -> String {
        "UTC".into()
    }
    #[cfg(target_os = "macos")]
    fn notification_preferences(
        &self,
        edit: Option<NotificationSettings>,
    ) -> Result<NotificationSettings, String> {
        let snapshot = match edit {
            None => self.snapshot()?,
            Some(settings) => self.change(ReactiveCommand::SetNotificationSettings { settings })?,
        };
        Ok(snapshot.notification_settings)
    }
    #[cfg(target_os = "macos")]
    fn crew_vault(&self) -> Result<bruhs_models::vault::VaultListing, String> {
        Err("Vault is unavailable.".into())
    }
    #[cfg(target_os = "macos")]
    fn set_crew_vault(&self, _id: &str, _entries: Vec<String>) -> Result<ReactiveSnapshot, String> {
        Err("Vault is unavailable.".into())
    }
    #[cfg(target_os = "macos")]
    fn crew_plugins(
        &self,
        _change: Option<(&str, &bruhs_models::crew::AppGrant, bool)>,
    ) -> Result<bruhs_models::apps::AppsListing, String> {
        Err("Plugin settings are unavailable.".into())
    }
    /// Load the current agents, sources, subscriptions and recent run receipts.
    fn snapshot(&self) -> Result<ReactiveSnapshot, String>;
    /// Load a page of run history for a saved agent.
    fn runs(&self, agent: &str) -> Result<Vec<ReactiveRun>, String>;
    /// Fetch an older page starting before the last visible run.
    fn run_page(&self, agent: &str, before: Option<&str>) -> Result<Vec<ReactiveRun>, String> {
        if before.is_some() {
            return Err("Earlier runs are unavailable.".into());
        }
        self.runs(agent)
    }
    /// Read one scheduled conversation, newest first, without mixing in the agent’s other threads.
    fn scheduled_thread_runs(
        &self,
        _agent: &str,
        _thread: &str,
        _before: Option<&str>,
    ) -> Result<Vec<ReactiveRun>, String> {
        Err("Scheduled thread history is unavailable.".into())
    }
    /// Read a room's messages newest first. The cursor names the last message shown.
    fn room_messages(
        &self,
        _room: &str,
        _before: Option<&str>,
    ) -> Result<Vec<bruhs_models::crew::room::RoomMessage>, String> {
        Err("Room history is unavailable.".into())
    }
    /// Inspect existing workspace trust without granting access.
    fn trusted(&self, project: &str) -> bool;
    /// Check an existing bruh’s workspace, including service-owned private folders.
    fn trusted_bruh(&self, _agent: &str, project: &str) -> bool {
        self.trusted(project)
    }
    /// Discover the models the owner can select for this project.
    fn models(&self, project: &str) -> Result<WriterCatalog, String>;
    /// Search saved conversations in a trusted project without changing any binding.
    fn task_threads(&self, _project: &str, _query: &str) -> Result<Vec<TaskThreadChoice>, String> {
        Err("Thread search is unavailable on this service.".into())
    }
    fn base_branches(&self, _project: &str) -> Result<Vec<String>, String> {
        Err("This host can’t list branches. Enter the base branch in the task editor.".into())
    }
    /// Commit one reviewed schedule or Crew change and return the server's resulting snapshot.
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String>;
}

impl crate::chat::DesktopServices {
    /// Offer service-backed scheduled tasks alongside saved local workflows.
    #[must_use]
    pub fn with_automations(mut self, host: impl AutomationHost + 'static) -> Self {
        self.automations = Some(Arc::new(host));
        self
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Local {
    automation_state: library::load::Object<AutomationState>,
}

#[derive(Default)]
pub(crate) struct Data {
    pub(super) zone: String,
    pub(super) local: Arc<AutomationState>,
    pub(super) local_loaded: bool,
    pub(super) remote: Option<ReactiveSnapshot>,
    pub(super) error: Option<String>,
}

fn unique<'a>(mut ids: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = HashSet::new();
    ids.all(|id| !id.trim().is_empty() && !id.chars().any(char::is_control) && seen.insert(id))
}

pub(super) fn validate(snapshot: ReactiveSnapshot) -> Result<ReactiveSnapshot, String> {
    if !unique(snapshot.agents.iter().map(|a| a.id.as_str()))
        || !unique(snapshot.sources.iter().map(|a| a.id.as_str()))
        || !unique(snapshot.subscriptions.iter().map(|a| a.id.as_str()))
        || snapshot.subscriptions.iter().any(|s| {
            validate_id(&s.id).is_err()
                || validate_id(&s.agent_id).is_err()
                || validate_id(&s.source_id).is_err()
                || !snapshot.agents.iter().any(|a| a.id == s.agent_id)
                || !snapshot.sources.iter().any(|a| a.id == s.source_id)
        })
    {
        return Err("The background service returned ambiguous automation records.".into());
    }
    Ok(snapshot)
}

pub(super) fn load(path: Option<&Path>, host: Option<&dyn AutomationHost>) -> Data {
    let mut data = Data::default();
    let mut errors = Vec::new();
    if let Some(path) = path {
        match library::load::workspace::<Local>(path) {
            Ok(local)
                if unique(
                    local
                        .automation_state
                        .0
                        .workflows
                        .iter()
                        .map(|w| w.id.as_str()),
                ) =>
            {
                data.local = Arc::new(local.automation_state.0);
                data.local_loaded = true;
            }
            _ => errors.push("Couldn’t read local workflows.".to_owned()),
        }
    }
    if let Some(host) = host {
        #[cfg(target_os = "macos")]
        {
            data.zone = host.notification_zone();
        }
        match host.snapshot().and_then(validate) {
            Ok(snapshot) => data.remote = Some(snapshot),
            Err(error) => errors.push(error),
        }
    }
    if !errors.is_empty() {
        data.error = Some(errors.join(" "));
    }
    data
}

pub(super) fn current_owner(snapshot: &ReactiveSnapshot, owner: &ReactiveAgent) -> bool {
    snapshot.agents.contains(owner)
        && snapshot
            .bruhs
            .iter()
            .filter(|b| b.agent_id == owner.id)
            .count()
            == 1
        && snapshot
            .bruhs
            .iter()
            .any(|b| b.agent_id == owner.id && b.name == owner.name)
}

pub(super) fn choices(
    host: &dyn AutomationHost,
    project: &str,
    owner: Option<&ReactiveAgent>,
) -> Result<Vec<String>, String> {
    if let Some(agent) = owner {
        if agent.project_path != project {
            return Err("The bruh’s project changed.".into());
        }
        return super::super::crew::routine_models(host, &agent.id, project);
    }
    models(host, project)
}

pub(super) fn models(host: &dyn AutomationHost, project: &str) -> Result<Vec<String>, String> {
    if !Path::new(project).is_absolute() || !host.trusted(project) {
        return Err("Choose a trusted project folder before setting up a schedule.".into());
    }
    let models = host
        .models(project)?
        .models
        .into_iter()
        .filter(|m| !m.provider.is_external() && !m.is_legacy)
        .map(|m| m.id)
        .collect::<Vec<_>>();
    if models.is_empty() {
        Err("Enable a Claude or Codex model for this project in Providers.".into())
    } else {
        Ok(models)
    }
}

#[derive(Clone)]
pub(super) enum Intent {
    Save(Box<AutomationSetup>, Option<Arc<threads::Binding>>),
    Toggle(bool),
    Run(String),
    Delete,
}

pub(super) fn can_delete(task: &AutomationSetup) -> bool {
    cfg!(target_os = "macos") && task.source.kind.is_scheduled_task()
}

pub(super) fn can_run(task: &AutomationSetup) -> bool {
    cfg!(target_os = "macos")
        && task.agent.enabled
        && task.source.enabled
        && matches!(
            task.source.kind,
            SourceKind::Calendar { .. } | SourceKind::Once { .. } | SourceKind::Schedule { .. }
        )
}

fn run_once(
    host: &dyn AutomationHost,
    current: ReactiveSnapshot,
    task: &AutomationSetup,
    run_id: String,
) -> Result<ReactiveSnapshot, String> {
    let id = &task.subscription.id;
    let confirmed = |data: &ReactiveSnapshot| {
        data.runs.iter().any(|run| {
            run.id == run_id
                && run.agent_id == task.agent.id
                && run.subscription_id.as_ref() == Some(id)
                && run.trigger == Some(RunTrigger::ManualTask)
        })
    };
    if confirmed(&current) {
        return Ok(current);
    }
    check_execution(host, &current, task)?;
    let unknown =
        "Couldn’t confirm this run. Retry here or check History before starting another run.";
    let after = host
        .change(ReactiveCommand::RunScheduledTask {
            id: id.clone(),
            run_id: run_id.clone(),
        })
        .and_then(validate)
        .map_err(|_| unknown)?;
    if !confirmed(&after) {
        return Err(unknown.into());
    }
    Ok(after)
}

pub(super) fn setup(snapshot: &ReactiveSnapshot, id: &str) -> Option<AutomationSetup> {
    let sub = snapshot.subscriptions.iter().find(|sub| sub.id == id)?;
    AutomationSetup::from_subscription(snapshot, sub)
}

pub(super) fn destination<'a>(
    snapshot: &'a ReactiveSnapshot,
    task: &AutomationSetup,
) -> Option<&'a TaskThreadChoice> {
    snapshot
        .selected_task_threads
        .as_ref()?
        .get(&task.subscription.id)
}

pub(super) fn model<'a>(snapshot: &'a ReactiveSnapshot, task: &'a AutomationSetup) -> &'a str {
    destination(snapshot, task)
        .and_then(|dest| {
            dest.desktop_model
                .as_deref()
                .or(dest.agent_model.as_deref())
        })
        .unwrap_or(&task.agent.model)
}

pub(super) fn shared(snapshot: &ReactiveSnapshot, setup: &AutomationSetup) -> bool {
    destination(snapshot, setup).is_some()
        || snapshot
            .bruhs
            .iter()
            .any(|bruh| bruh.agent_id == setup.agent.id)
        || snapshot
            .subscriptions
            .iter()
            .any(|s| s.id != setup.subscription.id && s.agent_id == setup.agent.id)
}

pub(super) fn same_owner(
    before: &ReactiveSnapshot,
    current: &ReactiveSnapshot,
    agent: &ReactiveAgent,
) -> bool {
    let find =
        |snapshot: &ReactiveSnapshot| snapshot.bruhs.iter().position(|b| b.agent_id == agent.id);
    match (find(before), find(current)) {
        (None, None) => true,
        (Some(i), Some(j)) if current_owner(before, agent) && current_owner(current, agent) => {
            let (old, new) = (&before.bruhs[i], &current.bruhs[j]);
            old.access == new.access
                && old.effort == new.effort
                && old.computer == new.computer
                && old.vault == new.vault
                && old.apps == new.apps
                && old.mail == new.mail
                && before.protocol == current.protocol
        }
        _ => false,
    }
}

fn can_attach(
    before: &ReactiveSnapshot,
    current: &ReactiveSnapshot,
    agent: &ReactiveAgent,
) -> bool {
    if before
        .agents
        .iter()
        .chain(&current.agents)
        .any(|a| a.id == agent.id)
    {
        current_owner(before, agent) && same_owner(before, current, agent)
    } else {
        !before
            .bruhs
            .iter()
            .chain(&current.bruhs)
            .any(|b| b.agent_id == agent.id)
    }
}

pub(super) fn commit(
    host: &dyn AutomationHost,
    before: &ReactiveSnapshot,
    id: &str,
    intent: Intent,
) -> Result<ReactiveSnapshot, String> {
    let current = validate(host.snapshot()?)?;
    let old = setup(before, id);
    let conflict = "This automation changed. Cancel and refresh before editing it.";
    if setup(&current, id) != old
        || before.task_threads.get(id) != current.task_threads.get(id)
        || before
            .selected_task_threads
            .as_ref()
            .and_then(|m| m.get(id))
            != current
                .selected_task_threads
                .as_ref()
                .and_then(|m| m.get(id))
        || old.as_ref().is_some_and(|task| {
            !same_owner(before, &current, &task.agent)
                || agent_run_level(Some(before), &task.agent.id, model(before, task))
                    != agent_run_level(Some(&current), &task.agent.id, model(&current, task))
        })
    {
        return Err(conflict.into());
    }
    let mut selected = None;
    let (command, expected) = match intent {
        Intent::Save(mut task, binding) => {
            if task.subscription.id != id || !task.source.kind.is_scheduled_task() {
                return Err(conflict.into());
            }
            let destination = if let Some(binding) = binding {
                if (old.as_ref().is_some_and(AutomationSetup::enabled) && !task.agent.enabled)
                    || current.task_threads.contains_key(id)
                    || old
                        .as_ref()
                        .is_some_and(|original| shared(&current, original))
                {
                    return Err(conflict.into());
                }
                let change = binding.recheck(host, before, &current, &task)?;
                selected = Some(binding);
                Some(change)
            } else {
                None
            };
            if let Some(original) = &old {
                if (destination.is_none() && task.agent.id != original.agent.id)
                    || task.agent.project_path != original.agent.project_path
                    || task.subscription.auto_run != original.subscription.auto_run
                    || (shared(&current, original) && task.agent != original.agent)
                {
                    return Err(conflict.into());
                }
                if task.source != original.source
                    && current
                        .subscriptions
                        .iter()
                        .any(|sub| sub.id != id && sub.source_id == task.source.id)
                {
                    task.source.id = bruhs_models::Uuid::new_v4().to_string();
                    task.subscription.source_id.clone_from(&task.source.id);
                }
            } else if (destination.is_none() && !can_attach(before, &current, &task.agent))
                || task.subscription.agent_id != task.agent.id
                || task.subscription.source_id != task.source.id
                || current.sources.iter().any(|s| s.id == task.source.id)
                || task.enabled()
                || task.subscription.auto_run
            {
                return Err(conflict.into());
            }
            check_access(host, &current, &task)?;
            let enabled = old.as_ref().is_some_and(AutomationSetup::enabled);
            let mut expected = (*task).clone();
            expected.subscription.enabled = enabled;
            (
                ReactiveCommand::SaveScheduledTask {
                    automation: task,
                    enabled,
                    signing_secret: None,
                    destination,
                },
                expected,
            )
        }
        Intent::Delete => {
            let task = old
                .as_ref()
                .filter(|task| can_delete(task))
                .ok_or(conflict)?;
            let after = validate(host.change(ReactiveCommand::Apply {
                change: ReactiveChange::DeleteSubscription { id: id.to_owned() },
            })?)?;
            if after.subscriptions.iter().any(|sub| sub.id == id)
                || !after.agents.iter().any(|agent| agent.id == task.agent.id)
            {
                return Err(
                    "Couldn’t confirm deletion. Cancel and refresh to check this task.".into(),
                );
            }
            return Ok(after);
        }
        Intent::Run(run_id) => {
            let task = old.as_ref().filter(|task| can_run(task)).ok_or(conflict)?;
            return run_once(host, current, task, run_id);
        }
        Intent::Toggle(enabled) => {
            let task = old.as_ref().ok_or(conflict)?;
            if enabled == task.enabled() {
                return Err(conflict.into());
            }
            if enabled {
                if !task.source.kind.is_scheduled_task() {
                    return Err(
                        "Review this trigger in advanced settings before enabling it.".into(),
                    );
                }
                check_access(host, &current, task)?;
            }
            let mut expected = task.clone();
            expected.subscription.enabled = enabled;
            if enabled {
                expected.agent.enabled = true;
                expected.source.enabled = true;
            }
            (
                ReactiveCommand::SetAutomationEnabled {
                    id: id.to_owned(),
                    enabled,
                },
                expected,
            )
        }
    };
    let after = validate(host.change(command)?)?;
    if selected.is_some_and(|binding| {
        after.task_threads.get(id) != Some(&binding.choice.thread_id)
            || destination(&after, &expected) != Some(&binding.choice)
    }) || setup(&after, id).as_ref() != Some(&expected)
        || (current
            .bruhs
            .iter()
            .any(|b| b.agent_id == expected.agent.id)
            && !current_owner(&after, &expected.agent))
    {
        return Err("The change wasn’t confirmed. Refresh to check the saved state.".into());
    }
    Ok(after)
}

fn check_access(
    host: &dyn AutomationHost,
    snapshot: &ReactiveSnapshot,
    task: &AutomationSetup,
) -> Result<(), String> {
    if matches!(task.source.kind,SourceKind::Once{due_at} if due_at<=EpochMs::now()) {
        return Err("Choose a future time before saving or resuming this task.".into());
    }
    check_execution(host, snapshot, task)
}

pub(super) fn check_execution(
    host: &dyn AutomationHost,
    snapshot: &ReactiveSnapshot,
    task: &AutomationSetup,
) -> Result<(), String> {
    if destination(snapshot, task).is_some_and(|d| {
        d.checkout != task.subscription.task_checkout || d.agent_id != task.agent.id
    }) {
        return Err("Review the selected conversation before enabling this task.".into());
    }
    task.subscription.task_checkout.validate()?;
    if let TaskCheckout::Existing { path } = &task.subscription.task_checkout {
        if !Path::new(path).is_absolute() || !host.trusted(path) {
            return Err("The selected checkout is not trusted.".into());
        }
    }
    let owner = current_owner(snapshot, &task.agent).then_some(&task.agent);
    let choices = choices(host, &task.agent.project_path, owner)?;
    if !choices.iter().any(|id| id == model(snapshot, task)) {
        return Err("The selected model isn’t available for this project.".into());
    }
    Ok(())
}
