use super::*;
use crate::chat::devices::Host;
use bruhs_models::{
    coordination::{
        linked_thread::{CheckoutContext, LinkedAttachment},
        PendingApproval, TaskState,
    },
    delivery::{
        generation::{model_options, GenerationOptions, OptionKind},
        writer_catalog::WriterCatalog,
    },
    ids::ThreadId,
    runtime_models::favorite_key,
    EpochMs,
};
use std::path::PathBuf;

mod files;
mod view;
mod watch;

pub(super) fn status(state: TaskState) -> &'static str {
    match state {
        TaskState::Ready => "Ready",
        TaskState::Running => "Running",
        TaskState::WaitingApproval => "Needs approval",
        TaskState::WaitingChild => "Waiting for a subtask",
        TaskState::Completed => "Completed",
        TaskState::Failed => "Failed",
        TaskState::Cancelled => "Cancelled",
        TaskState::Interrupted => "Interrupted",
        TaskState::Limited => "Limit reached",
    }
}

const WORK: &str = "linked-project-operation";
const CHOICES: &str = "linked-options";
const FIELD: &str = "linked-reply";

/// The thread and checkout reviewed in the foreground, including unsent conversations.
#[derive(Clone)]
pub struct Target {
    pub thread: LinkedThreadSummary,
    pub fresh: bool,
}

/// A decision to revalidate against the current thread immediately before posting.
#[derive(Clone)]
pub enum Decision {
    Stop {
        last: Option<EpochMs>,
    },
    Approval {
        expected: PendingApproval,
        allow: bool,
    },
    Model(String),
    Option(OptionKind, String),
}

pub enum Operation {
    Checkout(String),
    Models(Target),
    Act(Target, Decision),
    Upload {
        target: Target,
        path: PathBuf,
        prior: Vec<LinkedAttachment>,
    },
}

pub enum Update {
    Checkout(CheckoutContext),
    Models(WriterCatalog),
    Acted(ThreadId),
    Uploaded(LinkedAttachment),
}

#[derive(Clone)]
pub(crate) enum Edit {
    New(u64),
    Show(u64, Screen),
    Select(u64),
    Confirm(u64, bool),
    Decide(u64, bool),
    Pick(u64),
    Picked(u64, Option<Arc<Vec<PathBuf>>>),
    Finish(Weak<()>, Result<Arc<Update>, String>),
    Poll(Weak<()>),
    Polled(Weak<()>, Result<Arc<Content>, String>),
}

fn event(value: Edit) -> Action {
    act(Change::Project(value))
}
pub(super) fn new_thread(key: u64) -> Action {
    event(Edit::New(key))
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    #[default]
    Chat,
    Models,
    Settings,
    Files,
    Stop,
    Approval(usize),
}

