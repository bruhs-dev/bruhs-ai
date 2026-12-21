use super::{Event as PlaceEvent, Service};
use crate::{appearance, Action, Sidebar, Thread};
use bruhs_models::logic::run_place::WorkspaceChoice;
use peel::{column, label, list_box, Context, Item, Key, Rows, View};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) const MENU: Key = "branch-menu";
const SUMMARY: &str = "git-summary";
const SWITCH: &str = "git-switch";
const MENU_WIDTH: u16 = 200;
const MENU_MAX: u16 = 256;
const MENU_ROW: u16 = 30;
const EMPTY: &str = "No branches";
const NAME: &str = "Switch git branch";

/// What the composer shows about a folder's repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitSummary {
    /// The checked out branch. None when HEAD is detached or the folder is
    /// not a repository.
    pub current: Option<String>,
    /// Local branches, current first, then most recent commit first.
    pub branches: Vec<String>,
    /// Uncommitted entries.
    pub dirty: usize,
}

/// Desktop Git services behind the composer's branch chip. Both methods
/// may block and run on a worker.
pub trait GitHost: Send + Sync {
    /// Branches and status of the repository at `dir`. A folder that is not
    /// a repository, or a git failure, has no branches and nothing dirty.
    fn summary(&self, dir: &Path) -> GitSummary;
    /// Check out `branch` in `dir`. The host validates the name so it can
    /// never act as an option or a pathspec.
    fn switch_branch(&self, dir: &Path, branch: &str) -> Result<(), String>;
}

impl crate::chat::DesktopServices {
    /// Show the branch chip, its dirty-file count and the branch switcher.
    #[must_use]
    pub fn with_git(mut self, host: impl GitHost + 'static) -> Self {
        self.git = Some(Arc::new(host));
        self
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) host: Option<Arc<dyn GitHost>>,
    info: HashMap<String, GitSummary>,
    menu: Option<u64>,
    base: Option<(String, String)>,
    pending: Option<(PathBuf, String)>,
}

#[derive(Clone, Debug)]
pub(crate) enum Event {
    Toggle,
    Dismiss,
    Loaded(String, GitSummary),
    Pick(u64),
    Switched(String),
}

pub(crate) struct Chip<'a> {
    pub(crate) branch: &'a str,
    pub(crate) title: &'static str,
    pub(crate) menu: bool,
    pub(crate) dirty: usize,
}

impl State {
    pub(crate) fn summary(&self, thread: &Thread) -> Option<&GitSummary> {
        self.info.get(thread.reply.project_path())
    }

    pub(crate) fn base(&self, thread: &Thread) -> Option<&str> {
        self.base
            .as_ref()
            .filter(|(root, _)| root == thread.reply.settings_path())
            .map(|(_, branch)| branch.as_str())
    }

    pub(crate) fn current<'a>(&'a self, thread: &Thread) -> Option<&'a str> {
        self.summary(thread)?.current.as_deref()
    }

    pub(crate) fn menu_closed(&mut self) {
        self.menu = None;
    }

    pub(crate) fn open(&self, key: u64) -> bool {
        self.menu == Some(key)
    }

    fn switch(&mut self, dir: PathBuf, branch: String, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let pick = (dir.clone(), branch.clone());
        let started = cx.submit(SWITCH, move || {
            let _outcome = host.switch_branch(&dir, &branch);
            Action::Placement(PlaceEvent::Branch(Event::Switched(
                dir.to_string_lossy().into_owned(),
            )))
        });
        if !started {
            self.pending = Some(pick);
        }
    }
}

impl Service {
    pub(crate) fn branch_chip<'a>(&'a self, thread: &'a Thread) -> Option<Chip<'a>> {
        let place = thread.reply.place();
        let started = place.has_place();
        let choice = self.choice(thread);
        let git = &self.git;
        let base = (!started && choice == WorkspaceChoice::NewWorktree)
            .then(|| git.base(thread))
            .flatten();
        let previous = !started && choice == WorkspaceChoice::PreviousWorktree;
        let checkout = git.summary(thread).filter(|_| !previous);
        let branch = base
            .or_else(|| checkout.and_then(|info| info.current.as_deref()))
            .or_else(|| self.branch(thread))?;
        let title = if !started && choice == WorkspaceChoice::NewWorktree {
            "Base branch (⌘⇧G)"
        } else if previous {
            "Previous worktree (⌘⇧G)"
        } else {
            "Switch branch (⌘⇧G)"
        };
        let dirty = if started || choice == WorkspaceChoice::Checkout {
            checkout
                .filter(|info| info.current.as_deref() == Some(branch))
                .map_or(0, |info| info.dirty)
        } else {
            0
        };
        Some(Chip {
            branch,
            title,
            menu: !previous && git.host.is_some(),
            dirty,
        })
    }

    fn marked<'a>(&'a self, thread: &'a Thread) -> Option<&'a str> {
        let started = thread.reply.place().has_place();
        if !started && self.choice(thread) == WorkspaceChoice::NewWorktree {
            if let Some(base) = self.git.base(thread) {
                return Some(base);
            }
        }
        self.git.current(thread)
    }

