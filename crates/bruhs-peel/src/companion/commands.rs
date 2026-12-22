//! One outstanding command per session. Refreshing and closing never
//! resubmit commands. The transport owns the durable recovery record.
use super::*;
use bruhs_models::{mobile::*, runtime_models::ModelChoice};
use outbox::SendState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Opened(bruhs_models::Uuid),
    Accepted,
    Rejected,
    Review,
}

pub type Submit = Arc<dyn Fn(MobileAction) -> Result<Outcome, paired::Failure> + Send + Sync>;

#[derive(Clone)]
pub enum Command {
    Send,
    Decide(Arc<MobileAction>),
    Answer(Arc<MobileAction>),
    Models,
    Choices(Option<Arc<Vec<ModelChoice>>>),
    Pick(u64),
    Cancel,
    Submitted(Arc<MobileAction>, Result<Outcome, paired::Failure>),
}

#[derive(Default)]
pub(super) struct Commands {
    pub(super) delivery: Option<Arc<outbox::Attempt>>,
    pending: Option<Arc<MobileAction>>,
    pub(super) terminal: Option<Arc<()>>,
    pub(super) file: Option<u64>,
    models: Option<Vec<ModelChoice>>,
    pub(super) loading: bool,
    pub notice: Option<&'static str>,
    pub review: bool,
}

impl Commands {
    pub(super) fn close_thread(&mut self) {
        *self = Self {
            terminal: self.terminal.take(),
            ..Self::default()
        };
    }

