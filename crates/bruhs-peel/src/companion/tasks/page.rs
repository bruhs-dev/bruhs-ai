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
    Acknowledge(Uuid),
    Draft(String),
    Review(usize),
    Submit(Submission),
    Finished(Uuid, Arc<Result<Outcome, Failure>>),
}

#[derive(Clone)]
pub struct Submission {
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

enum Job {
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
    online: bool,
    checked: bool,
    notice: Option<&'static str>,
    document_id: u64,
    history: OnceCell<TextSnapshot>,
}

fn active(task: &Task) -> bool {
    task.state.active() || task.state == TaskState::Ready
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

    pub(crate) fn activate(&mut self, active: bool, _: &mut Context<Action>) {
        self.foreground = active;
        if !active {
            self.checked = false;
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn writable(&self) -> bool {
        self.foreground && self.online && self.state.pending.is_none() && !self.busy()
    }

    fn run(&mut self, request: Request, job: Job, cx: &mut Context<Action>) {
        let token = Uuid::new_v4();
        self.job = Some((token, job));
        self.notice = None;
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
        cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
    }

    fn finish(&mut self, token: Uuid, result: &Result<Outcome, Failure>, cx: &mut Context<Action>) {
        if !self.job.as_ref().is_some_and(|(id, _)| *id == token) {
            return;
        }
        let (_, job) = self.job.take().expect("matching task request");
        match result {
            Err(Failure::Access) => self.access_changed(cx),
            Err(_) => {
                self.online = false;
                self.notice = Some("Task host unavailable. Refresh before continuing.");
            }
            Ok(Outcome::Rejected) => self.notice = Some("The host declined this request."),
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
                self.state = state.clone();
                self.history.take();
                self.review = None;
                self.online = true;
                if self.task().is_none() {
                    self.selected = None;
                }
                if let Job::Write { sent } = job {
                    if !matches!(result, Ok(Outcome::Accepted(_))) {
                        return;
                    }
                    self.form = None;
                    if let Some((id, text)) = sent {
                        if self
                            .drafts
                            .get(id.as_str())
                            .is_some_and(|value| value.trim() == text)
                        {
                            self.save_draft(&id, String::new(), cx);
                        }
                    }
                    self.notice.get_or_insert("Accepted by the host.");
                }
            }
        }
    }

    pub(crate) fn update(&mut self, edit: Edit, cx: &mut Context<Action>) {
        if let Edit::Finished(token, result) = edit {
            self.finish(token, &result, cx);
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
            Edit::Refresh => self.run(Request::Refresh, Job::Refresh, cx),
            Edit::Acknowledge(id)
                if self.checked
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
        if task.id != id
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
