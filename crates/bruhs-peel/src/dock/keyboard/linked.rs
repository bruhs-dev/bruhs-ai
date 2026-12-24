use super::*;
use crate::chat::devices::{links::Source, Host};
use bruhs_models::{
    logic::keybindings::{Delivery, EnvironmentKeybindings, EnvironmentReply, PendingEdit},
    Uuid,
};

const READ: Key = "keyboard-linked-read";
const WORK: Key = "keyboard-linked-work";
const POLL: Key = "keyboard-linked-poll";
const INTERVAL: Duration = Duration::from_secs(2);
const WAITING: &str = "Waiting for connection.";

pub(in crate::dock) struct Computer {
    pub(in crate::dock) source: Source,
    pub(in crate::dock) editable: bool,
    pub(in crate::dock) problem: Option<String>,
    checked: bool,
    shortcuts: Shortcuts,
}

impl Computer {
    fn new(source: Source) -> Self {
        Self {
            source,
            editable: false,
            problem: Some(WAITING.into()),
            checked: false,
            shortcuts: Shortcuts::new(Vec::new()),
        }
    }

    fn answered(&mut self, answer: Result<EnvironmentKeybindings, String>) {
        let (rules, editable, problem) = match answer {
            Ok(fresh) => (fresh.rules, fresh.editable, None),
            Err(error) => (Vec::new(), false, Some(error)),
        };
        self.checked = true;
        self.editable = editable;
        self.problem = problem;
        if rules != *self.shortcuts.rules {
            self.shortcuts = Shortcuts::new(rules);
        }
    }
}

#[derive(Default)]
pub(crate) struct Links {
    computers: Vec<Computer>,
    selected: Option<Uuid>,
    busy: bool,
    reading: bool,
    revision: u64,
    error: Option<String>,
    retry: Option<PendingEdit>,
}

#[derive(Clone)]
pub(crate) enum Change {
    Poll,
    Refresh,
    Read(u64, Vec<EnvironmentReply>),
    Delivered(u64, Box<Delivery>),
    Opened(Result<(), String>),
    Retry,
    Dismiss,
}

pub(in crate::dock) fn act(event: Change) -> Action {
    change(Edit::Linked(event))
}

impl Links {
    pub(in crate::dock) fn computers(&self) -> &[Computer] {
        &self.computers
    }

    pub(in crate::dock) fn busy(&self) -> bool {
        self.busy
    }

    pub(in crate::dock) fn retrying(&self) -> bool {
        self.retry.is_some()
    }

    fn selected(&self) -> Option<&Computer> {
        let id = self.selected?;
        self.computers.iter().find(|c| c.source.id == id)
    }

    pub(in crate::dock) fn shown<'a>(&'a self, local: &'a Shortcuts) -> &'a Shortcuts {
        self.selected().map_or(local, |c| &c.shortcuts)
    }

    pub(super) fn remote(&self) -> bool {
        self.selected().is_some()
    }

    pub(super) fn unavailable(&self) -> bool {
        self.selected().is_some_and(|c| c.problem.is_some())
    }

    pub(super) fn file(&self) -> Option<bool> {
        self.selected().map(|c| c.editable && !self.busy)
    }

    pub(in crate::dock) fn editable(&self) -> bool {
        !self.busy
            && self.retry.is_none()
            && self.selected().is_none_or(|c| c.editable)
            && self
                .computers
                .iter()
                .all(|c| c.editable || (c.problem.is_some() && c.checked))
    }

    pub(in crate::dock) fn status(&self) -> Option<String> {
        if self.computers.is_empty() && self.retry.is_none() && self.error.is_none() {
            return None;
        }
        if let Some(error) = &self.error {
            return Some(error.clone());
        }
        if let Some(problem) = self.computers.iter().find_map(|c| c.problem.as_ref()) {
            let count = 1 + self
                .computers
                .iter()
                .filter(|c| c.problem.is_none())
                .count();
            let plural = if count == 1 { "" } else { "s" };
            return Some(if self.editable() {
                format!("{problem} Edits apply to {count} connected environment{plural}.")
            } else {
                problem.clone()
            });
        }
        if self.busy {
            return Some("Checking linked environments…".into());
        }
        let viewing: Vec<_> = self
            .computers
            .iter()
            .filter(|c| !c.editable)
            .map(|c| c.source.title.as_str())
            .collect();
        if !viewing.is_empty() {
            return Some(format!("Read-only access on {}.", viewing.join(", ")));
        }
        Some(format!(
            "Viewing {}. Edits apply to all {} environments.",
            self.selected()
                .map_or("this machine", |c| c.source.title.as_str()),
            1 + self.computers.len()
        ))
    }