    pub fn cancel_loading(&mut self, cx: &mut Context<Action>) {
        if self.loading {
            self.loading = false;
            cx.cancel("thread-models");
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
            || self.file.is_some()
            || self.delivery.is_some()
            || self.terminal.is_some()
    }

    pub fn selection(&self) -> Option<View<Action>> {
        let choices = self.models.as_ref()?;
        let rows = Rows::new(
            (0u64..)
                .zip(choices)
                .map(|(id, m)| Item::new(id, format!("Use {}, {}", m.label, m.provider.label()))),
        )
        .expect("model indices");
        Some(
            column([
                button("back", "Back", Action::Command(Command::Cancel)).height(44),
                heading("models-heading", "Thread model"),
                if choices.is_empty() {
                    label("no-models", "No models available for this project.")
                } else {
                    list_box("thread-models", "Models", rows, |id| {
                        Action::Command(Command::Pick(id))
                    })
                },
            ])
            .padding(16),
        )
    }
}

impl Inbox {
    pub(super) fn command(&mut self, cmd: Command, cx: &mut Context<Action>) {
        if let Command::Submitted(ticket, result) = cmd {
            if !self
                .commands
                .pending
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(p, &ticket))
            {
                return;
            }
            self.commands.pending = None;
            match result {
                Ok(Outcome::Accepted) => {
                    if let MobileAction::Prompt { thread_id, text } = ticket.as_ref() {
                        let same = self
                            .pages
                            .connection
                            .as_ref()
                            .and_then(|c| c.drafts.as_ref())
                            .and_then(|d| d.values.get(thread_id))
                            .is_some_and(|v| v.trim() == text);
                        if same && self.opened().is_some_and(|t| t.id == *thread_id) {
                            self.write_draft(String::new(), true, cx);
                        }
                    }
                    self.load(None, cx);
                }
                Ok(Outcome::Review | Outcome::Opened(_)) => {
                    self.commands.review = true;
                    self.commands.notice = Some(
                        if self.outbox.is_some()
                            && matches!(
                                ticket.as_ref(),
                                MobileAction::Prompt { .. }
                                    | MobileAction::SetModel { .. }
                                    | MobileAction::Permission { .. }
                                    | MobileAction::AnswerQuestion { .. }
                            )
                        {
                            "Check delivery in the outbox before continuing."
                        } else {
                            "Check delivery in the shipping companion before continuing."
                        },
                    );
                    self.reload_outbox(false, cx);
                    self.deliver_next(cx);
                }
                Ok(Outcome::Rejected) => {
                    self.commands.notice = Some("The computer rejected the request.");
                    if matches!(
                        ticket.as_ref(),
                        MobileAction::Permission { .. } | MobileAction::AnswerQuestion { .. }
                    ) {
                        self.load(None, cx);
                    }
                }
                Err(paired::Failure::Access) => cx.emit(Action::Connection(paired::Event::Failed(
                    paired::Failure::Access,
                ))),
                Err(reason) => {
                    self.commands.notice = Some("Couldn’t confirm delivery. Check your computer.");
                    self.reload_outbox(reason == paired::Failure::Unavailable, cx);
                }
            }
            return;
        }
        if self.capture.active() {
            return;
        }
        let scope = match cmd {
            Command::Decide(_) => MobileScope::Approve,
            _ => MobileScope::Prompt,
        };
        if self.reading
            || self.commands.busy()
            || (self.commands.review && !matches!(cmd, Command::Send))
            || !self.pages.allowed(scope)
        {
            return;
        }
        let Some(thread) = self.opened() else {
            return;
        };
        let Some(c) = &self.pages.connection else {
            return;
        };
        let Some(post) = c.submit.clone() else {
            return;
        };
        let Some(History::Ready(snapshot)) = self.history.as_ref() else {
            return;
        };
        let action = match cmd {
            Command::Decide(action) => {
                if !self.can_decide(snapshot, &action) {
                    return;
                }
                Arc::unwrap_or_clone(action)
            }
            Command::Answer(action) => {
                if !self.foreground
                    || !self.pages.allowed(MobileScope::Read)
                    || !question::matches_answer(snapshot.source(), &action)
                {
                    return;
                }
                Arc::unwrap_or_clone(action)
            }
            Command::Send => {
                let Some(text) = c
                    .drafts
                    .as_ref()
                    .and_then(|d| d.values.get(&thread.id))
                    .map(|v| v.trim())
                else {
                    return;
                };
                let state = self.send_state(&thread.id, text);
                if !self.send_enabled(state, text) {
                    return;
                }
                if !valid_mobile_prompt(text) {
                    self.commands.notice =
                        Some("Send plain text up to 32 KiB. Use the computer for slash commands.");
                    return;
                }
                if state == SendState::Queue {
                    self.enqueue(thread.id.clone(), text.to_owned(), cx);
                    return;
                }
                MobileAction::Prompt {
                    thread_id: thread.id.clone(),
                    text: text.to_owned(),
                }
            }
            Command::Models => {
                if thread.state != MobileThreadState::Idle {
                    return;
                }
                let id = thread.id.clone();
                let read = c.read.clone();
                self.commands.loading = true;
                self.commands.notice = None;
                cx.latest("thread-models", move || {
                    match read(pages::Request::ThreadModels(id)) {
                        Ok(pages::Data::Models(values)) => {
                            Action::Command(Command::Choices(Some(Arc::new(values))))
                        }
                        Err(paired::Failure::Access) => {
                            Action::Connection(paired::Event::Failed(paired::Failure::Access))
                        }
                        _ => Action::Command(Command::Choices(None)),
                    }
                });
                return;
            }
            Command::Choices(values) => {
                self.commands.loading = false;
                if values.is_none() {
                    self.commands.notice = Some("Couldn’t load models.");
                }
                self.commands.models = values.map(Arc::unwrap_or_clone);
                return;
            }
            Command::Cancel => {
                self.commands.models = None;
                return;
            }
            Command::Pick(key) => {
                if thread.state != MobileThreadState::Idle {
                    return;
                }
                let Some(model) = self
                    .commands
                    .models
                    .as_ref()
                    .and_then(|m| usize::try_from(key).ok().and_then(|i| m.get(i)))
                    .cloned()
                else {
                    return;
                };
                let expected_model = snapshot.model().to_owned();
                let thread_id = thread.id.clone();
                self.commands.models = None;
                if model.id == expected_model {
                    return;
                }
                MobileAction::SetModel {
                    thread_id,
                    expected_model,
                    model: model.id,
                }
            }
            Command::Submitted(..) => return,
        };
        let ticket = Arc::new(action);
        let work = ticket.clone();
        if cx.submit("command", move || {
            let result = post((*work).clone());
            Action::Command(Command::Submitted(work, result))
        }) {
            self.commands.notice = None;
            cx.cancel("history");
            self.follow(cx);
            self.commands.pending = Some(ticket);
        }
    }

    pub(super) fn command_controls(&self, thread: &MobileThread, value: &str) -> View<Action> {
        let state = self.send_state(&thread.id, value);
        let enabled = !self.commands.busy()
            && !self.commands.review
            && !self.commands.loading
            && !self.reading;
        row([
            button(
                "thread-model",
                format!("Thread model, {}", self.composer_model().1),
                Action::Command(Command::Models),
            )
            .height(44)
            .enabled(enabled && thread.state == MobileThreadState::Idle),
            button("send", state.label(), Action::Command(Command::Send))
                .width(if state == SendState::Queue { 132 } else { 86 })
                .height(44)
                .enabled(self.send_enabled(state, value)),
        ])
        .height(44)
    }
}
