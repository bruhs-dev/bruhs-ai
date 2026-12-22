//! One pairing's queue. Only the service can reserve a sequence or persist a
//! change. A lost reply becomes a receipt lookup, never a second automatic POST.
use super::{paired::Failure, *};
use bruhs_models::{mobile::*, EpochMs, Uuid};
use std::sync::atomic::{AtomicBool, Ordering};

mod inline;
mod view;

pub fn linked_id(command: &MobileCommand) -> Option<Uuid> {
    if command.id.is_nil() {
        return None;
    }
    match &command.action {
        MobileAction::OpenLinkedDraft { target } if target.destination().is_ok() => {
            Some(command.id)
        }
        MobileAction::ContinueLinkedDraft { link_id, .. } if !link_id.is_nil() => Some(*link_id),
        _ => None,
    }
}

#[derive(Clone, Default)]
pub struct State {
    pub items: Vec<MobileQueuedPrompt>,
    pub pending: Option<MobileCommand>,
}

impl State {
    pub fn next(&self) -> Option<&MobileQueuedPrompt> {
        self.items.iter().find(|q| q.issue.is_none())
    }

    fn queued(&self, thread: &str, value: &str) -> bool {
        self.items.iter().any(|q| q.matches(thread, value))
    }
}

pub enum Edit<'a> {
    Read,
    Enqueue(&'a MobileQueuedPrompt),
    Remove(Uuid),
    Settle(&'a MobileCommand, &'a MobileCommandReceipt),
}

#[derive(Clone)]
pub enum Attempt {
    Deliver(MobileQueuedPrompt),
    Check(MobileCommand),
    Retry(MobileCommand),
}

#[derive(Clone)]
pub enum ResultKind {
    Receipt(MobileCommand, MobileCommandReceipt),
    Linked(MobileCommand, MobileCommandReceipt, Arc<MobileLinkedDraft>),
    Retry(MobileCommand),
    Reserved(MobileCommand),
    Review,
}

pub type Save = Arc<dyn Fn(Edit<'_>) -> Result<State, Failure> + Send + Sync>;
const OFFLINE_NOTICE: &str = "Computer offline. Your replies are saved on this device.";

pub type Probe = Arc<dyn Fn() -> Result<(), Failure> + Send + Sync>;
pub type Worker = Arc<dyn Fn(&Attempt, &AtomicBool) -> Result<ResultKind, Failure> + Send + Sync>;

#[derive(Clone)]
pub struct Outbox {
    state: State,
    save: Save,
    worker: Worker,
    probe: Probe,
    pub(super) offline: bool,
    pub(super) open: bool,
    selected: Option<Uuid>,
    retry: Option<MobileCommand>,
    held: Option<Uuid>,
    notice: Option<&'static str>,
    active: Arc<AtomicBool>,
}

impl Outbox {
    pub fn new(save: Save, probe: Probe, worker: Worker) -> Result<Self, Failure> {
        Ok(Self {
            state: save(Edit::Read)?,
            save,
            worker,
            probe,
            offline: false,
            open: false,
            selected: None,
            retry: None,
            held: None,
            notice: None,
            active: Arc::new(AtomicBool::new(true)),
        })
    }

    fn change(&mut self, edit: Edit<'_>) -> Result<(), Failure> {
        self.state = (self.save)(edit)?;
        if self.held != self.state.next().map(|item| item.id) {
            self.held = None;
        }
        if self.retry != self.state.pending {
            self.retry = None;
        }
        self.notice = None;
        Ok(())
    }

    fn idle(&self) -> bool {
        self.state.pending.is_none() && self.state.next().is_none()
    }

    pub(super) fn accepts_draft_link(&self) -> bool {
        !self.open && !self.offline && self.idle()
    }

    pub(super) fn needs_foreground_read(&self) -> bool {
        !self.open && self.offline && self.idle()
    }

    pub(super) fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
        if offline {
            self.retry = None;
        } else if self.notice == Some(OFFLINE_NOTICE) {
            self.notice = None;
        }
    }

    pub(super) fn activate(&mut self, active: bool) {
        if !active {
            self.active.store(false, Ordering::Release);
        } else if !self.active.load(Ordering::Acquire) {
            self.active = Arc::new(AtomicBool::new(true));
        }
    }
}

