use super::*;
use crate::companion::paired;
use bruhs_models::{
    coordination::{CoordinationCommand as Command, Isolation, Relationship, TaskState},
    ids::ThreadId,
    mobile::tasks::Task,
};
use peel::{Context, Rect, TextSnapshot, View};
use std::cell::OnceCell;

mod mobile;
#[cfg(test)]
mod tests;
mod view;

#[derive(Clone)]
pub enum Edit {
    Field(form::Field),
    Create,
    Back,
    Open(u64),
    New,
    Refresh,
    Tick,
    Acknowledge(Uuid),
    Draft(String),
    Review(usize),
    Submit(Submission),
    Finished(Uuid, Arc<Result<Outcome, Failure>>),
}

#[derive(Clone)]
pub struct Submission {
    document_id: u64,
    snapshot: Arc<TaskSnapshot>,
    id: ThreadId,
    operation: Operation,
}

#[derive(Clone, Copy)]
enum Operation {
    Send,
    Propose,
    Side,
    Verify,
    Cancel,
    Resume,
    BringBack,
    Decide(usize, bool),
}

const MESSAGE_ACCEPTED: &str = "Send message accepted by the host.";
const PROPOSAL_ACCEPTED: &str = "Guest proposal accepted by the host.";

enum Job {
    Observe,
    Refresh,
    Acknowledge,
    Write { sent: Option<(ThreadId, String)> },
}

pub(crate) struct Board {
    name: String,
    state: State,
    drafts: BTreeMap<String, String>,
    perform: Perform,
    save: SaveDraft,
    row_base: u64,
    selected: Option<ThreadId>,
    review: Option<usize>,
    form: Option<form::Form>,
    job: Option<(Uuid, Job)>,
    foreground: bool,
    watching: bool,
    resume_after_write: bool,
    online: bool,
    checked: bool,
    notice: Option<&'static str>,
    document_id: u64,
    history: OnceCell<TextSnapshot>,
}

fn active(task: &Task) -> bool {
    task.state.active() || task.state == TaskState::Ready
}

fn same_history(old: &Task, current: &Task) -> bool {
    old.live_output == current.live_output
        && old.error == current.error
        && old.messages.len() == current.messages.len()
        && old
            .messages
            .iter()
            .zip(&current.messages)
            .all(|(a, b)| a.at == b.at && a.role == b.role && a.text == b.text)
}
fn same_approvals(old: &Task, current: &Task) -> bool {
    old.approvals.len() == current.approvals.len()
        && old
            .approvals
            .iter()
            .zip(&current.approvals)
            .all(|(a, b)| a.id == b.id && a.tool == b.tool && a.input == b.input)
}

impl Board {
    pub(crate) fn new(connection: Connection) -> Self {
        Self {
            name: connection.name,
            state: connection.initial,
            drafts: connection.drafts,
            perform: connection.perform,
            save: connection.save_draft,
            row_base: 0,
            selected: None,
            review: None,
            form: None,
            job: None,
            foreground: true,
            watching: false,
            resume_after_write: false,
            online: true,
            checked: false,
            notice: None,
            document_id: 0,
            history: OnceCell::new(),
        }
    }

    fn task(&self) -> Option<&Task> {
        let id = self.selected.as_ref()?;
        let mut matching = self
            .state
            .snapshot
            .tasks
            .iter()
            .filter(|task| &task.id == id);
        let task = matching.next()?;
        matching.next().is_none().then_some(task)
    }

    fn draft(&self, task: &Task) -> &str {
        self.drafts.get(task.id.as_str()).map_or("", String::as_str)
    }

    pub(crate) fn start(&mut self, foreground: bool, cx: &mut Context<Action>) {
        self.watching = true;
        self.foreground = foreground;
        self.schedule(cx);
    }

