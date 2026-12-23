use super::{Action, Context, Event, Sidebar};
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
            (Self::Project(a), Self::Project(b)) => {
                a.id == b.id && a.checkout.path == b.checkout.path
            }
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
}

#[derive(Clone)]
pub(crate) enum Change {
    Start,
    Back,
    Refresh,
    Choose(u64),
    Earlier,
    Loaded(Weak<()>, Result<Arc<Content>, String>),
}
fn act(change: Change) -> Action {
    Action::Folder(Event::Linked(change))
}
pub(crate) fn start() -> Action {
    act(Change::Start)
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
    projects: Vec<Project>,
    project: usize,
    thread: usize,
    messages: Vec<LinkedThreadMessage>,
    before: Option<String>,
    seen_cursors: HashSet<String>,
    history: Option<TextSnapshot>,
    pending: Option<Arc<()>>,
    error: Option<String>,
    local_thread: u64,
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
impl Page {
    fn new(sources: Arc<[Source]>, local_thread: u64, cx: &mut Context<Action>) -> Self {
        let mut page = Self {
            sources,
            source: 0,
            level: Level::Hosts,
            rows: Rows::default(),
            first: 0,
            projects: Vec::new(),
            project: 0,
            thread: 0,
            messages: Vec::new(),
            before: None,
            seen_cursors: HashSet::default(),
            history: None,
            pending: None,
            error: None,
            local_thread,
        };
        page.rebuild(cx);
        page
    }
    fn rebuild(&mut self, cx: &mut Context<Action>) {
        self.first += self.rows.items().len() as u64 + 1;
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
            Level::Projects => {
                for p in &self.projects {
                    rows.push(item(self.first + rows.len() as u64, &p.title, &p.path));
                }
            }
            Level::Threads => {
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
            Level::History | Level::Confirm => {}
        }
        self.rows = Rows::new(rows)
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
            });
        cx.focus_first_available(vec![
            "linked-history",
            LIST,
            "linked-refresh",
            "linked-back",
        ]);
    }
    fn choosing_host(&self) -> bool {
        matches!(self.level, Level::Hosts) && self.sources.len() > 1
    }
    pub(crate) fn view(&self) -> View<Action> {
        let host = &self.sources[self.source];
        let title = match self.level {
            Level::Hosts => "Linked projects",
            Level::Confirm | Level::Projects => &host.title,
            Level::Threads => &self.projects[self.project].title,
            Level::History => self.projects[self.project].threads[self.thread].title(),
        };
        let mut controls = vec![
            row([
                button("linked-back", "Back", back()).width(72),
                heading("linked-title", title),
                button("linked-refresh", "Refresh", act(Change::Refresh))
                    .width(88)
                    .enabled(self.pending.is_none() && !self.choosing_host()),
            ])
            .height(34)
            .gap(10)
            .center_items(),
            label(
                "linked-address",
                if self.choosing_host() {
                    "Saved environments · Read only".to_string()
                } else {
                    format!("{} · Read only", host.address)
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
                    .height(32),
                );
            }
            controls.push(
                document("linked-history", "Shared conversation", history.clone()).height(246),
            );
        } else {
            let (name, tip) = match self.level {
                Level::Hosts => (
                    "Saved environments",
                    "Choose an environment. Refresh to connect and load its shared projects.",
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
                            Level::Projects => "No shared projects.",
                            _ => "No shared conversations for this checkout.",
                        },
                    )
                    .height(36),
                );
            } else {
                let selected = match self.level {
                    Level::Hosts => self.source,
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
        self.before = None;
        self.messages.clear();
        self.seen_cursors.clear();
    }
    fn respond(&mut self, content: Content) -> Result<(), String> {
        match content {
            Content::Inventory(inventory)
                if matches!(self.level, Level::Hosts | Level::Confirm | Level::Projects) =>
            {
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
                    || summary.checkout.path != expected.checkout.path
                {
                    return Err(CHANGED.into());
                }
                let mut text = TextBuffer::default();
                text.push(&format!("{} · {:?}\n\n", summary.title, summary.state));
                for message in summary.messages {
                    text.push(&format!("{}\n{}\n\n", message.role, message.text));
                }
                if !summary.live_output.is_empty() {
                    text.push(&summary.live_output);
                }
                if let Some(error) = summary.error {
                    text.push(&format!("\n\n{error}"));
                }
                self.history = Some(text.snapshot().start_at_top(true));
                Ok(())
            }
            Content::Scheduled(mut page) if matches!(self.level, Level::History) => {
                let Thread::Scheduled { thread, .. } =
                    &self.projects[self.project].threads[self.thread]
                else {
                    return Err(CHANGED.into());
                };
                if page.thread.id != thread.id
                    || page.before.as_ref().is_some_and(|cursor| {
                        cursor.is_empty()
                            || cursor.len() > 1024
                            || !self.seen_cursors.insert(cursor.clone())
                    })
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
                let mut text = TextBuffer::default();
                text.push(&page.thread.title);
                for m in &self.messages {
                    text.push(if m.assistant {
                        "\n\nAssistant\n"
                    } else {
                        "\n\nYou\n"
                    });
                    text.push(&m.text);
                }
                self.history = Some(text.snapshot().start_at_top(true));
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
        let request = match event {
            Change::Back => {
                if self.pending.take().is_some() {
                    cx.cancel(READ);
                    self.leave_history();
                    self.projects.clear();
                    self.level = Level::Hosts;
                } else {
                    self.level = match self.level {
                        Level::Hosts => return true,
                        Level::Projects | Level::Confirm => Level::Hosts,
                        Level::Threads => Level::Projects,
                        Level::History => {
                            self.leave_history();
                            Level::Threads
                        }
                    }
                }
                self.error = None;
                self.rebuild(cx);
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
                        self.projects.clear();
                        self.level = Level::Hosts;
                        self.error = Some(e);
                    }
                    self.rebuild(cx);
                }
                return false;
            }
            _ if self.pending.is_some() => return false,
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
                    Level::Projects => {
                        self.project = index;
                        self.thread = 0;
                        self.level = Level::Threads;
                        self.rebuild(cx);
                        return false;
                    }
                    Level::Threads => {
                        self.thread = index;
                        self.level = Level::History;
                        self.request(None)
                    }
                    Level::History | Level::Confirm => return false,
                }
            }
            Change::Earlier if self.before.is_some() => self.request(self.before.clone()),
            Change::Refresh if !self.choosing_host() => {
                if matches!(self.level, Level::Threads) {
                    self.level = Level::Projects
                }
                self.leave_history();
                self.request(None)
            }
            _ => return false,
        };
        self.error = None;
        let source = self.sources[self.source].clone();
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        self.pending = Some(owner);
        cx.latest(READ, move || {
            let result = if pending.upgrade().is_some() && source.current(host.as_ref()) {
                host.read_link(source.id, request)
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
    pub(crate) fn linked_event(&mut self, change: Change, cx: &mut Context<Action>) {
        let host = self
            .dock
            .devices
            .clone()
            .filter(|_| self.has_linked_projects());
        let local_thread = self.threads[&self.current].key;
        let (slot, restore) = if let Some(picker) = &mut self.picker {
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
                cx.focus_first_available(vec!["project-filter", "device-refresh"]);
            }
            return;
        };
        if matches!(change, Change::Start) && slot.is_none() {
            let sources = host.linked_sources();
            if !sources.is_empty() {
                *slot = Some(Box::new(Page::new(sources, local_thread, cx)));
            }
        } else if let Some(page) = slot.as_deref_mut() {
            if page.local_thread != local_thread || page.input(change, host, cx) {
                *slot = None;
                cx.focus(restore);
            }
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