#[derive(Clone)]
pub enum Event {
    Show,
    Back,
    Select(u64),
    Remove(Uuid),
    RemoveInline(Uuid),
    Check,
    Probed(Result<(), Failure>),
    Retry(Uuid),
    Recover(Uuid),
    Ready(Arc<Attempt>, Result<Arc<ResultKind>, Failure>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SendState {
    Sending,
    Queued,
    Queue,
    Send,
}

impl SendState {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Sending => "Sending",
            Self::Queued => "Queued",
            Self::Queue => "Queue reply",
            Self::Send => "Send",
        }
    }
}

fn can_check_receipt(command: &MobileCommand) -> bool {
    matches!(
        command.action,
        MobileAction::Prompt { .. }
            | MobileAction::SetModel { .. }
            | MobileAction::Permission { .. }
            | MobileAction::AnswerQuestion { .. }
    )
}

impl Inbox {
    fn can_queue(&self) -> bool {
        self.can_submit(MobileScope::Prompt)
    }

    fn can_deliver(&self) -> bool {
        let scope = self
            .outbox
            .as_ref()
            .and_then(|queue| queue.state.pending.as_ref())
            .map_or(MobileScope::Prompt, |command| command.action.scope());
        self.can_submit(scope) && (scope != MobileScope::LinkedDrafts || self.can_queue())
    }

    pub(super) fn can_change_model(&self) -> bool {
        self.can_queue() && self.outbox.as_ref().is_none_or(|q| !q.offline && q.idle())
    }

    fn can_submit(&self, scope: MobileScope) -> bool {
        self.foreground
            && self.pages.connection.as_ref().is_some_and(|c| {
                c.submit.is_some()
                    && !c.device.revoked
                    && c.device.expires_at_ms > EpochMs::now().as_millis()
                    && c.device.scopes.contains(&MobileScope::Read)
                    && c.device.scopes.contains(&scope)
            })
    }

    pub(super) fn send_state(&self, thread: &str, text: &str) -> SendState {
        if let Some(queue) = &self.outbox {
            if queue.state.pending.as_ref().is_some_and(|cmd| {
                matches!(&cmd.action, MobileAction::Prompt { thread_id, text: body }
                if thread_id == thread && body == text.trim())
            }) {
                return SendState::Sending;
            }
            if queue.state.queued(thread, text) {
                return SendState::Queued;
            }
            if self.commands.busy() {
                return SendState::Sending;
            }
            if queue.offline || queue.state.next().is_some() || queue.state.pending.is_some() {
                return SendState::Queue;
            }
        }
        if self.commands.busy() {
            SendState::Sending
        } else {
            SendState::Send
        }
    }

    pub(super) fn send_enabled(&self, state: SendState, text: &str) -> bool {
        self.can_queue()
            && !self.commands.busy()
            && !self.reading
            && !self.commands.loading
            && !self.capture.active()
            && self
                .opened()
                .is_some_and(|thread| !self.draft_errors.contains_key(&thread.id))
            && !text.trim().is_empty()
            && (state == SendState::Queue || (state == SendState::Send && !self.commands.review))
    }

    fn outbox_error(&mut self, error: Failure, cx: &mut Context<Action>) {
        if error == Failure::Access {
            cx.emit(Action::Connection(paired::Event::Failed(error)));
        } else if let Some(queue) = &mut self.outbox {
            queue.notice = Some(if error == Failure::Storage {
                "Couldn’t update the outbox. Check saved replies before continuing."
            } else {
                OFFLINE_NOTICE
            });
            if error == Failure::Unavailable {
                queue.set_offline(true);
                self.stop_follow(cx);
            }
        }
    }

    pub(super) fn reload_outbox(&mut self, offline: bool, cx: &mut Context<Action>) {
        if offline && self.outbox.is_some() {
            self.stop_follow(cx);
        }
        if let Some(queue) = &mut self.outbox {
            queue.set_offline(offline);
            if let Err(reason) = queue.change(Edit::Read) {
                self.outbox_error(reason, cx);
            }
        }
    }

    pub(super) fn enqueue(&mut self, thread_id: String, text: String, cx: &mut Context<Action>) {
        if !self.can_queue() || !valid_mobile_prompt(&text) {
            return;
        }
        let Some(queue) = &mut self.outbox else {
            return;
        };
        let item = MobileQueuedPrompt {
            id: Uuid::new_v4(),
            thread_id,
            text,
            issue: None,
        };
        if let Err(reason) = queue.change(Edit::Enqueue(&item)) {
            self.outbox_error(reason, cx);
            return;
        }
        self.commands.notice = None;
        self.reconnect_later(cx);
    }

