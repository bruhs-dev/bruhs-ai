use super::*;
use bruhs_models::Uuid;
use bruhs_ui::calendar::DateTime;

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
    pub timing: Timing,
    pub interval: String,
    pub once: String,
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
        task_checkout: TaskCheckout::Project,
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
        let mut interval = "60".to_owned();
        let timing = match &original.source.kind {
            SourceKind::Schedule { every_ms } if every_ms.is_multiple_of(60_000) => {
                interval = (every_ms / 60_000).to_string();
                Timing::Every
            }
            _ => Timing::Keep,
        };
        Self {
            id,
            new,
            locked,
            title: original.title().to_owned(),
            prompt: if locked {
                original.subscription.instructions.clone()
            } else {
                original.agent.instructions.clone()
            },
            timing,
            interval,
            once: String::new(),
            daily: "09:00".into(),
            zone: "UTC".into(),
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
    fn kind(&self) -> Result<SourceKind, String> {
        match self.timing {
            Timing::Keep => Ok(self.original.source.kind.clone()),
            Timing::Every => {
                let every_ms = self
                    .interval
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .and_then(|m| m.checked_mul(60_000))
                    .filter(|&ms| ms > 0 && i64::try_from(ms).is_ok())
                    .ok_or("Enter a positive number of minutes.")?;
                Ok(SourceKind::Schedule { every_ms })
            }
            Timing::Once => {
                let time = DateTime::parse(self.once.trim(), "%Y-%m-%d %H:%M")
                    .map_err(|_| "Enter a UTC date and time as YYYY-MM-DD HH:MM.")?;
                let due_at =
                    EpochMs::new(time.assume_utc().as_millis()).map_err(|e| e.to_string())?;
                if due_at <= EpochMs::now() {
                    return Err("Choose a future time.".into());
                }
                Ok(SourceKind::Once { due_at })
            }
            Timing::Daily => {
                let time = self.daily.trim();
                if parse_hhmm(time).is_none() {
                    return Err("Enter a time as HH:MM.".into());
                }
                let zone = self.zone.trim();
                if zone.is_empty() || zone.len() > 128 || zone.chars().any(char::is_control) {
                    return Err("Enter a time zone such as America/Chicago.".into());
                }
                Ok(SourceKind::Calendar {
                    times: vec![time.to_owned()],
                    weekdays: Vec::new(),
                    time_zone: zone.to_owned(),
                })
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
        if self.checking || !self.models.contains(&self.model) {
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
        task.subscription.task_title = Some(title);
        Ok(Intent::Save(Box::new(task)))
    }

    pub fn next_model(&mut self) {
        if self.locked || self.models.is_empty() {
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
