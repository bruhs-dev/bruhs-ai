use super::*;
use bruhs_models::{reactive::*, AutomationState, EpochMs};
use peel::TextSnapshot;
use std::sync::Arc;
mod service;
mod threads;
pub use service::AutomationHost;
#[cfg(target_os = "macos")]
pub use service::{ComputerFeed, FeedConnector, ScreenUpdate};
use service::{Data, Intent};
mod branches;
mod checkout;
mod conversation;
mod destination;
mod editor;
use editor::{Editor, Field, Timing};
mod cards;
mod record;
mod scheduled;
mod view;

pub(super) const READ: Key = "automation-read";
pub(super) const HISTORY: Key = "automation-runs";
const MODELS: Key = "automation-models";
const SAVE: Key = "automation-save";
const LIST: Key = "automation-list";

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Tab {
    #[default]
    Local,
    Scheduled,
    Agents,
    Grants,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Reload,
    Loaded(Arc<Data>),
    Tab(Tab),
    Open(u64),
    Row(u64, Key),
    Back,
    History,
    Runs(String, Result<Arc<[ReactiveRun]>, String>),
    New,
    Modify,
    Toggle,
    Run,
    Delete,
    Conversation(conversation::Change),
    Models(u64, Result<Arc<Vec<String>>, String>),
    Field(Field, String),
    Timing(Timing),
    Day(u8),
    Branch(branches::Change),
    Thread(threads::Change),
    Workspace(checkout::Change),
    ChooseDestination,
    SetDestination(u64),
    NextModel,
    Review,
    Confirm(u64),
    Saved(u64, Result<Arc<ReactiveSnapshot>, String>),
    Cancel,
    Discard,
}

fn edit(event: Edit) -> Action {
    action(Event::Automation(event))
}

#[derive(Default)]
pub(crate) struct Automations {
    pub(crate) host: Option<Arc<dyn AutomationHost>>,
    data: Arc<Data>,
    routine: Option<ReactiveAgent>,
    loading: bool,
    tab: Tab,
    rows: Rows,
    scheduled_cards: Option<Box<cards::Cards>>,
    from_list: bool,
    targets: Vec<usize>,
    first: u64,
    active: Option<usize>,
    detail: Option<TextSnapshot>,
    history: bool,
    fetching: bool,
    error: Option<String>,
    editor: Option<Editor>,
    conversations: conversation::Conversations,
    pub(crate) linked: Option<Box<crate::projects::links::Page>>,
    sequence: u64,
}