enum Pending {
    New,
    Verify,
    Models,
    Act(Decision),
    Upload(String),
}
#[derive(Default)]
pub(super) struct Controls {
    pub(super) can_start: bool,
    pub(super) options: GenerationOptions,
    generation: u64,
    watcher: Arc<()>,
    state: Option<TaskState>,
    last: Option<EpochMs>,
    approvals: Vec<PendingApproval>,
    preview: std::sync::OnceLock<(TextSnapshot, u16)>,
    screen: Screen,
    models: WriterCatalog,
    pending: Option<(Arc<()>, Pending)>,
    error: Option<String>,
    picked: Option<u64>,
    transfer: files::Transfer,
}
fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1 << 20, Ordering::Relaxed)
}
impl Controls {
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.picked.is_some()
    }
    fn active(&self) -> bool {
        self.state
            .is_some_and(|s| s.active() || s == TaskState::Ready)
    }
    pub(super) fn reset(&mut self) {
        *self = Self {
            can_start: self.can_start,
            generation: next_id(),
            ..Default::default()
        }
    }
    pub(super) fn loaded(&mut self, thread: &LinkedThread) {
        self.reset();
        self.approvals.clone_from(&thread.approvals);
        self.options.clone_from(&thread.options);
        self.state = Some(thread.state);
        self.last = thread.messages.last().map(|m| m.at);
    }
    fn screen(&mut self, screen: Screen, cx: &mut Context<Action>) {
        self.generation = next_id();
        self.error = None;
        self.screen = screen;
        cx.focus_first_available(vec![
            CHOICES,
            "linked-review-cancel",
            "linked-select-files",
            FIELD,
            "linked-back",
        ])
    }
    fn run(
        &mut self,
        host: Arc<dyn Host>,
        source: Source,
        reconnect: bool,
        op: Operation,
        pending: Pending,
        cx: &mut Context<Action>,
    ) {
        let owner = Arc::new(());
        let weak = Arc::downgrade(&owner);
        if cx.submit(WORK, move || {
            let check = || {
                if weak.upgrade().is_some() && source.current(host.as_ref()) {
                    Ok(())
                } else {
                    Err(CHANGED.to_owned())
                }
            };
            let result = check().and_then(|()| {
                if reconnect {
                    host.reconnect_link(source.id, weak.clone())?;
                    check()?;
                }
                host.project_link(source.id, op, weak.clone())
            });
            event(Edit::Finish(weak, result.map(Arc::new)))
        }) {
            self.pending = Some((owner, pending));
            self.error = None;
        } else {
            cx.announce("Wait for the other project action to finish.")
        }
    }
}

impl Page {
    pub(super) fn leave_project(&mut self) {
        if self.draft.fresh {
            self.projects[self.project].threads.pop();
            self.thread = 0;
        }
        self.controls.reset();
        self.draft = Default::default();
    }

    pub(super) fn project_target(&self) -> Option<&LinkedThreadSummary> {
        if !matches!(self.level, Level::History) || !self.draft.allowed() || self.history.is_none()
        {
            return None;
        }
        match &self.projects[self.project].threads[self.thread] {
            Thread::Project(summary) => Some(summary),
            _ => None,
        }
    }
    fn target(&self) -> Option<Target> {
        Some(Target {
            thread: self.project_target()?.clone(),
            fresh: self.draft.fresh,
        })
    }
    fn fresh_history(&mut self) {
        let project = &self.projects[self.project];
        let Thread::Project(summary) = &project.threads[self.thread] else {
            return;
        };
        let mut body = TextBuffer::default();
        body.push(&format!(
            "{}\n{}\n\nBranch  {}\nModel   {}\n\nThis conversation will run on {}.",
            project.title,
            project.path,
            summary.checkout.branch.as_deref().unwrap_or("Default"),
            summary.checkout.model,
            self.sources[self.source].title
        ));
        self.error = None;
        self.history = Some(body.snapshot().start_at_top(true));
        self.draft.authorize(true, None);
    }