    fn sync(&mut self, sources: &[Source], selected: Option<Uuid>) {
        if !self.computers.iter().map(|c| &c.source).eq(sources) {
            let mut old = std::mem::take(&mut self.computers);
            self.computers = sources
                .iter()
                .map(
                    |source| match old.iter().position(|c| c.source == *source) {
                        Some(at) => old.swap_remove(at),
                        None => Computer::new(source.clone()),
                    },
                )
                .collect();
            self.revision += 1;
        }
        self.selected = selected;
    }

    fn answered(&mut self, replies: Vec<EnvironmentReply>) {
        for (id, answer) in replies {
            if let Some(c) = self.computers.iter_mut().find(|c| c.source.id == id) {
                c.answered(answer);
            }
        }
    }

    fn read(&mut self, host: Arc<dyn Host>, manual: bool, cx: &mut Context<Action>) {
        if self.computers.is_empty() || self.busy || self.retrying() || self.reading {
            return;
        }
        if manual {
            self.error = None;
        }
        let revision = self.revision;
        self.reading = cx.submit(READ, move || {
            act(Change::Read(revision, host.read_shortcuts(manual)))
        });
    }
}

impl Sidebar {
    fn shortcut_host(&self) -> Option<Arc<dyn Host>> {
        let writable = self.live.as_ref().is_none_or(|l| !l.read_only_store());
        self.dock
            .devices
            .clone()
            .filter(|_| cfg!(target_os = "macos") && writable)
            .filter(|_| self.dock.environments.saved.shortcuts.is_some())
    }

    pub(in crate::dock) fn sync_links(&mut self) {
        let sources = self
            .shortcut_host()
            .map(|host| host.shortcut_sources())
            .unwrap_or_default();
        let selected = self.dock.environments.saved.selected();
        self.dock.shortcut_links.sync(&sources, selected);
    }

    pub(in crate::dock) fn watch_links(&mut self, cx: &mut Context<Action>) {
        self.sync_links();
        self.read_links(true, cx);
    }

    fn read_links(&mut self, manual: bool, cx: &mut Context<Action>) {
        let Some(host) = self.shortcut_host() else {
            return;
        };
        let links = &mut self.dock.shortcut_links;
        if links.computers.is_empty() {
            return;
        }
        links.read(host, manual, cx);
        cx.after(POLL, INTERVAL, act(Change::Poll));
    }

    fn links_visible(&self) -> bool {
        match self.dock.overlay {
            Overlay::Keyboard(_) => true,
            Overlay::Settings(_) => self.dock.settings.shows_environments(),
            _ => false,
        }
    }

    pub(super) fn refresh_keyboard_page(&mut self) {
        let links = &self.dock.shortcut_links;
        if let Some(page) = &mut self.dock.keyboard {
            page.reloaded(links.shown(&self.keybindings), links.editable());
        }
    }

    pub(in crate::dock) fn view_shortcuts(
        &mut self,
        id: Option<Uuid>,
        origin: Key,
        cx: &mut Context<Action>,
    ) {
        if self.dock.shortcut_links.busy {
            return;
        }
        self.dock.environments.saved.select(id);
        self.schedule_checkpoint(cx, false);
        self.dock.settings = settings::Settings::default();
        self.open_keyboard(origin, 0, cx);
    }

