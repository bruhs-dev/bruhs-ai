use super::{Action, Context, Event, Sidebar};
use crate::appearance;
use bruhs_models::{
    coordination::linked_thread::{LinkedThread, LinkedThreadSummary},
    reactive::{LinkedThreadMessage, LinkedThreadPage, ScheduledThreadLink},
    Uuid,
};
use peel::{
    button, column, document, heading, label, list_box, row, ControlStyle, Item, Rows, TextBuffer,
    TextSnapshot, View,
};
use std::{
    collections::HashSet,
    sync::{Arc, Weak},
};

mod project;
mod transcript;
mod workspace;
pub use project::{Decision, Operation, Target, Update};
mod reply;
mod scheduled;
pub use reply::Reply;

const READ: &str = "linked-read";
const LIST: &str = "linked-list";
const CHANGED: &str = "The shared conversation changed. Refresh the environment and try again.";

#[derive(Clone, PartialEq, Eq)]
pub struct Source {
    pub id: Uuid,
    pub title: String,
    pub address: String,
}
impl Source {
    fn current(&self, host: &dyn crate::chat::devices::Host) -> bool {
        host.linked_sources()
            .iter()
            .filter(|s| s.id == self.id)
            .eq(std::iter::once(self))
    }
}
/// Where a computer that shares its projects can be reached.
pub enum Address {
    Https(String),
    /// The connected SSH environment with this profile.
    Tunnel(Uuid),
}
pub struct LinkRequest {
    pub address: Address,
    pub token: peel::SecretText,
}
/// A verified link, as the desktop saves it. It never holds the token.
#[derive(Clone)]
pub struct Linked {
    pub record: serde_json::Value,
    /// The saved link this one takes over from, when its destination changed.
    pub replaced: Option<Uuid>,
}
pub struct Inventory {
    pub projects: Vec<Project>,
}
pub struct Project {
    pub title: String,
    pub path: String,
    pub threads: Vec<Thread>,
}
#[derive(Clone)]
pub enum Thread {
    Project(LinkedThreadSummary),
    Scheduled {
        task: String,
        title: String,
        thread: ScheduledThreadLink,
    },
}
impl Thread {
    pub fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => a.id == b.id && a.checkout == b.checkout,
            (
                Self::Scheduled {
                    task: a, thread: x, ..
                },
                Self::Scheduled {
                    task: b, thread: y, ..
                },
            ) => a == b && x.id == y.id,
            _ => false,
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Project(p) => &p.title,
            Self::Scheduled { title, .. } => title,
        }
    }
}
pub enum Request {
    Inventory,
    ScheduledInventory,
    Open {
        path: String,
        thread: Thread,
        before: Option<String>,
    },
}
pub enum Content {
    Inventory(Inventory),
    Project(Box<LinkedThread>),
    Scheduled(LinkedThreadPage),
    WithReply(Box<Content>),
}

#[derive(Clone)]
pub(crate) enum Change {
    Start,
    Scheduled,
    Back,
    Refresh,
    Reconnect,
    Reply(reply::Edit),
    Project(project::Edit),
    Link(transcript::Link),
    Choose(u64),
    Switch(u64),
    Earlier,
    Loaded(Weak<()>, Result<Arc<Content>, String>),
}
fn act(change: Change) -> Action {
    Action::Folder(Event::Linked(change))
}
pub(crate) fn start() -> Action {
    act(Change::Start)
}
pub(crate) fn scheduled() -> Action {
    act(Change::Scheduled)
}
pub(crate) fn back() -> Action {
    act(Change::Back)
}

enum Level {
    Hosts,
    Confirm,
    Projects,
    Threads,
    History,
}

pub(crate) struct Page {
    sources: Arc<[Source]>,
    source: usize,
    level: Level,
    rows: Rows,
    first: u64,
    scheduled: bool,
    projects: Vec<Project>,
    project: usize,
    thread: usize,
    messages: Vec<LinkedThreadMessage>,
    before: Option<String>,
    seen_cursors: HashSet<String>,
    history: Option<TextSnapshot>,
    transcript: Option<Box<transcript::Transcript>>,
    pending: Option<Arc<()>>,
    error: Option<String>,
    local_thread: u64,
    draft: reply::Draft,
    controls: Box<project::Controls>,
    favorites: std::collections::BTreeSet<String>,
    reconnectable: HashSet<Uuid>,
    refreshing: bool,
}