    pub(super) fn route_project(
        &mut self,
        change: Change,
        host: Arc<dyn Host>,
        cx: &mut Context<Action>,
    ) -> Option<Change> {
        let source = self.sources[self.source].clone();
        if let Change::Project(Edit::Poll(token)) = change {
            self.poll(token, host, None, cx);
            return None;
        }
        if let Change::Project(Edit::Polled(token, result)) = change {
            self.poll(token, host, Some(result), cx);
            return None;
        }
        if let Change::Project(Edit::Finish(token, result)) = change {
            if self
                .controls
                .pending
                .as_ref()
                .is_none_or(|(p, _)| !token.ptr_eq(&Arc::downgrade(p)))
            {
                return None;
            }
            let (_, pending) = self.controls.pending.take()?;
            let result = if source.current(host.as_ref()) {
                result.and_then(|r| Arc::try_unwrap(r).map_err(|_| CHANGED.into()))
            } else {
                Err(CHANGED.into())
            };
            return self.finish_project(pending, result, host, cx);
        }
        if self.controls.pending.is_some() {
            return None;
        }
        if let Change::Project(Edit::Picked(key, paths)) = change {
            if self.controls.picked == Some(key) {
                self.controls.picked = None;
                self.files_picked(paths, cx);
            }
            return None;
        }
        if self.controls.busy() {
            return None;
        }
        if self.draft.sending() || self.draft.reviewing() || self.pending.is_some() {
            return (!matches!(change, Change::Project(_))).then_some(change);
        }
        if self.controls.screen != Screen::Chat {
            if matches!(change, Change::Back) {
                self.controls.transfer = Default::default();
                self.controls.screen(Screen::Chat, cx);
                return None;
            }
            if !matches!(change, Change::Project(_)) {
                return None;
            }
        }
        if matches!(change, Change::Refresh | Change::Reconnect) && self.draft.fresh {
            let reconnect = matches!(change, Change::Reconnect);
            if reconnect && !host.can_reconnect(source.id) {
                return None;
            }
            let path = self.projects[self.project].path.clone();
            self.controls.run(
                host,
                source,
                reconnect,
                Operation::Checkout(path),
                Pending::Verify,
                cx,
            );
            return None;
        }
        let Change::Project(edit) = change else {
            return Some(change);
        };
        if let Edit::New(first) = edit {
            if matches!(self.level, Level::Threads)
                && first == self.first
                && self.controls.can_start
            {
                let path = self.projects[self.project].path.clone();
                self.controls.run(
                    host,
                    source,
                    false,
                    Operation::Checkout(path),
                    Pending::New,
                    cx,
                );
            }
            return None;
        }
        let target = self.target()?;
        let key = self.controls.generation;
        match edit {
            Edit::Show(k, screen) if k == key => {
                let controls = &mut self.controls;
                match screen {
                    Screen::Stop if controls.active() => controls.screen(screen, cx),
                    Screen::Approval(index) if index < controls.approvals.len() => {
                        controls.screen(screen, cx)
                    }
                    Screen::Models if !controls.active() && !self.draft.locked() => controls.run(
                        host,
                        source,
                        false,
                        Operation::Models(target),
                        Pending::Models,
                        cx,
                    ),
                    Screen::Settings if !controls.active() && !self.draft.locked() => {
                        controls.screen(screen, cx)
                    }
                    Screen::Files if !self.draft.locked() => controls.screen(screen, cx),
                    _ => {}
                }
            }
            Edit::Select(row) => {
                let index = usize::try_from(row.checked_sub(key)?).ok()?;
                let decision = match self.controls.screen {
                    Screen::Models => {
                        Decision::Model(self.controls.models.models.get(index)?.id.clone())
                    }
                    Screen::Settings => {
                        let (kind, value, _) =
                            self.option_rows(&target.thread).into_iter().nth(index)?;
                        Decision::Option(kind, value)
                    }
                    Screen::Files => {
                        if index < self.draft.files.len() && !self.draft.locked() {
                            self.draft.files.remove(index);
                            self.controls.screen(Screen::Files, cx);
                        }
                        return None;
                    }
                    _ => return None,
                };
                self.apply_choice(target, decision, host, cx);
            }
            Edit::Decide(k, allow) if k == key && self.controls.screen == Screen::Chat => {
                let [request] = self.controls.approvals.as_slice() else {
                    return None;
                };
                if self.draft.locked() || target.fresh || request.id.is_empty() {
                    return None;
                }
                let decision = Decision::Approval {
                    expected: request.clone(),
                    allow,
                };
                self.apply_choice(target, decision, host, cx);
            }
            Edit::Confirm(k, allow) if k == key => {
                let decision = match self.controls.screen {
                    Screen::Stop if allow && self.controls.active() => Decision::Stop {
                        last: self.controls.last,
                    },
                    Screen::Approval(index) => Decision::Approval {
                        expected: self.controls.approvals.get(index)?.clone(),
                        allow,
                    },
                    Screen::Files if allow => {
                        self.upload_next(host, cx);
                        return None;
                    }
                    _ => return None,
                };
                self.apply_choice(target, decision, host, cx);
            }
            Edit::Pick(k)
                if k == key && self.controls.screen == Screen::Files && !self.draft.locked() =>
            {
                self.pick_files(cx)
            }
            _ => {}
        }
        None
    }

