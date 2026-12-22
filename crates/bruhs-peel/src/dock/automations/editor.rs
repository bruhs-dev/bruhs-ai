use super::*;
use bruhs_models::num::ToFloatLossy;
use bruhs_models::Uuid;
use bruhs_ui::calendar::{schedule, DateTime};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Field {
    Title,
    Prompt,
    Schedule,
    Zone,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Timing {
    Every,
    Once,
    Daily,
    Keep,
}

pub(super) struct Editor {
    pub id: u64,
    pub original: AutomationSetup,
    pub new: bool,
    pub locked: bool,
    pub title: String,
    pub prompt: String,
    pub destination: TaskConversation,
    pub choosing_destination: bool,
    pub can_change_destination: bool,
    pub delete_with_thread: bool,
    pub threads_available: bool,
    pub thread: Option<Arc<threads::Binding>>,
    pub thread_picker: Option<threads::Picker>,
    pub branches: Option<branches::Picker>,
    pub workspace: Option<checkout::Workspace>,
    pub timing: Timing,
    pub interval: String,
    pub once: String,
    pub instant: Option<EpochMs>,
    pub seconds: bool,
    pub weekdays: Vec<u8>,
    pub daily: String,
    pub zone: String,
    pub models: Vec<String>,
    pub model: String,
    pub checking: bool,
    pub access_error: Option<String>,
    pub dirty: bool,
    pub discard: bool,
    pub plan: Option<Intent>,
    pub saving: bool,
    pub error: Option<String>,
}

fn blank(project: String, model: String) -> AutomationSetup {
    let agent = ReactiveAgent {
        id: Uuid::new_v4().to_string(),
        name: String::new(),
        instructions: String::new(),
        memory: String::new(),
        model,
        project_path: project,
        enabled: false,
    };
    let source = EventSource {
        id: Uuid::new_v4().to_string(),
        name: String::new(),
        kind: SourceKind::Schedule {
            every_ms: 3_600_000,
        },
        enabled: false,
    };
    let subscription = Subscription {
        id: Uuid::new_v4().to_string(),
        source_id: source.id.clone(),
        agent_id: agent.id.clone(),
        enabled: false,
        instructions: "Prepare a draft and flag uncertainty. Never perform writes or payments."
            .into(),
        auto_run: false,
        debounce_ms: 0,
        throttle_ms: 0,
        webhook_filters: vec![],
        webhook_prompt: None,
        webhook_security: Default::default(),
        webhook_dedupe: Default::default(),
        task_title: None,
        task_conversation: TaskConversation::NewThread,
        task_checkout: TaskCheckout::Worktree {
            base_branch: "main".into(),
            start_from_remote: true,
        },
        on_busy: Default::default(),
    };
    AutomationSetup {
        agent,
        source,
        subscription,
    }
}

impl Editor {
    pub fn new(
        id: u64,
        snapshot: &ReactiveSnapshot,
        setup: Option<AutomationSetup>,
        project: String,
        model: String,
    ) -> Self {
        let new = setup.is_none();
        let original = setup.unwrap_or_else(|| blank(project, model));
        let locked = service::shared(snapshot, &original);
        let mut interval = "15".to_owned();
        let mut seconds = false;
        let mut daily = "09:00".to_owned();
        let mut weekdays: Vec<u8> = (1..=5).collect();
        let mut zone = "UTC".to_owned();
        let mut instant = None;
        let mut once = String::new();
        let timing = match &original.source.kind {
            _ if new => Timing::Daily,
            SourceKind::Schedule { every_ms } => {
                seconds = !(60_000..=schedule::MAX_EXACT_MS).contains(every_ms);
                interval = if seconds {
                    format_interval_seconds(*every_ms)
                } else {
                    (every_ms.to_f64_lossy() / 60_000.).to_string()
                };
                Timing::Every
            }
            SourceKind::Calendar {
                times,
                weekdays: days,
                time_zone,
            } => {
                daily = times.join(", ");
                weekdays.clone_from(days);
                zone.clone_from(time_zone);
                Timing::Daily
            }
            SourceKind::Once { due_at } => {
                if let Some(text) = schedule::local_minute(*due_at) {
                    instant = Some(*due_at);
                    once = text;
                    Timing::Once
                } else {
                    Timing::Keep
                }
            }
            _ => Timing::Keep,
        };
        Self {
            id,
            new,
            locked,
            threads_available: !locked
                && snapshot.selected_task_threads.is_some()
                && !snapshot
                    .task_threads
                    .contains_key(&original.subscription.id),
            thread: None,
            thread_picker: None,
            branches: None,
            destination: original.subscription.task_conversation,
            choosing_destination: false,
            can_change_destination: service::destination(snapshot, &original).is_none()
                && !snapshot
                    .task_threads
                    .contains_key(&original.subscription.id),
            delete_with_thread: snapshot.can_delete_task_threads,
            workspace: (!original.subscription.task_conversation.is_agent()
                && service::destination(snapshot, &original).is_none())
            .then(|| checkout::Workspace::new(&original.subscription.task_checkout)),
            title: original.title().to_owned(),
            prompt: if locked {
                original.subscription.instructions.clone()
            } else {
                original.agent.instructions.clone()
            },
            timing,
            interval,
            once,
            instant,
            seconds,
            daily,
            zone,
            weekdays,
            model: service::model(snapshot, &original).to_owned(),
            models: vec![],
            original,
            checking: false,
            access_error: None,
            dirty: false,
            discard: false,
            plan: None,
            saving: false,
            error: None,
        }
    }

    pub(super) fn bind_routine(&mut self, owner: &ReactiveAgent) {
        self.locked = true;
        self.threads_available = false;
        self.model.clone_from(&owner.model);
        self.original.agent.clone_from(owner);
        self.original.subscription.agent_id.clone_from(&owner.id);
        self.prompt.clear();
    }
    pub fn schedule(&self) -> &str {
        match self.timing {
            Timing::Every => &self.interval,
            Timing::Once => &self.once,
            Timing::Daily => &self.daily,
            Timing::Keep => "",
        }
    }
    pub fn change(&mut self, field: Field, text: String) {
        self.dirty = true;
        self.error = None;
        match field {
            Field::Title => self.title = text,
            Field::Prompt => self.prompt = text,
            Field::Zone => self.zone = text,
            Field::Schedule => match self.timing {
                Timing::Every => self.interval = text,
                Timing::Once => self.once = text,
                Timing::Daily => self.daily = text,
                Timing::Keep => {}
            },
        }
    }
    pub fn seed_once(&mut self) {
        let next = schedule::next_hour();
        self.once = schedule::local_minute(next).unwrap_or_default();
        self.instant = Some(next);
    }

    pub fn toggle_day(&mut self, day: u8) {
        if self.weekdays.is_empty() {
            self.weekdays = (1..=7).collect();
        }
        if self.weekdays.as_slice() == [day] {
            return;
        }
        if let Some(index) = self.weekdays.iter().position(|&d| d == day) {
            self.weekdays.remove(index);
        } else {
            self.weekdays.push(day);
            self.weekdays.sort_unstable();
            if self.weekdays.len() == 7 {
                self.weekdays.clear();
            }
        }
        self.dirty = true;
        self.error = None;
    }

    fn kind(&self) -> Result<SourceKind, String> {
        match self.timing {
            Timing::Keep => Ok(self.original.source.kind.clone()),
            Timing::Every => {
                let every_ms = if self.seconds {
                    parse_interval_millis(&self.interval, false)?
                } else {
                    schedule::interval_milliseconds(&self.interval, &self.original.source.kind)?
                };
                Ok(SourceKind::Schedule { every_ms })
            }
            Timing::Once => {
                let time = DateTime::parse(self.once.trim(), "%Y-%m-%d %H:%M")
                    .map_err(|_| "Enter a local date and time as YYYY-MM-DD HH:MM.")?;
                let kind = schedule::once_at(time, self.instant)?;
                if matches!(kind,SourceKind::Once{due_at} if due_at<=EpochMs::now()) {
                    return Err("Choose a future time.".into());
                }
                Ok(kind)
            }
            Timing::Daily => {
                let zone = self.zone.trim();
                if zone.len() > 128 || zone.chars().any(char::is_control) {
                    return Err("Enter a time zone such as America/Chicago.".into());
                }
                schedule::calendar_kind(&self.daily, &self.weekdays, zone)
            }
        }
    }

    pub fn build(&self) -> Result<Intent, String> {
        if self.title.trim().is_empty() || self.prompt.trim().is_empty() {
            return Err("Enter a title and prompt.".into());
        }
        if self.prompt.chars().count() > MAX_TEXT_CHARS
            || self.title.chars().count() > MAX_TEXT_CHARS
        {
            return Err("Shorten the title or prompt before saving.".into());
        }
        if self.checking || !self.model_available() {
            return Err("Choose an available model for this project.".into());
        }
        let mut task = self.original.clone();
        let title = self.title.trim().to_owned();
        if self.new {
            if !self.locked {
                task.agent.name.clone_from(&title);
            }
            task.source.name.clone_from(&title);
        }
        if self.locked {
            task.subscription.instructions.clone_from(&self.prompt);
        } else {
            task.agent.model.clone_from(&self.model);
            task.agent.instructions.clone_from(&self.prompt);
        }
        task.source.kind = self.kind()?;
        task.subscription.task_conversation = self.destination;
        let binding = self.selected_thread();
        if let Some(binding) = binding {
            binding.apply(&mut task, &self.prompt);
            if self.original.enabled() && !task.agent.enabled {
                return Err("Pause this task before moving it to an inactive conversation.".into());
            }
            if task.subscription.instructions.chars().count() > MAX_TEXT_CHARS {
                return Err("Shorten the task instructions before saving.".into());
            }
        } else if self.destination.is_agent() && self.can_change_destination {
            task.subscription.task_checkout = TaskCheckout::Project;
        } else if let Some(workspace) = &self.workspace {
            task.subscription.task_checkout = workspace.build()?;
        }
        task.subscription.task_title = Some(title);
        Ok(Intent::Save(Box::new(task), binding.cloned()))
    }

    pub fn next_model(&mut self) {
        if self.locked || self.selected_thread().is_some() || self.models.is_empty() {
            return;
        }
        let index = self
            .models
            .iter()
            .position(|m| m == &self.model)
            .map_or(0, |n| (n + 1) % self.models.len());
        self.model.clone_from(&self.models[index]);
        self.dirty = true;
        self.error = None;
    }
}