fn item(id: u64, title: &str, subtitle: &str) -> Item {
    let name = if title.trim().is_empty() {
        "Untitled"
    } else {
        title
    };
    Item::new(id, bruhs_models::secrets::review_text(name))
        .detail(bruhs_models::secrets::review_text(subtitle))
}
fn shared_rows(rows: Vec<Item>) -> Rows {
    Rows::new(rows)
        .expect("unique shared rows")
        .with_tooltips()
        .with_cells(54, |item, theme| {
            column([
                label("linked-name", item.label.as_ref()).height(20),
                label("linked-detail", item.detail.as_deref().unwrap_or_default())
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        ..Default::default()
                    })
                    .height(18),
            ])
            .gap(2)
            .padding_xy(10, 7)
        })
}
impl Page {
    fn new(
        sources: Arc<[Source]>,
        scheduled: bool,
        local_thread: u64,
        host: &dyn crate::chat::devices::Host,
        cx: &mut Context<Action>,
    ) -> Self {
        let mut page = Self {
            reconnectable: sources
                .iter()
                .filter(|s| host.can_reconnect(s.id))
                .map(|s| s.id)
                .collect(),
            draft: Default::default(),
            controls: Default::default(),
            favorites: Default::default(),
            refreshing: false,
            sources,
            source: 0,
            level: Level::Hosts,
            rows: Rows::default(),
            first: 0,
            scheduled,
            projects: Vec::new(),
            project: 0,
            thread: 0,
            messages: Vec::new(),
            before: None,
            seen_cursors: HashSet::default(),
            history: None,
            transcript: None,
            pending: None,
            error: None,
            local_thread,
        };
        page.rebuild(cx);
        page
    }
    fn scheduled_rows(&self) -> impl Iterator<Item = (usize, usize, &str, &str)> {
        self.projects.iter().enumerate().flat_map(|(project, p)| {
            p.threads.iter().enumerate().filter_map(move |(index, t)| {
                let Thread::Scheduled { title, thread, .. } = t else {
                    return None;
                };
                Some((project, index, title.as_str(), thread.title.as_str()))
            })
        })
    }
    fn rebuild(&mut self, cx: &mut Context<Action>) {
        if self.project_open() {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let count = self.projects[self.project].threads.len() as u64;
            self.first = NEXT.fetch_add(count + 1, Ordering::Relaxed);
        } else {
            self.first += self.rows.items().len() as u64 + 1;
        }
        let mut rows = Vec::new();
        match self.level {
            Level::Hosts => {
                for host in self.sources.iter() {
                    rows.push(item(
                        self.first + rows.len() as u64,
                        &host.title,
                        &host.address,
                    ));
                }
            }
            Level::Projects if self.scheduled => {
                for (project, _, title, thread) in self.scheduled_rows() {
                    let detail = format!("{} · {}", self.projects[project].title, thread);
                    rows.push(item(self.first + rows.len() as u64, title, &detail));
                }
            }
            Level::Projects => {
                for p in &self.projects {
                    rows.push(item(self.first + rows.len() as u64, &p.title, &p.path));
                }
            }
            Level::Threads | Level::History
                if matches!(self.level, Level::Threads) || self.project_open() =>
            {
                for thread in &self.projects[self.project].threads {
                    let detail = match thread {
                        Thread::Project(summary) => {
                            format!("Project thread · {}", summary.checkout.model)
                        }
                        Thread::Scheduled { thread, .. } => {
                            format!("Scheduled task · {}", thread.title)
                        }
                    };
                    rows.push(item(
                        self.first + rows.len() as u64,
                        thread.title(),
                        &detail,
                    ));
                }
            }
            Level::Threads | Level::History | Level::Confirm => {}
        }
        self.rows = shared_rows(rows);
        cx.focus_first_available(vec![
            "linked-reply",
            "linked-history",
            LIST,
            "linked-refresh",
            "linked-back",
        ]);
    }
    fn choosing_host(&self) -> bool {
        matches!(self.level, Level::Hosts) && self.sources.len() > 1
    }
    pub(crate) fn view(&self, shortcut: bruhs_ui::input::SendShortcut) -> View<Action> {
        let host = &self.sources[self.source];
        let shortcut = if self.project_target().is_some() {
            shortcut
        } else {
            Default::default()
        };
        let title = match self.level {
            Level::Hosts if self.scheduled => "Shared task conversations",
            Level::Hosts => "Linked projects",
            Level::Confirm | Level::Projects => &host.title,
            Level::Threads => &self.projects[self.project].title,
            Level::History => self.projects[self.project].threads[self.thread].title(),
        };
        if self.draft.reviewing() {
            return self.draft.review();
        }
        if let Some(page) = self.project_overlay() {
            return page;
        }
        let mut header = vec![
            button("linked-back", "Back", back())
                .width(72)
                .enabled(!self.draft.sending()),
            appearance::page_title("linked-title", title),
        ];
        let enabled = self.pending.is_none() && !self.choosing_host() && !self.draft.sending();
        if matches!(self.level, Level::Threads) && self.controls.can_start {
            header.push(
                button(
                    "linked-new-thread",
                    "New thread",
                    project::new_thread(self.first),
                )
                .width(108)
                .enabled(enabled),
            );
        }
        if self.reconnectable.contains(&host.id) && !self.choosing_host() {
            header.push(
                button("linked-reconnect", "Reconnect", act(Change::Reconnect))
                    .width(104)
                    .enabled(enabled),
            );
        }
        header.push(
            button("linked-refresh", "Refresh", act(Change::Refresh))
                .width(88)
                .enabled(enabled),
        );
        let mut controls = vec![
            row(header).height(34).gap(10).center_items(),
            label(
                "linked-address",
                if self.choosing_host() {
                    "Saved environments".to_string()
                } else if matches!(self.level, Level::History) && self.pending.is_none() {
                    let access = if self.draft.allowed() {
                        "Replies enabled"
                    } else {
                        "Read only"
                    };
                    format!("{} · {} · {access}", host.title, host.address)
                } else {
                    host.address.clone()
                },
            )
            .height(24),
        ];
        if self.pending.is_some() {
            controls.push(label("linked-busy", "Checking shared access…").height(38));
        } else if matches!(self.level, Level::Confirm) {
            controls.push(
                label(
                    "linked-hint",
                    "Refresh to connect and load the projects shared by this environment.",
                )
                .control_style(ControlStyle {
                    wrap_label: true,
                    ..Default::default()
                })
                .height(54),
            );
        } else if let Some(history) = &self.history {
            if self.before.is_some() {
                controls.push(
                    button(
                        "linked-earlier",
                        "Load earlier messages",
                        act(Change::Earlier),
                    )
                    .height(32)
                    .enabled(!self.draft.sending()),
                );
            }
            controls.push(self.project_document(history.clone()));
            if let Some(target) = self.project_target() {
                controls.push(self.project_bar(target))
            }
            if self.draft.composing() {
                controls.push(self.draft.composer(shortcut))
            }
        } else if matches!(self.level, Level::History) {
            controls.push(
                label("linked-error", self.error.as_deref().unwrap_or(CHANGED))
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(48),
            );
            controls.push(self.draft.composer(shortcut));
        } else {
            let (name, tip) = match self.level {
                Level::Hosts => (
                    "Saved environments",
                    "Choose an environment. Refresh to connect and load its shared projects.",
                ),
                Level::Projects if self.scheduled => (
                    "Shared task conversations",
                    "Choose a scheduled task to read its conversation on this host.",
                ),
                Level::Projects => (
                    "Shared checkouts",
                    "Choose a checkout to view its shared conversations.",
                ),
                Level::Threads => (
                    "Shared conversations",
                    "Choose a conversation to read it here. The host controls access.",
                ),
                Level::History | Level::Confirm => unreachable!(),
            };
            if let Some(error) = &self.error {
                controls.push(
                    label("linked-error", error.as_str())
                        .control_style(ControlStyle {
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(48),
                );
            } else {
                controls.push(
                    label("linked-hint", tip)
                        .control_style(ControlStyle {
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(42),
                );
            }
            if self.rows.items().is_empty() {
                controls.push(
                    label(
                        "linked-empty",
                        match self.level {
                            Level::Projects if self.scheduled => "No shared task conversations.",
                            Level::Projects => "No shared projects.",
                            _ => "No shared conversations for this checkout.",
                        },
                    )
                    .height(36),
                );
            } else {
                let selected = match self.level {
                    Level::Hosts => self.source,
                    Level::Projects if self.scheduled => self
                        .scheduled_rows()
                        .position(|(p, t, ..)| p == self.project && t == self.thread)
                        .unwrap_or_default(),
                    Level::Projects => self.project,
                    _ => self.thread,
                };
                controls.push(
                    list_box(LIST, name, self.rows.clone(), |id| act(Change::Choose(id)))
                        .initial_selection(self.first + selected as u64)
                        .wrap_navigation()
                        .height(230),
                );
            }
        }
        column(controls).gap(10)
    }
    fn leave_history(&mut self) {
        self.history = None;
        self.transcript = None;
        self.before = None;
        self.messages.clear();
        self.seen_cursors.clear();
        self.refreshing = false;
        self.draft.authorize(false, None);
    }
    fn respond(&mut self, content: Content) -> Result<(), String> {
        let (writable, content) = match content {
            Content::WithReply(page) => (true, *page),
            page => (false, page),
        };
        match content {
            Content::Inventory(inventory)
                if matches!(self.level, Level::Hosts | Level::Confirm | Level::Projects) =>
            {
                self.controls.can_start = writable && !self.scheduled;
                self.projects = inventory.projects;
                self.project = 0;
                self.thread = 0;
                self.level = Level::Projects;
                Ok(())
            }
            Content::Project(summary) if matches!(self.level, Level::History) => {
                let p = &self.projects[self.project];
                let Thread::Project(expected) = &p.threads[self.thread] else {
                    return Err(CHANGED.into());
                };
                if summary.id != expected.id
                    || summary.checkout.path != p.path
                    || summary.checkout != expected.checkout
                {
                    return Err(CHANGED.into());
                }
                self.draft.authorize(writable, Some(summary.state));
                self.controls.loaded(&summary);
                if let Thread::Project(t) = &mut self.projects[self.project].threads[self.thread] {
                    t.title = summary.title.clone()
                }
                if cfg!(target_os = "macos") {
                    self.render_project(*summary);
                    return Ok(());
                }
                let mut text = TextBuffer::default();
                text.push(&format!(
                    "{} · {}\n\n",
                    summary.title,
                    project::status(summary.state)
                ));
                for message in summary.messages {
                    text.push(&format!("{}\n{}\n\n", message.role, message.text));
                }
                if !summary.live_output.is_empty() {
                    text.push(&summary.live_output);
                }
                if let Some(error) = summary.error {
                    text.push(&format!("\n\n{error}"));
                }
                self.history = Some(text.snapshot().start_at_top(!self.refreshing));
                Ok(())
            }
            Content::Scheduled(mut page) if matches!(self.level, Level::History) => {
                let Thread::Scheduled { thread, .. } =
                    &mut self.projects[self.project].threads[self.thread]
                else {
                    return Err(CHANGED.into());
                };
                if page.thread.id != thread.id
                    || page
                        .before
                        .as_ref()
                        .is_some_and(|c| c.is_empty() || c.len() > 1024)
                {
                    return Err(CHANGED.into());
                }
                let overlap = if self.refreshing {
                    page.messages
                        .first()
                        .and_then(|first| self.messages.iter().position(|m| m.key == first.key))
                        .filter(|i| *i > 0)
                } else {
                    None
                };
                let prepend = !self.refreshing && !self.messages.is_empty();
                if self.refreshing
                    && self.history.is_some()
                    && (thread.title == page.thread.title
                        || (cfg!(target_os = "macos") && page.thread.title.trim().is_empty()))
                    && (overlap.is_some() || self.before == page.before)
                {
                    let current = &self.messages[overlap.unwrap_or_default()..];
                    if current.len() == page.messages.len()
                        && current.iter().zip(&page.messages).all(|(old, new)| {
                            old.key == new.key
                                && old.assistant == new.assistant
                                && old.text == new.text
                        })
                    {
                        self.draft.authorize(writable, None);
                        return Ok(());
                    }
                }
                if let Some(index) = overlap {
                    self.messages.truncate(index);
                    self.messages.append(&mut page.messages);
                    page.messages = std::mem::take(&mut self.messages);
                    page.before = self.before.clone();
                } else if self.refreshing {
                    self.messages.clear();
                    self.seen_cursors.clear();
                }
                if overlap.is_none()
                    && page
                        .before
                        .as_ref()
                        .is_some_and(|c| !self.seen_cursors.insert(c.clone()))
                {
                    return Err(CHANGED.into());
                }
                let mut keys = HashSet::new();
                let mut bytes = 0usize;
                for m in page.messages.iter().chain(&self.messages) {
                    bytes = bytes
                        .saturating_add(m.text.len())
                        .saturating_add(m.key.len());
                    if m.key.is_empty() || !keys.insert(m.key.as_str()) || bytes > 8 * 1024 * 1024 {
                        return Err(CHANGED.into());
                    }
                }
                page.messages.append(&mut self.messages);
                self.messages = page.messages;
                self.before = page.before;
                self.draft.authorize(writable, None);
                if !cfg!(target_os = "macos") || !page.thread.title.trim().is_empty() {
                    thread.title = page.thread.title;
                }
                self.history = Some(scheduled::history(&thread.title, &self.messages, prepend));
                Ok(())
            }
            _ => Err(CHANGED.into()),
        }
    }
    fn request(&self, before: Option<String>) -> Request {
        if matches!(self.level, Level::History) {
            let project = &self.projects[self.project];
            Request::Open {
                path: project.path.clone(),
                thread: project.threads[self.thread].clone(),
                before,
            }
        } else if self.scheduled {
            Request::ScheduledInventory
        } else {
            Request::Inventory
        }
    }
    fn input(
        &mut self,
        event: Change,
        host: Arc<dyn crate::chat::devices::Host>,
        cx: &mut Context<Action>,
    ) -> bool {
        let Some(event) = self.route_project(event, host.clone(), cx) else {
            return false;
        };
        let event = match event {
            Change::Reply(edit) => match self.reply_event(edit, host.clone(), cx) {
                Some(next) => next,
                None => return false,
            },
            event => event,
        };
        if self.draft.sending() || (self.draft.reviewing() && !matches!(event, Change::Back)) {
            return false;
        }
        let reconnect = matches!(event, Change::Reconnect);
        let request = match event {
            Change::Back => {
                if self.draft.dirty() {
                    if self.pending.is_some() {
                        cx.announce("Checking shared access…");
                        return false;
                    }
                    self.draft.confirm(cx);
                    return false;
                }
                if self.pending.take().is_some()
                    || self.error.is_some() && matches!(self.level, Level::History)
                {
                    cx.cancel(READ);
                    self.controls.reset();
                    self.draft = Default::default();
                    self.leave_history();
                    self.projects.clear();
                    self.level = Level::Hosts;
                } else {
                    self.level = match self.level {
                        Level::Hosts => return true,
                        Level::Projects | Level::Confirm => Level::Hosts,
                        Level::Threads => Level::Projects,
                        Level::History => {
                            self.leave_project();
                            self.leave_history();
                            if self.scheduled {
                                Level::Projects
                            } else {
                                Level::Threads
                            }
                        }
                    }
                }
                self.error = None;
                self.rebuild(cx);
                self.follow_history(cx);
                return false;
            }
            Change::Loaded(weak, result) => {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| Weak::ptr_eq(&weak, &Arc::downgrade(p)))
                {
                    self.pending = None;
                    let source = &self.sources[self.source];
                    let result = if source.current(host.as_ref()) {
                        result
                    } else {
                        Err(CHANGED.into())
                    };
                    if let Err(e) = result
                        .and_then(|r| Arc::try_unwrap(r).map_err(|_| CHANGED.to_string()))
                        .and_then(|r| self.respond(r))
                    {
                        self.leave_history();
                        if !self.draft.dirty() {
                            self.projects.clear();
                            self.level = Level::Hosts;
                        }
                        self.error = Some(e);
                    }
                    self.rebuild(cx);
                    self.follow_history(cx);
                }
                return false;
            }
            _ if self.pending.is_some() => return false,
            Change::Switch(id) if self.project_open() => {
                let Some(index) = id
                    .checked_sub(self.first)
                    .and_then(|i| usize::try_from(i).ok())
                    .filter(|i| *i < self.rows.items().len() && *i != self.thread)
                else {
                    return false;
                };
                if self.draft.dirty() {
                    self.draft.confirm(cx);
                    self.draft.switch = Some(id);
                    return false;
                }
                self.leave_project();
                self.leave_history();
                self.thread = index;
                self.draft.bind();
                self.request(None)
            }
            Change::Choose(key) => {
                let Some(index) = key
                    .checked_sub(self.first)
                    .and_then(|id| usize::try_from(id).ok())
                    .filter(|i| *i < self.rows.items().len())
                else {
                    return false;
                };
                match self.level {
                    Level::Hosts => {
                        if self.choosing_host() {
                            self.level = Level::Confirm;
                            self.rebuild(cx);
                        }
                        self.source = index;
                        self.error = None;
                        cx.focus("linked-refresh");
                        return false;
                    }
                    Level::Projects if self.scheduled => {
                        let selected = self.scheduled_rows().nth(index).map(|(p, t, ..)| (p, t));
                        let Some((project, thread)) = selected else {
                            return false;
                        };
                        self.project = project;
                        self.thread = thread;
                        self.controls.reset();
                        self.draft.bind();
                        self.level = Level::History;
                        self.request(None)
                    }
                    Level::Projects => {
                        self.project = index;
                        self.thread = 0;
                        self.level = Level::Threads;
                        self.rebuild(cx);
                        return false;
                    }
                    Level::Threads => {
                        self.thread = index;
                        self.controls.reset();
                        self.draft.bind();
                        self.level = Level::History;
                        self.request(None)
                    }
                    Level::History | Level::Confirm => return false,
                }
            }
            Change::Earlier if self.before.is_some() => {
                self.refreshing = false;
                self.request(self.before.clone())
            }
            Change::Refresh | Change::Reconnect if !self.choosing_host() => {
                let id = self.sources[self.source].id;
                if reconnect && !(self.reconnectable.contains(&id) && host.can_reconnect(id)) {
                    return false;
                }
                if matches!(self.level, Level::Threads) {
                    self.level = Level::Projects
                }
                self.history = None;
                self.transcript = None;
                self.refreshing = matches!(self.level, Level::History);
                self.request(None)
            }
            _ => return false,
        };
        self.pause_following(cx);
        self.error = None;
        let source = self.sources[self.source].clone();
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        self.pending = Some(owner);
        cx.latest(READ, move || {
            let result = if pending.upgrade().is_some() && source.current(host.as_ref()) {
                let connect = if reconnect {
                    host.reconnect_link(source.id, pending.clone())
                } else {
                    Ok(())
                };
                connect.and_then(|()| {
                    if pending.upgrade().is_some() && source.current(host.as_ref()) {
                        host.read_link(source.id, request)
                    } else {
                        Err(CHANGED.into())
                    }
                })
            } else {
                Err(CHANGED.into())
            };
            act(Change::Loaded(pending, result.map(Arc::new)))
        });
        false
    }
}

impl Sidebar {
    pub(crate) fn has_linked_projects(&self) -> bool {
        self.devices_available()
            && self.live.as_ref().is_some_and(|l| !l.read_only_store())
            && (!self.dock.library.available() || self.dock.library.writable)
            && self
                .dock
                .devices
                .as_ref()
                .is_some_and(|h| !h.linked_sources().is_empty())
    }
    /// The models starred here, for the model lists of linked computers. They stay on this one.
    fn linked_favorites(&self) -> std::collections::BTreeSet<String> {
        if self.dock.environments.saved.favorites == Some(true) {
            self.models.favorites.clone()
        } else {
            Default::default()
        }
    }
    pub(crate) fn linked_event(&mut self, change: Change, cx: &mut Context<Action>) {
        let host = self
            .dock
            .devices
            .clone()
            .filter(|_| self.has_linked_projects());
        let local_thread = self.threads[&self.current].key;
        let backend = self.panel.service.clone();
        let favorites = self.linked_favorites();
        let scheduled = matches!(change, Change::Scheduled);
        let (slot, restore) = if self.dock.page == crate::dock::Page::Automations
            && (scheduled || self.dock.automations.linked.is_some())
        {
            if scheduled
                && (!cfg!(target_os = "macos")
                    || self.dock.open()
                    || !self.dock.automations.offers_linked_tasks())
            {
                return;
            }
            (&mut self.dock.automations.linked, "automation-linked")
        } else if scheduled {
            return;
        } else if let Some(picker) = &mut self.picker {
            if picker.browser.is_some() || self.dock.page != crate::dock::Page::Chat {
                return;
            }
            (&mut picker.links, "linked-projects")
        } else if let Some(slot) = self.linked_devices_slot() {
            (slot, "linked-projects")
        } else {
            return;
        };
        let Some(host) = host else {
            if slot.take().is_some() {
                cx.cancel(READ);
                cx.focus_first_available(vec![
                    "project-filter",
                    "device-refresh",
                    "automation-reload",
                ]);
            }
            return;
        };
        if matches!(change, Change::Start | Change::Scheduled) && slot.is_none() {
            let sources = host.linked_sources();
            if !sources.is_empty() {
                *slot = Some(Box::new(Page::new(
                    sources,
                    scheduled,
                    local_thread,
                    host.as_ref(),
                    cx,
                )));
            }
        } else if let Some(page) = slot.as_deref_mut() {
            page.favorites = favorites;
            if let Change::Link(link) = change {
                if page.local_thread == local_thread
                    && page.sources[page.source].current(host.as_ref())
                {
                    page.follow_link(link, backend, cx);
                }
                return;
            }
            if page.local_thread != local_thread || page.input(change, host, cx) {
                *slot = None;
                cx.focus(restore);
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