    fn apply_choice(
        &mut self,
        target: Target,
        decision: Decision,
        host: Arc<dyn Host>,
        cx: &mut Context<Action>,
    ) {
        if target.fresh {
            if self.draft.locked() {
                return;
            }
            self.update_model(decision);
            self.fresh_history();
            self.controls.screen(Screen::Chat, cx);
        } else {
            let source = self.sources[self.source].clone();
            self.controls.run(
                host,
                source,
                false,
                Operation::Act(target, decision.clone()),
                Pending::Act(decision),
                cx,
            );
        }
    }
    fn update_model(&mut self, decision: Decision) {
        let Thread::Project(t) = &mut self.projects[self.project].threads[self.thread] else {
            return;
        };
        match decision {
            Decision::Model(model) if model != t.checkout.model => {
                t.checkout.model = model;
                self.controls.options = Default::default();
            }
            Decision::Option(kind, value) => {
                if let Some(option) = model_options(&t.checkout.model)
                    .iter()
                    .find(|o| o.kind == kind)
                {
                    self.controls.options.set(option, &value);
                }
            }
            _ => {}
        }
    }

    fn finish_project(
        &mut self,
        pending: Pending,
        result: Result<Update, String>,
        host: Arc<dyn Host>,
        cx: &mut Context<Action>,
    ) -> Option<Change> {
        let project = &mut self.projects[self.project];
        match (pending, result) {
            (Pending::New, Ok(Update::Checkout(checkout)))
                if checkout.path == project.path && !checkout.model.trim().is_empty() =>
            {
                self.thread = project.threads.len();
                project.threads.push(Thread::Project(LinkedThreadSummary {
                    id: ThreadId::new_v4(),
                    title: "New project thread".into(),
                    checkout,
                    updated_at: EpochMs::UNIX_EPOCH,
                }));
                self.level = Level::History;
                self.draft.bind();
                self.draft.fresh = true;
                self.controls.reset();
                self.fresh_history();
                self.rebuild(cx);
            }
            (Pending::Verify, Ok(Update::Checkout(checkout))) if matches!(&project.threads[self.thread],Thread::Project(t) if t.checkout.path==checkout.path&&t.checkout.branch==checkout.branch) =>
            {
                self.fresh_history();
                self.controls.screen(Screen::Chat, cx);
            }
            (Pending::Models, Ok(Update::Models(mut models))) => {
                models
                    .models
                    .sort_by_key(|m| !self.favorites.contains(&favorite_key(&m.id)));
                self.controls.models = models;
                self.controls.screen(Screen::Models, cx);
            }
            (Pending::Act(choice), Ok(Update::Acted(id))) if matches!(&project.threads[self.thread],Thread::Project(t)if t.id==id) =>
            {
                self.update_model(choice);
                self.controls.screen(Screen::Chat, cx);
                return Some(Change::Refresh);
            }
            (Pending::Upload(name), Ok(Update::Uploaded(file)))
                if file.bytes > 0
                    && file.name == name
                    && !file.id.is_empty()
                    && !self.draft.files.iter().any(|f| f.id == file.id) =>
            {
                self.draft.files.push(file);
                self.file_uploaded(host, cx);
            }
            (pending, result) => {
                let message = result.err().unwrap_or_else(|| CHANGED.into());
                cx.announce(&message);
                if matches!(pending, Pending::New) {
                    self.controls.can_start = false;
                    self.projects.clear();
                    self.level = Level::Hosts;
                    self.rebuild(cx);
                    self.error = Some(message);
                    cx.focus("linked-refresh");
                    return None;
                }
                if matches!(pending, Pending::Upload(..))
                    && self.sources[self.source].current(host.as_ref())
                {
                    self.controls.error = Some(message);
                    return None;
                }
                self.controls.transfer = Default::default();
                self.controls.screen(Screen::Chat, cx);
                self.draft.notice = Some(message.clone());
                if self.draft.fresh {
                    self.draft.authorize(false, None);
                    self.history = None;
                    self.error = Some(message);
                    return None;
                }
                return Some(Change::Refresh);
            }
        }
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