    fn schedule(&self, cx: &mut Context<Action>) {
        if !self.foreground || !self.watching || self.job.is_some() {
            return;
        }
        let seconds = if !self.online {
            30
        } else if self.state.snapshot.tasks.iter().any(active) {
            4
        } else {
            15
        };
        cx.after(
            "tasks",
            std::time::Duration::from_secs(seconds),
            action(Edit::Tick),
        );
    }

    pub(crate) fn activate(&mut self, active: bool, cx: &mut Context<Action>) {
        if self.foreground == active {
            return;
        }
        self.foreground = active;
        if !active {
            self.checked = false;
            if matches!(self.job, None | Some((_, Job::Observe | Job::Refresh))) {
                cx.cancel("tasks");
                self.job = None;
            }
        } else if self.watching {
            if self.job.is_some() {
                self.resume_after_write = true;
            } else {
                self.run(Request::Refresh, Job::Observe, cx);
            }
        }
    }

    pub(crate) fn busy(&self) -> bool {
        matches!(
            self.job,
            Some((_, Job::Refresh | Job::Write { .. } | Job::Acknowledge))
        )
    }

    fn writable(&self) -> bool {
        self.foreground && self.online && self.state.pending.is_none() && self.job.is_none()
    }

    fn run(&mut self, request: Request, job: Job, cx: &mut Context<Action>) {
        let token = Uuid::new_v4();
        if !matches!(job, Job::Observe) {
            self.notice = None;
        }
        self.job = Some((token, job));
        self.checked = false;
        let perform = self.perform.clone();
        cx.latest("tasks", move || {
            action(Edit::Finished(token, Arc::new(perform(request))))
        });
    }

    fn save_draft(&mut self, id: &ThreadId, value: String, cx: &mut Context<Action>) {
        let result = (self.save)(id.as_str(), &value);
        if value.is_empty() {
            self.drafts.remove(id.as_str());
        } else {
            self.drafts.insert(id.to_string(), value);
        }
        match result {
            Ok(()) => self.notice = None,
            Err(Failure::Access) => self.access_changed(cx),
            Err(_) => self.notice = Some("Couldn’t save this draft on the phone."),
        }
    }

    fn access_changed(&mut self, cx: &mut Context<Action>) {
        self.online = false;
        self.watching = false;
        cx.cancel("tasks");
        cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
    }