    pub(crate) fn branch_menu(&self, thread: &Thread) -> Option<(View<Action>, u16)> {
        if !self.git.open(thread.key) {
            return None;
        }
        Some(self.branch_options(thread).view(MENU, |id| {
            Action::Placement(PlaceEvent::Branch(Event::Pick(id)))
        }))
    }

    pub(crate) fn branch_options(&self, thread: &Thread) -> Options {
        let branches = self
            .git
            .summary(thread)
            .map(|info| info.branches.as_slice())
            .unwrap_or_default();
        let rows = Rows::new(
            (0u64..)
                .zip(branches)
                .map(|(id, name)| Item::new(id, name.as_str())),
        )
        .expect("one row per branch");
        let selected = self
            .marked(thread)
            .and_then(|mark| branches.iter().position(|name| name == mark))
            .and_then(|index| u64::try_from(index).ok());
        Options { rows, selected }
    }

    pub(crate) fn choose_branch(
        &mut self,
        thread: &Thread,
        branch: String,
        cx: &mut Context<Action>,
    ) {
        if self.branch_chip(thread).is_none_or(|chip| !chip.menu)
            || !self
                .git
                .summary(thread)
                .is_some_and(|info| info.branches.contains(&branch))
        {
            return;
        }
        let started = thread.reply.place().has_place();
        match self.choice(thread) {
            WorkspaceChoice::NewWorktree if !started => {
                self.git.base = Some((thread.reply.settings_path().to_owned(), branch));
            }
            WorkspaceChoice::PreviousWorktree if !started => {}
            _ => {
                let dir = PathBuf::from(thread.reply.project_path());
                self.git.switch(dir, branch, cx);
            }
        }
    }
}

pub(crate) struct Options {
    rows: Rows,
    selected: Option<u64>,
}

impl Options {
    pub(crate) fn name(&self, id: u64) -> Option<String> {
        let index = self.rows.position(id)?;
        Some(self.rows.items().get(index)?.label.to_string())
    }

    pub(crate) fn view(&self, key: Key, activate: fn(u64) -> Action) -> (View<Action>, u16) {
        let len = self.rows.items().len();
        let list = if len == 0 {
            label("branch-menu-empty", EMPTY).height(MENU_ROW)
        } else {
            let mut list = list_box(key, NAME, self.rows.clone(), activate).wrap_navigation();
            if let Some(index) = self.selected {
                list = list.initial_selection(index);
            }
            list
        };
        let count = u16::try_from(len.max(1)).unwrap_or(u16::MAX);
        let height = MENU_ROW
            .saturating_mul(count)
            .saturating_add(12)
            .min(MENU_MAX);
        (
            column([list])
                .padding(6)
                .background(appearance::theme().surface)
                .corner_radius(8)
                .width(MENU_WIDTH)
                .height(height),
            height,
        )
    }
}

impl Sidebar {
    pub(crate) fn refresh_git(&mut self, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let thread = &self.threads[&self.current];
        let Some(host) = live
            .places
            .git
            .host
            .clone()
            .filter(|_| Service::scoped(thread))
        else {
            return;
        };
        let dir = thread.reply.project_path().to_owned();
        cx.latest(SUMMARY, move || {
            let summary = host.summary(Path::new(&dir));
            Action::Placement(PlaceEvent::Branch(Event::Loaded(dir, summary)))
        });
    }

    pub(crate) fn branch_shortcut(&self) -> Option<Action> {
        let live = self.live.as_ref()?;
        let thread = &self.threads[&self.current];
        (live.places.git.host.is_some() && Service::scoped(thread) && !self.dock.page.away())
            .then_some(Action::Placement(PlaceEvent::Branch(Event::Toggle)))
    }

    pub(crate) fn branch_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let thread = &self.threads[&self.current];
        let places = &mut live.places;
        let return_focus = if places.hides_context(thread) {
            "draft"
        } else {
            super::strip::BRANCH
        };
        match event {
            Event::Toggle => {
                if places.git.menu.take().is_some() {
                    cx.focus(return_focus);
                    return;
                }
                if places.branch_chip(thread).is_none_or(|chip| !chip.menu) {
                    return;
                }
                places.menu = None;
                places.git.menu = Some(thread.key);
                cx.focus(MENU);
                self.refresh_git(cx);
            }
            Event::Dismiss => {
                if places.git.menu.take().is_some() {
                    cx.focus(return_focus);
                }
            }
            Event::Loaded(dir, summary) => {
                let branch = summary.current.clone();
                let empty = branch.is_none();
                places.git.info.insert(dir.clone(), summary);
                if empty && thread.reply.project_path() == dir && places.git.menu.take().is_some() {
                    cx.focus("draft");
                }
                if thread.reply.project_path() == dir {
                    self.review_checkout(branch, cx);
                }
            }
            Event::Pick(id) => {
                if places.git.menu.take().is_none() {
                    return;
                }
                cx.focus(return_focus);
                let Some(branch) = places
                    .git
                    .summary(thread)
                    .and_then(|info| info.branches.get(usize::try_from(id).ok()?))
                    .cloned()
                else {
                    return;
                };
                places.choose_branch(thread, branch, cx);
            }
            Event::Switched(dir) => {
                if let Some((dir, branch)) = places.git.pending.take() {
                    places.git.switch(dir, branch, cx);
                }
                if thread.reply.project_path() == dir {
                    self.refresh_git(cx);
                }
            }
        }
    }
}