    fn reconnect_later(&self, cx: &mut Context<Action>) {
        cx.cancel("outbox");
        if self.can_deliver()
            && self.outbox.as_ref().is_some_and(|q| {
                q.held.is_none()
                    && match &q.state.pending {
                        Some(command) => can_check_receipt(command),
                        None => q.state.next().is_some(),
                    }
            })
        {
            cx.after(
                "outbox",
                std::time::Duration::from_secs(5),
                Action::Outbox(Event::Check),
            );
        }
    }

    pub(super) fn deliver_next(&mut self, cx: &mut Context<Action>) {
        self.start_delivery(None, cx);
    }

    fn start_delivery(&mut self, retry: Option<Uuid>, cx: &mut Context<Action>) {
        if !self.can_deliver() || self.commands.busy() || self.opening.is_some() {
            return;
        }
        let Some(queue) = &mut self.outbox else {
            return;
        };
        if queue.held.is_some() {
            return;
        }
        let attempt = match (&queue.state.pending, retry) {
            (Some(cmd), _) if !can_check_receipt(cmd) => return,
            (Some(cmd), Some(id)) if cmd.id == id && queue.retry.as_ref() == Some(cmd) => {
                Attempt::Retry(cmd.clone())
            }
            (_, Some(_)) => return,
            (Some(cmd), None) => Attempt::Check(cmd.clone()),
            (None, None) => {
                let Some(item) = queue.state.next() else {
                    return;
                };
                if queue.offline {
                    let probe = queue.probe.clone();
                    cx.latest("outbox", move || Action::Outbox(Event::Probed(probe())));
                    return;
                }
                Attempt::Deliver(item.clone())
            }
        };
        self.run_delivery(attempt, cx);
    }

    fn run_delivery(&mut self, attempt: Attempt, cx: &mut Context<Action>) {
        let Some(queue) = &mut self.outbox else {
            return;
        };
        cx.cancel("outbox");
        let ticket = Arc::new(attempt);
        let work = ticket.clone();
        let worker = queue.worker.clone();
        let active = queue.active.clone();
        if cx.submit("command", move || {
            let result = worker(&work, &active).map(Arc::new);
            Action::Outbox(Event::Ready(work, result))
        }) {
            queue.retry = None;
            queue.notice = None;
            self.commands.delivery = Some(ticket);
        }
    }