impl Automations {
    pub(super) fn cancel(&self) -> Option<Action> {
        if let Some(back) = self.conversations.back() {
            return Some(back);
        }
        self.active.map(|_| {
            edit(if self.history && !self.from_list {
                Edit::History
            } else {
                Edit::Back
            })
        })
    }
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some() || self.linked.is_some()
    }

    pub(crate) fn offers_linked_tasks(&self) -> bool {
        self.tab == Tab::Scheduled
            && self.host.is_some()
            && self.routine.is_none()
            && self.editor.is_none()
            && self.active.is_none()
            && !self.loading
            && !self.conversations.visible()
    }
    fn task(&self) -> Option<AutomationSetup> {
        let snapshot = self.data.remote.as_ref()?;
        let sub = snapshot.subscriptions.get(self.active?)?;
        AutomationSetup::from_subscription(snapshot, sub)
    }
    fn browse(&mut self, tab: Tab, cx: &mut Context<Action>) {
        cx.cancel(HISTORY);
        self.tab = tab;
        self.active = None;
        self.history = false;
        self.from_list = false;
        self.fetching = false;
        self.error = None;
        self.detail = (tab == Tab::Grants && self.data.local_loaded)
            .then(|| record::grants(&self.data.local));
        self.first += self.targets.len() as u64 + 1;
        self.targets.clear();
        let scheduled =
            cfg!(target_os = "macos") && tab == Tab::Scheduled && self.routine.is_none();
        let mut rows = Vec::new();
        if tab == Tab::Local {
            for (i, w) in self.data.local.workflows.iter().enumerate() {
                self.targets.push(i);
                rows.push(
                    Item::new(self.first + i as u64, w.title.as_str())
                        .detail(format!("{} steps", w.steps.len()))
                        .trailing(format!("{:?}", w.status)),
                );
            }
        } else if matches!(tab, Tab::Scheduled | Tab::Agents) {
            if let Some(snapshot) = self.data.remote.as_ref() {
                for (i, sub) in snapshot.subscriptions.iter().enumerate() {
                    if self.routine.as_ref().is_some_and(|a| a.id != sub.agent_id) {
                        continue;
                    }
                    let Some(task) = AutomationSetup::from_subscription(snapshot, sub) else {
                        continue;
                    };
                    if self.routine.is_none()
                        && task.source.kind.is_scheduled_task() != (tab == Tab::Scheduled)
                    {
                        continue;
                    }
                    let key = self.first + rows.len() as u64;
                    rows.push(if scheduled {
                        scheduled::item(key, &task, snapshot)
                    } else {
                        Item::new(key, task.title())
                            .detail(record::schedule(&task.source.kind))
                            .trailing(if task.enabled() { "Active" } else { "Paused" })
                    });
                    self.targets.push(i);
                }
            }
        }
        self.scheduled_cards = None;
        if scheduled {
            let switches = Rows::new(rows).expect("unique scheduled task rows");
            self.rows = scheduled::read_only(&switches);
            self.scheduled_cards = Some(Box::new(cards::Cards::new(switches)));
        } else {
            self.rows = view::rows(rows);
        }
        if !self.targets.is_empty() {
            cx.select(LIST, self.first);
        }
    }
    fn open(&mut self, index: usize, history: bool, cx: &mut Context<Action>) {
        cx.cancel(HISTORY);
        self.active = Some(index);
        self.history = history;
        self.fetching = false;
        self.error = None;
        if self.tab == Tab::Local {
            self.detail = Some(record::local(&self.data.local, index, history));
        } else if let (Some(task), Some(snapshot)) = (self.task(), self.data.remote.as_ref()) {
            self.detail = Some(if history {
                if let Some(host) = self.host.clone() {
                    let id = task.subscription.id.clone();
                    let agent = task.agent.id.clone();
                    self.fetching = true;
                    cx.latest(HISTORY, move || {
                        edit(Edit::Runs(id, host.runs(&agent).map(Arc::from)))
                    });
                }
                record::history(&task, &snapshot.runs)
            } else {
                record::task(snapshot, &task, None, None)
            });
        }
        cx.focus(if history {
            "automation-history"
        } else {
            "automation-back"
        });
    }
    fn close_editor(&mut self, cx: &mut Context<Action>) {
        cx.cancel(MODELS);
        let Some(form) = self.editor.take() else {
            return;
        };
        if std::mem::take(&mut self.from_list) {
            if let Some(index) = self.active.take() {
                self.focus_task(index, cx);
                return;
            }
        }
        cx.focus(if form.new {
            "automation-new"
        } else if matches!(form.plan, Some(Intent::Toggle(_))) {
            "automation-toggle"
        } else if matches!(form.plan, Some(Intent::Run(_))) {
            "automation-run"
        } else if matches!(form.plan, Some(Intent::Delete)) {
            "automation-delete"
        } else {
            "automation-edit"
        });
    }
    fn form_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        let Some(form) = &mut self.editor else { return };
        if !matches!(event, Edit::Models(..)) {
            if form.thread_picker.is_some() || matches!(event, Edit::Thread(_)) {
                return self.thread_event(event, cx);
            }
            if form.choosing_destination {
                form.destination_event(event, cx);
                return;
            }
            if form.branches.is_some() || matches!(event, Edit::Branch(_)) {
                return self.branch_event(event, cx);
            }
        }
        if let Edit::Saved(id, result) = event {
            if form.id != id || !form.saving {
                return;
            }
            form.saving = false;
            match result {
                Err(error) => {
                    if matches!(form.plan, Some(Intent::Run(_) | Intent::Delete)) {
                        cx.announce(&error);
                    }
                    form.error = Some(error);
                }
                Ok(snapshot) => {
                    if let Some(Intent::Run(run_id)) = &form.plan {
                        if let Some(run) = snapshot.runs.iter().find(|r| &r.id == run_id) {
                            cx.announce(&format!("Manual run. {}", run_label(run.status)));
                        }
                    }
                    let id = &form.original.subscription.id;
                    let index = snapshot.subscriptions.iter().position(|sub| sub.id == *id);
                    self.editor = None;
                    self.data = Arc::new(Data {
                        zone: self.data.zone.clone(),
                        local: self.data.local.clone(),
                        local_loaded: self.data.local_loaded,
                        remote: Some(Arc::unwrap_or_clone(snapshot)),
                        error: self.data.error.clone(),
                    });
                    let from_list = self.from_list;
                    self.browse(self.tab, cx);
                    if let Some(index) = index {
                        if from_list {
                            self.focus_task(index, cx);
                        } else {
                            self.open(index, false, cx);
                        }
                    } else {
                        cx.announce("Scheduled task deleted.");
                        cx.focus(if self.targets.is_empty() {
                            "automation-new"
                        } else {
                            LIST
                        });
                    }
                }
            }
            return;
        }
        if form.saving {
            return;
        }
        match event {
            Edit::Models(id, result) if id == form.id && form.checking => {
                form.checking = false;
                match result {
                    Err(error) => form.access_error = Some(error),
                    Ok(choices) => {
                        form.models = Arc::unwrap_or_clone(choices);
                        if form.new && !form.locked && !form.models.contains(&form.model) {
                            form.model.clone_from(&form.models[0]);
                        }
                    }
                }
            }
            Edit::Cancel => {
                if matches!(form.plan, Some(Intent::Save(..))) {
                    form.plan = None;
                    form.error = None;
                    cx.focus("automation-title");
                } else if form.discard {
                    form.discard = false;
                    cx.focus("automation-title");
                } else if form.dirty {
                    form.discard = true;
                    cx.focus("automation-cancel");
                } else {
                    self.close_editor(cx);
                }
            }
            Edit::Discard if form.discard => self.close_editor(cx),
            _ if form.discard => {}
            Edit::Confirm(review) if review == form.id => {
                let (Some(intent), Some(host)) = (form.plan.clone(), self.host.clone()) else {
                    return;
                };
                let id = form.id;
                let sub = form.original.subscription.id.clone();
                let data = self.data.clone();
                form.error = None;
                form.saving = cx.submit(SAVE, move || {
                    let snapshot = data
                        .remote
                        .as_ref()
                        .expect("editor requires saved snapshot");
                    edit(Edit::Saved(
                        id,
                        service::commit(host.as_ref(), snapshot, &sub, intent).map(Arc::new),
                    ))
                });
            }
            _ if form.plan.is_some() => {}
            Edit::Field(field, text) => form.change(field, text),
            Edit::Day(day) if form.timing == Timing::Daily && (1..=7).contains(&day) => {
                form.toggle_day(day)
            }
            Edit::Timing(timing) => {
                if timing == Timing::Once && form.instant.is_none() {
                    form.seed_once();
                }
                form.dirty |= form.timing != timing;
                form.timing = timing;
                form.error = None;
                if timing != Timing::Keep {
                    cx.focus("automation-time");
                }
            }
            Edit::Workspace(action) => form.change_workspace(action),
            Edit::ChooseDestination if form.can_change_destination => {
                form.choosing_destination = true;
                cx.focus(destination::LIST);
            }
            Edit::NextModel => form.next_model(),
            Edit::Review => match form.build() {
                Ok(plan) => {
                    form.error = None;
                    form.plan = Some(plan);
                    cx.focus("automation-cancel");
                }
                Err(error) => form.error = Some(error),
            },
            _ => {}
        }
    }
}