    pub(super) fn shortcut_link_event(&mut self, event: Change, cx: &mut Context<Action>) {
        let links = &mut self.dock.shortcut_links;
        match event {
            Change::Poll => {
                if self.links_visible() {
                    self.read_links(false, cx);
                }
                return;
            }
            Change::Refresh => self.read_links(true, cx),
            Change::Read(revision, replies) => {
                links.reading = false;
                if revision == links.revision {
                    links.answered(replies);
                } else if self.links_visible() {
                    return self.read_links(false, cx);
                }
            }
            Change::Delivered(revision, delivery) => {
                links.busy = false;
                let Delivery {
                    pending,
                    replies,
                    error,
                } = *delivery;
                if revision == links.revision {
                    links.answered(replies.into_iter().filter(|(_, r)| r.is_ok()).collect());
                }
                if let Some(error) = error {
                    cx.announce(&error);
                    links.error = Some(error);
                    links.retry = Some(pending);
                } else {
                    self.finish_shortcut(&pending.edit, cx);
                }
            }
            Change::Opened(result) => {
                links.busy = false;
                links.error = result.err();
                if let Some(error) = &links.error {
                    cx.announce(error);
                }
            }
            Change::Retry if !links.busy => {
                if let Some(pending) = links.retry.take() {
                    self.send_shortcut(pending, cx);
                }
            }
            Change::Dismiss if !links.busy => {
                links.retry = None;
                links.error = None;
                cx.focus_first_available(vec![LIST, FILTER]);
            }
            Change::Retry | Change::Dismiss => return,
        }
        self.refresh_keyboard_page();
    }

    pub(super) fn save_shortcut(&mut self, edit: KeybindingEdit, cx: &mut Context<Action>) {
        let targets = self.shortcut_targets();
        if !targets.is_empty() {
            self.send_shortcut(PendingEdit::new(edit, targets), cx);
        } else if self.apply_shortcut(&edit, cx).is_err() {
            return;
        }
        let links = &self.dock.shortcut_links;
        let Some(page) = &mut self.dock.keyboard else {
            return;
        };
        let query = if page.choosing {
            String::new()
        } else {
            std::mem::take(&mut page.query)
        };
        let shown = links.shown(&self.keybindings);
        *page = Keyboard::new(shown, query, false, links.editable());
        cx.focus(if page.rows().items().is_empty() {
            FILTER
        } else {
            LIST
        });
    }

    fn finish_shortcut(&mut self, edit: &KeybindingEdit, cx: &mut Context<Action>) {
        if let Err(error) = self.apply_shortcut(edit, cx) {
            cx.announce(error);
            self.dock.shortcut_links.error = Some(error.into());
        }
    }

    fn apply_shortcut(
        &mut self,
        edit: &KeybindingEdit,
        cx: &mut Context<Action>,
    ) -> Result<(), &'static str> {
        let rules = &self.keybindings.rules;
        let mut next = rules.as_ref().clone();
        edit.apply(&mut next)?;
        let before = match edit {
            KeybindingEdit::Upsert { replace, .. } => replace.as_ref(),
            KeybindingEdit::Remove { rule } => Some(rule),
        };
        let removed = (next.len() < rules.len())
            .then(|| rules.iter().position(|r| Some(r) == before))
            .flatten();
        self.keybindings = Shortcuts::custom(next);
        self.shortcuts_saved(removed, true, cx);
        Ok(())
    }

    fn shortcut_targets(&self) -> std::collections::BTreeSet<Uuid> {
        let computers = &self.dock.shortcut_links.computers;
        computers
            .iter()
            .filter(|c| c.editable)
            .map(|c| c.source.id)
            .collect()
    }

    fn send_shortcut(&mut self, pending: PendingEdit, cx: &mut Context<Action>) {
        let host = self.shortcut_host();
        let links = &mut self.dock.shortcut_links;
        let linked = |c: &Computer| pending.targets.contains(&c.source.id);
        let Some(host) = host.filter(|_| links.computers.iter().any(linked)) else {
            links.error = None;
            return self.finish_shortcut(&pending.edit, cx);
        };
        links.revision += 1;
        links.error = None;
        let revision = links.revision;
        let edit = pending.clone();
        links.busy = cx.submit(WORK, move || {
            act(Change::Delivered(
                revision,
                Box::new(host.send_shortcut(edit)),
            ))
        });
        if !links.busy {
            links.error = Some("Wait for the other shortcut change to finish.".into());
            links.retry = Some(pending);
        }
    }

    pub(super) fn open_linked_file(&mut self, cx: &mut Context<Action>) -> bool {
        let host = self.shortcut_host();
        let links = &mut self.dock.shortcut_links;
        let Some(open) = links.file() else {
            return false;
        };
        if let (true, Some(host), Some(id)) = (open, host, links.selected) {
            links.revision += 1;
            links.busy = cx.submit(WORK, move || {
                act(Change::Opened(host.open_shortcut_file(id)))
            });
            self.refresh_keyboard_page();
        }
        true
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests;