    pub(super) fn queue_action(&mut self, event: Event, cx: &mut Context<Action>) {
        if let Event::Retry(id) | Event::Recover(id) | Event::Remove(id) | Event::RemoveInline(id) =
            &event
        {
            let Some(queue) = &self.outbox else {
                return;
            };
            let rows = queue.visible(self.opened().map(|thread| thread.id.as_str()));
            let inline = matches!(event, Event::RemoveInline(_));
            let reserved = matches!(event, Event::Retry(_) | Event::Recover(_));
            if !self.foreground || self.commands.busy() || inline == queue.open {
                return;
            }
            if inline {
                if !self.phone_layout()
                    || self.opened.is_none()
                    || rows.len() != 1
                    || rows[0].id != *id
                    || rows[0].reserved
                    || queue.state.pending.is_some()
                {
                    return;
                }
            } else if !queue
                .selected_row(&rows)
                .is_some_and(|(_, row)| row.id == *id && row.reserved == reserved)
            {
                return;
            }
        }
        let Some(queue) = &mut self.outbox else {
            return;
        };
        match event {
            Event::Show => {
                queue.open = true;
                queue.selected = None;
            }
            Event::Back => {
                queue.open = false;
                if matches!(self.commands.delivery.as_deref(), Some(Attempt::Check(cmd)) if linked_id(cmd).is_some())
                {
                    self.commands.delivery = None;
                }
            }
            Event::Select(key) => {
                queue.selected = queue
                    .visible(self.opened.map(|i| {
                        self.threads[self.keys.position(i).expect("thread key")]
                            .id
                            .as_str()
                    }))
                    .into_iter()
                    .zip(0u64..)
                    .find_map(|(item, index)| (index == key).then_some(item.id));
            }
            Event::Remove(id) | Event::RemoveInline(id) => {
                if let Err(error) = queue.change(Edit::Remove(id)) {
                    self.outbox_error(error, cx);
                    return;
                }
                queue.selected = None;
                self.reconnect_later(cx);
            }
            Event::Check => {
                if queue.open {
                    queue.held = None;
                }
                self.deliver_next(cx);
            }
            Event::Probed(Ok(())) => {
                queue.set_offline(false);
                self.deliver_next(cx);
                self.follow(cx);
            }
            Event::Probed(Err(reason)) => {
                self.outbox_error(reason, cx);
                if reason == Failure::Unavailable {
                    self.reconnect_later(cx);
                }
            }
            Event::Retry(id) => self.start_delivery(Some(id), cx),
            Event::Recover(id) => {
                let Some(cmd) = queue
                    .state
                    .pending
                    .as_ref()
                    .filter(|cmd| cmd.id == id && linked_id(cmd).is_some())
                    .cloned()
                else {
                    return;
                };
                if queue.open
                    && self.opened.is_none()
                    && self.opening.is_none()
                    && !self.commands.busy()
                    && self.can_deliver()
                {
                    self.run_delivery(Attempt::Check(cmd), cx);
                }
            }
            Event::Ready(ticket, result) => {
                if !self
                    .commands
                    .delivery
                    .as_ref()
                    .is_some_and(|t| Arc::ptr_eq(t, &ticket))
                {
                    return;
                }
                self.commands.delivery = None;
                let result = match result {
                    Ok(value) => value,
                    Err(error) => {
                        if error != Failure::Access {
                            self.reload_outbox(true, cx);
                        }
                        self.outbox_error(error, cx);
                        if error == Failure::Unavailable {
                            self.reconnect_later(cx);
                        }
                        return;
                    }
                };
                let recovered = queue.offline;
                queue.set_offline(false);
                match result.as_ref() {
                    ResultKind::Receipt(cmd, receipt) | ResultKind::Linked(cmd, receipt, _) => {
                        if linked_id(cmd).is_some()
                            && (!queue.open
                                || !self.foreground
                                || self.opened.is_some()
                                || self.opening.is_some())
                        {
                            return;
                        }
                        if let Err(error) = queue.change(Edit::Settle(cmd, receipt)) {
                            self.reload_outbox(false, cx);
                            self.outbox_error(error, cx);
                            return;
                        }
                        self.commands.review = false;
                        self.commands.notice = None;
                        if linked_id(cmd).is_some() {
                            queue.held = queue.state.next().map(|item| item.id);
                        }
                        if let ResultKind::Linked(_, _, link) = result.as_ref() {
                            queue.open = false;
                            self.resume_link(cmd, link.clone(), cx);
                            return;
                        }
                        if linked_id(cmd).is_some() {
                            queue.notice =
                                Some("The computer rejected repository setup or thread creation.");
                            return;
                        }
                        if let MobileAction::SetModel { thread_id, .. }
                        | MobileAction::Permission { thread_id, .. }
                        | MobileAction::AnswerQuestion { thread_id, .. } = &cmd.action
                        {
                            queue.notice = match receipt.outcome {
                                MobileCommandOutcome::Rejected { .. } => Some("The computer rejected the request."),
                                MobileCommandOutcome::Unconfirmed => Some("Delivery is unconfirmed. Check the computer before continuing."),
                                _ => None,
                            };
                            if self.foreground
                                && self.opened().is_some_and(|thread| thread.id == *thread_id)
                            {
                                self.load(None, cx);
                            }
                        }
                        if let MobileAction::Prompt { thread_id, text } = &cmd.action {
                            if matches!(receipt.outcome, MobileCommandOutcome::Accepted { .. }) {
                                if let Some(drafts) = self
                                    .pages
                                    .connection
                                    .as_mut()
                                    .and_then(|c| c.drafts.as_mut())
                                {
                                    if drafts
                                        .values
                                        .get(thread_id)
                                        .is_some_and(|d| d.trim() == text)
                                    {
                                        drafts.values.remove(thread_id);
                                        self.draft_errors.remove(thread_id);
                                        self.refresh();
                                    }
                                }
                                if self.opened().is_some_and(|t| t.id == *thread_id)
                                    && self.foreground
                                {
                                    self.load(None, cx);
                                }
                            }
                        }
                        self.deliver_next(cx);
                    }
                    ResultKind::Retry(_) | ResultKind::Reserved(_) | ResultKind::Review => {
                        if let Err(reason) = queue.change(Edit::Read) {
                            self.outbox_error(reason, cx);
                            return;
                        }
                        queue.notice =
                            Some("Check delivery on the computer before sending another command.");
                        if let ResultKind::Retry(command) | ResultKind::Reserved(command) =
                            result.as_ref()
                        {
                            if queue.state.pending.as_ref() == Some(command) {
                                queue.retry = Some(command.clone());
                                if matches!(result.as_ref(), ResultKind::Reserved(_)) {
                                    queue.notice =
                                        Some("Reserved on the computer. Checking delivery…");
                                    self.reconnect_later(cx);
                                }
                            }
                        }
                        if recovered {
                            self.follow(cx);
                        }
                    }
                }
            }
        }
    }
}