impl Sidebar {
    pub(crate) fn automations_available(&self) -> bool {
        self.dock.automations.host.is_some() || self.dock.library.available()
    }
    pub(super) fn can_change_automations(&self) -> bool {
        self.dock.automations.host.is_some()
            && (!self.dock.library.available() || self.dock.library.writable)
            && !self
                .live
                .as_ref()
                .is_some_and(|live| live.read_only_store())
    }
    pub(crate) fn open_automations(&mut self, scheduled: bool, cx: &mut Context<Action>) {
        if !self.automations_available() || self.dock.open() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        self.dock.page = Page::Automations;
        self.dock.automations.routine = None;
        self.dock.automations.tab = if scheduled || !self.dock.library.available() {
            Tab::Scheduled
        } else {
            Tab::Local
        };
        self.load_automations(cx);
    }
    pub(super) fn open_routines(&mut self, cx: &mut Context<Action>) {
        self.dock.automations.routine = self.dock.crew.routine_agent().cloned();
        self.dock.automations.tab = Tab::Scheduled;
        self.load_automations(cx);
    }
    pub(super) fn load_automations(&mut self, cx: &mut Context<Action>) {
        self.dock.automations.leave_conversation(cx);
        let routine = self.dock.automations.routine.clone();
        let path = if routine.is_some() {
            None
        } else {
            self.dock.library.source.clone()
        };
        let page = &mut self.dock.automations;
        let host = page.host.clone();
        page.loading = true;
        page.data = Arc::default();
        page.browse(page.tab, cx);
        cx.latest(READ, move || {
            let mut data = service::load(path.as_deref(), host.as_deref());
            if let (Some(owner), Some(snapshot)) = (&routine, &data.remote) {
                if !service::current_owner(snapshot, owner) {
                    data.remote = None;
                    data.error =
                        Some("This bruh changed. Refresh Crew to reopen its routines.".into());
                }
            }
            edit(Edit::Loaded(Arc::new(data)))
        });
        cx.focus(if page.routine.is_some() {
            "crew-routines"
        } else {
            "automation-reload"
        });
    }
    pub(super) fn automation_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        if self.dock.automations.linked.is_some() {
            return;
        }
        if let Edit::Conversation(ref change) = event {
            if self.dock.automations.returned(change, cx) {
                return;
            }
        }
        let routine = self.dock.page == Page::Crew
            && self.dock.crew.routine_agent().is_some()
            && self.dock.crew.routine_agent() == self.dock.automations.routine.as_ref();
        if self.dock.page != Page::Automations && !routine {
            return;
        }
        if let Edit::Conversation(change) = event {
            if !routine {
                self.scheduled_chat(change, cx);
            }
            return;
        }
        if self.dock.automations.conversations.visible() {
            if matches!(event, Edit::Tab(_)) {
                self.dock.automations.leave_conversation(cx);
            } else {
                return;
            }
        }
        let writable =
            self.can_change_automations() && (!routine || self.dock.crew.routines_writable());
        let page = &mut self.dock.automations;
        if page.editing() {
            if writable || matches!(event, Edit::Cancel | Edit::Discard | Edit::Saved(..)) {
                let saved = routine && matches!(event, Edit::Saved(_, Ok(_)));
                page.form_event(event, cx);
                if saved && !page.editing() {
                    if let Some(snapshot) = &page.data.remote {
                        if let Some(owner) = self.dock.crew.saved_routine(snapshot.clone()) {
                            page.routine = Some(owner);
                        }
                    }
                }
            }
            return;
        }
        let event = if let Edit::Row(key, command) = event {
            let Some(change) = page.scheduled_action(key, command, writable, cx) else {
                return;
            };
            change
        } else {
            event
        };
        match event {
            Edit::Loaded(data) if page.loading => {
                page.loading = false;
                page.data = data;
                page.browse(page.tab, cx);
            }
            _ if page.loading => {}
            Edit::Reload if routine => self.crew_event(super::crew::Edit::Reload, cx),
            Edit::Reload => self.load_automations(cx),
            Edit::Tab(tab) if !routine => {
                let available = match tab {
                    Tab::Grants | Tab::Local => self.dock.library.available(),
                    _ => page.host.is_some(),
                };
                if available {
                    page.browse(tab, cx);
                }
            }
            Edit::Open(key) if page.active.is_none() => {
                if let Some(&index) = key
                    .checked_sub(page.first)
                    .and_then(|n| page.targets.get(usize::try_from(n).ok()?))
                {
                    page.open(index, false, cx);
                }
            }
            Edit::Back => {
                if let Some(index) = page.active {
                    page.browse(page.tab, cx);
                    page.focus_task(index, cx);
                }
            }
            Edit::History => {
                if let Some(index) = page.active {
                    page.from_list = false;
                    page.open(index, !page.history, cx);
                }
            }
            Edit::Runs(id, result) if page.history && page.fetching => {
                if let Some(task) = page.task().filter(|task| task.subscription.id == id) {
                    page.fetching = false;
                    match result {
                        Ok(runs) => page.detail = Some(record::history(&task, &runs)),
                        Err(error) => page.error = Some(error),
                    }
                }
            }
            Edit::New | Edit::Modify | Edit::Toggle | Edit::Run | Edit::Delete
                if writable && page.tab == Tab::Scheduled && !page.history =>
            {
                let (Some(snapshot), Some(host)) = (&page.data.remote, page.host.clone()) else {
                    return;
                };
                let task = page.task();
                if matches!(event, Edit::New) != task.is_none() {
                    return;
                }
                if matches!(event, Edit::Delete)
                    && (routine || !task.as_ref().is_some_and(service::can_delete))
                {
                    return;
                }
                if matches!(event, Edit::Run)
                    && (routine || !task.as_ref().is_some_and(service::can_run))
                {
                    return;
                }
                if matches!(event, Edit::Modify)
                    && task.as_ref().is_some_and(|task| {
                        !task.source.kind.is_scheduled_task()
                            || matches!(task.source.kind, SourceKind::Webhook)
                    })
                {
                    return;
                }
                let thread = &self.threads[&self.current];
                if matches!(event, Edit::New) && !routine && project_folder(thread).is_none() {
                    return;
                }
                page.sequence += 1;
                let id = page.sequence;
                let mut form = Editor::new(
                    id,
                    snapshot,
                    task,
                    thread.reply.project_path().to_owned(),
                    thread.model.id.clone(),
                );
                if !matches!(form.original.source.kind, SourceKind::Calendar { .. })
                    && !page.data.zone.is_empty()
                {
                    form.zone.clone_from(&page.data.zone);
                }
                if let Some(owner) = page.routine.as_ref().filter(|_| form.new) {
                    form.bind_routine(owner);
                }
                if matches!(event, Edit::Delete) {
                    form.plan = Some(Intent::Delete);
                    cx.focus("automation-cancel");
                } else if matches!(event, Edit::Run) {
                    form.plan = Some(Intent::Run(bruhs_models::Uuid::new_v4().to_string()));
                    cx.focus("automation-cancel");
                } else if matches!(event, Edit::Toggle) {
                    form.plan = Some(Intent::Toggle(!form.original.enabled()));
                    cx.focus("automation-cancel");
                } else {
                    form.checking = true;
                    let project = form.original.agent.project_path.clone();
                    let owner = page.routine.clone();
                    cx.latest(MODELS, move || {
                        edit(Edit::Models(
                            id,
                            service::choices(host.as_ref(), &project, owner.as_ref()).map(Arc::new),
                        ))
                    });
                    cx.focus("automation-title");
                }
                page.editor = Some(form);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