    fn finish(&mut self, result: &Result<Outcome, Failure>, cx: &mut Context<Action>) {
        let (_, job) = self.job.take().expect("matching task request");
        match result {
            Err(Failure::Access) => self.access_changed(cx),
            Err(_) => {
                self.online = false;
                self.notice = Some("Task host unavailable. Refresh before continuing.");
            }
            Ok(Outcome::Rejected) => {
                self.notice = Some("The host declined this request.");
                if cfg!(target_os = "ios")
                    && self.foreground
                    && matches!(job, Job::Write { sent: Some(_) })
                {
                    cx.focus(if self.state.snapshot.can_control {
                        "task-send"
                    } else {
                        "task-propose"
                    });
                }
            }
            Ok(Outcome::Uncertain(marker)) => {
                self.state.pending = Some(marker.clone());
                self.review = None;
            }
            Ok(Outcome::Loaded(state) | Outcome::Accepted(state)) => {
                if self.state.snapshot.can_control != state.snapshot.can_control {
                    self.access_changed(cx);
                    return;
                }
                let prior = self.state.pending.as_ref().map(|p| p.id);
                let next = state.pending.as_ref().map(|p| p.id);
                if prior.is_some() && next.is_none() && !matches!(job, Job::Acknowledge) {
                    self.online = false;
                    self.notice = Some("Pending request changed. Reconnect to review it.");
                    return;
                }
                self.checked = self.foreground
                    && matches!(job, Job::Refresh)
                    && prior.is_some()
                    && prior == next;
                let old = &self.state.snapshot.tasks;
                let new = &state.snapshot.tasks;
                if !old.iter().map(|t| &t.id).eq(new.iter().map(|t| &t.id)) {
                    self.row_base = self.row_base.wrapping_add(old.len() as u64);
                }
                let previous = std::mem::replace(&mut self.state, state.clone());
                let retained = self.task().and_then(|current| {
                    previous
                        .snapshot
                        .tasks
                        .iter()
                        .find(|old| old.id == current.id)
                        .map(|old| (old, current))
                });
                let keep_history =
                    retained.is_some_and(|(old, current)| same_history(old, current));
                if !matches!(job, Job::Observe)
                    || !retained.is_some_and(|(old, current)| same_approvals(old, current))
                {
                    self.review = None;
                }
                if !keep_history {
                    self.history.take();
                }
                if !self.online {
                    self.notice = None;
                }
                self.online = true;
                if self.task().is_none() {
                    self.selected = None;
                }
                if let Job::Write { sent } = job {
                    if !matches!(result, Ok(Outcome::Accepted(_))) {
                        return;
                    }
                    self.form = None;
                    let submitted =
                        cfg!(target_os = "ios") && sent.is_some() && self.selected.is_some();
                    if let Some((id, text)) = sent {
                        if self
                            .drafts
                            .get(id.as_str())
                            .is_some_and(|value| value.trim() == text)
                        {
                            self.save_draft(&id, String::new(), cx);
                        }
                    }
                    if submitted && self.notice.is_none() {
                        self.notice = Some(if self.state.snapshot.can_control {
                            MESSAGE_ACCEPTED
                        } else {
                            PROPOSAL_ACCEPTED
                        });
                        if self.foreground {
                            cx.focus("task-notice");
                        }
                    } else {
                        self.notice.get_or_insert("Accepted by the host.");
                    }
                }
            }
        }
    }

    pub(crate) fn update(&mut self, edit: Edit, cx: &mut Context<Action>) {
        if let Edit::Finished(token, result) = edit {
            if self.job.as_ref().is_some_and(|(id, _)| *id == token) {
                self.finish(&result, cx);
                if std::mem::take(&mut self.resume_after_write) && self.foreground && self.watching
                {
                    self.run(Request::Refresh, Job::Observe, cx);
                } else {
                    self.schedule(cx);
                }
            }
            return;
        }
        if !self.foreground || self.busy() {
            return;
        }
        let owner = self.state.snapshot.can_control;
        match edit {
            Edit::Back => {
                self.notice = None;
                if self.review.take().is_some() {
                    cx.focus("task-review");
                } else if self.form.take().is_some() {
                    cx.focus("task-new");
                } else if self.selected.take().is_some() {
                    self.history.take();
                    cx.focus("tasks-list");
                } else {
                    cx.emit(Action::Connection(paired::Event::List));
                }
            }
            Edit::Tick if self.watching && self.job.is_none() => {
                if self.form.is_some() || self.state.pending.is_some() {
                    self.schedule(cx);
                } else {
                    self.run(Request::Refresh, Job::Observe, cx);
                }
            }
            Edit::Refresh if self.job.is_none() => self.run(Request::Refresh, Job::Refresh, cx),
            Edit::Acknowledge(id)
                if self.checked
                    && self.job.is_none()
                    && self.online
                    && self.state.pending.as_ref().is_some_and(|p| p.id == id) =>
            {
                self.run(Request::Acknowledge(id), Job::Acknowledge, cx);
            }
            Edit::Open(key) if self.selected.is_none() && self.form.is_none() => {
                let Some(task) = usize::try_from(key.wrapping_sub(self.row_base))
                    .ok()
                    .and_then(|i| self.state.snapshot.tasks.get(i))
                else {
                    return;
                };
                self.selected = Some(task.id.clone());
                if self.task().is_none() {
                    self.selected = None;
                    self.notice = Some("Duplicate task. Refresh the list.");
                    return;
                }
                self.history.take();
                self.document_id = self.document_id.wrapping_add(1);
                self.notice = None;
                cx.focus("tasks-back");
            }
            Edit::Review(index)
                if owner && self.task().is_some_and(|task| index < task.approvals.len()) =>
            {
                self.review = Some(index);
                cx.focus("task-request");
            }
            Edit::New
                if owner && self.writable() && self.form.is_none() && self.selected.is_none() =>
            {
                self.form = Some(form::Form::new(self.state.snapshot.tasks.first()));
                self.notice = None;
            }
            Edit::Field(field) if owner => {
                if let Some(form) = &mut self.form {
                    form.edit(field);
                    self.notice = None;
                }
            }
            Edit::Create if owner && self.writable() => {
                let Some(form) = &self.form else { return };
                match form.task() {
                    Err(error) => self.notice = Some(error),
                    Ok(task) => self.run(
                        Request::Submit(
                            Write::Command(Box::new(Command::Create {
                                task,
                                parent_id: None,
                            })),
                            "Create task",
                        ),
                        Job::Write { sent: None },
                        cx,
                    ),
                }
            }
            Edit::Draft(value) if self.review.is_none() => {
                if let Some(id) = self.selected.clone() {
                    self.save_draft(&id, value, cx);
                }
            }
            Edit::Submit(submission) if self.writable() => self.submit(submission, cx),
            _ => {}
        }
    }

