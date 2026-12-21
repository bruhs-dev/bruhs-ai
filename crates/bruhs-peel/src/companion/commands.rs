//! One outstanding command per session. Refreshing and closing never
//! resubmit commands. The transport owns the durable recovery record.
use super::*;
use bruhs_models::{mobile::*, runtime_models::ModelChoice};
use outbox::SendState;
mod models;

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
    models: Option<models::Picker>,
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
        self.models = None;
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
        if matches!(cmd, Command::Cancel) {
            self.commands.cancel_loading(cx);
            cx.focus("thread-model");
            return;
        }
        if let Command::Choices(values) = cmd {
            self.finish_models(values, cx);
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
                self.start_models(cx);
                return;
            }
            Command::Cancel | Command::Choices(_) => return,
            Command::Pick(key) => {
                let Some(model) = self
                    .commands
                    .models
                    .as_ref()
                    .and_then(|picker| picker.choice(key, snapshot.source()))
                else {
                    return;
                };
                if !self.can_change_model() {
                    self.commands.cancel_loading(cx);
                    return;
                }
                let expected_model = snapshot.model().to_owned();
                let thread_id = thread.id.clone();
                self.commands.cancel_loading(cx);
                cx.focus("thread-model");
                if model == expected_model {
                    return;
                }
                MobileAction::SetModel {
                    thread_id,
                    expected_model,
                    model,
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
            self.commands.cancel_loading(cx);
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