    fn submit(&mut self, submission: Submission, cx: &mut Context<Action>) {
        use Operation::*;
        let Some(task) = self.task() else { return };
        let id = submission.id;
        let op = submission.operation;
        if self.document_id != submission.document_id
            || task.id != id
            || !Arc::ptr_eq(&self.state.snapshot, &submission.snapshot)
            || self.state.snapshot.can_control == matches!(op, Propose)
            || self.review.is_some() != matches!(op, Decide(..))
        {
            return;
        }
        let prompt = self.draft(task).trim();
        if matches!(op, Send | Propose | Side) && prompt.is_empty() {
            return;
        }
        let sent = matches!(op, Send | Propose).then(|| (id.clone(), prompt.to_owned()));
        let command = |cmd| Write::Command(Box::new(cmd));
        let (write, description) = match op {
            Send => (
                command(Command::Send {
                    id,
                    prompt: prompt.into(),
                }),
                "Send message",
            ),
            Propose => (Write::Proposal(prompt.into()), "Guest proposal"),
            Cancel if active(task) => (command(Command::Cancel { id }), "Stop task and children"),
            Resume if !active(task) => (
                command(Command::ScheduleReset { id }),
                "Resume at reported reset",
            ),
            BringBack if !active(task) && task.parent_id.is_some() => {
                (command(Command::BringBack { id }), "Bring back answer")
            }
            Side | Verify => {
                let (label, prompt, relationship) = if matches!(op, Side) {
                    ("Ask side question", prompt, Relationship::SideChat)
                } else {
                    (
                        "Verify work",
                        "Verify the work and report findings.",
                        Relationship::Verify,
                    )
                };
                (
                    command(Command::Fork {
                        id,
                        title: label.into(),
                        prompt: prompt.into(),
                        relationship,
                        model: task.model.clone(),
                        effort: None,
                        isolation: Isolation::Shared,
                    }),
                    label,
                )
            }
            Decide(index, allow) if self.review == Some(index) => {
                let Some(approval) = task.approvals.get(index) else {
                    return;
                };
                if approval.id.is_empty()
                    || task
                        .approvals
                        .iter()
                        .filter(|a| a.id == approval.id)
                        .count()
                        != 1
                {
                    return;
                }
                (
                    command(Command::Approval {
                        id,
                        request_id: approval.id.clone(),
                        allow,
                    }),
                    if allow { "Approve" } else { "Deny" },
                )
            }
            _ => return,
        };
        self.run(Request::Submit(write, description), Job::Write { sent }, cx);
    }
}
