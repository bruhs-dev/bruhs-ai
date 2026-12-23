use super::*;
use bruhs_models::delivery::{
    DeliveryPreferenceChange, DeliveryPreferences, MergeMethod, SetDeliveryPreference, WritingStyle,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) mod projects;
pub(super) mod view;

pub(in crate::dock) const PROJECTS_LINK: Key = "settings-projects";
pub(in crate::dock) const SOURCE_LINK: Key = "settings-source-control";
pub(in crate::dock) const WORKTREES_LINK: Key = "settings-worktrees";
pub(super) const TEMPLATES: Key = view::TEMPLATES;
const READ: Key = "code-delivery-read";
const WRITE: Key = "code-delivery-write";
const FOLDER: Key = "code-worktree-folder";
const PULL: Key = "code-checkout-pull";
const PULL_TIMER: Key = "code-checkout-pull-timer";
const INSTRUCTIONS_TIMER: Key = "code-writer-instructions-timer";
const COPIED_TIMER: Key = "code-worktree-copied-timer";
const PULL_INTERVAL: Duration = Duration::from_secs(300);
const INSTRUCTIONS_DELAY: Duration = Duration::from_millis(800);
const COPIED_DELAY: Duration = Duration::from_millis(1_500);

/// Desktop services behind Settings, Code: the delivery host's merge and
/// writing preferences, the managed worktree folder and checkout refreshes.
/// Every method may block and runs on a worker.
pub trait CodeHost: Send + Sync {
    /// Convert one explicitly chosen local image to a portable project thumbnail.
    fn project_image(&self, _path: &Path) -> Result<Vec<u8>, String> {
        Err("Project image import is unavailable.".into())
    }

    /// Create a submitted child directory under the user's home on a worker.
    fn create_project_folder(&self, _path: &Path, _home: &Path) -> Result<PathBuf, String> {
        Err("Folder creation is unavailable.".into())
    }
    /// Clone an explicitly submitted remote into the chosen project directory.
    fn clone_project(
        &self,
        _base: &Path,
        _remote: &str,
        _grouped: bool,
    ) -> Result<PathBuf, String> {
        Err("Cloning is unavailable.".into())
    }
    /// The environment's delivery preferences.
    fn delivery(&self) -> Result<DeliveryPreferences, String>;
    /// Apply one delivery change and return the preferences that result.
    fn set_delivery(&self, change: SetDeliveryPreference) -> Result<DeliveryPreferences, String>;
    /// The folder new managed worktrees are created in.
    fn worktree_folder(&self) -> Result<PathBuf, String>;
    /// Make `folder` the worktree folder and return the folder now in use.
    fn choose_worktree_folder(&self, folder: &Path) -> Result<PathBuf, String>;
    /// Whether the desktop's background activity rules, such as pausing
    /// while the screen is locked or on low power, hold scheduled Git work.
    fn background_paused(&self) -> bool;
    /// Fetch a trusted project's remote. Returns false without fetching
    /// when the folder is not a trusted Git checkout.
    fn fetch_checkout(&self, project: &Path) -> Result<bool, String>;
    /// Fast-forward a fetched project's clean default checkout. Returns
    /// whether the checkout moved.
    fn fast_forward_checkout(&self, project: &Path) -> Result<bool, String>;
}

/// Code preferences that this client keeps: the folder the project chooser
/// opens in and whether clean default checkouts follow their remote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CodePreferences {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub project_start_folder: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_pull: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clone_host_folders: bool,
}

impl CodePreferences {
    /// Read the desktop workspace's `project_start_folder` and
    /// `maintenance.auto_pull`.
    pub fn from_desktop(project_start_folder: Option<&str>, auto_pull: Option<bool>) -> Self {
        Self {
            project_start_folder: project_start_folder.unwrap_or_default().to_owned(),
            auto_pull: auto_pull.unwrap_or_default(),
            clone_host_folders: false,
        }
    }

    pub(crate) fn start_folder(&self) -> Option<&str> {
        let folder = self.project_start_folder.trim();
        (!folder.is_empty()).then_some(folder)
    }
}

impl crate::chat::DesktopServices {
    /// Show Source control and Worktrees in Settings and keep checkouts up
    /// to date when the user asks.
    #[must_use]
    pub fn with_code(mut self, host: impl CodeHost + 'static) -> Self {
        self.code = Some(Arc::new(host));
        self
    }

    /// Code preferences to use until the user changes one in Peel, such as
    /// the desktop profile's.
    #[must_use]
    pub fn with_code_preferences(mut self, prefs: CodePreferences) -> Self {
        self.code_preferences = Some(prefs);
        self
    }

    /// Projects whose own Keep checkout up to date choice replaces the
    /// global one, keyed by project folder, such as the desktop profile's.
    #[must_use]
    pub fn with_project_auto_pull(
        mut self,
        projects: impl IntoIterator<Item = (String, bool)>,
    ) -> Self {
        self.project_auto_pull = Some(projects.into_iter().collect());
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Projects,
    SourceControl,
    Worktrees,
}

impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Projects => "Projects",
            Self::SourceControl => "Source control",
            Self::Worktrees => "Worktrees",
        }
    }

    pub(super) fn link(self) -> Key {
        match self {
            Self::Projects => PROJECTS_LINK,
            Self::SourceControl => SOURCE_LINK,
            Self::Worktrees => WORKTREES_LINK,
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Projects => icons::FOLDER,
            Self::SourceControl => icons::GIT_BRANCH,
            Self::Worktrees => icons::FOLDER_TREE,
        }
    }

    pub(super) fn id(self) -> u64 {
        match self {
            Self::Projects => PROJECTS,
            Self::SourceControl => SOURCE_CONTROL,
            Self::Worktrees => WORKTREES,
        }
    }

    pub(super) fn from_id(id: u64) -> Option<Self> {
        match id {
            PROJECTS => Some(Self::Projects),
            SOURCE_CONTROL => Some(Self::SourceControl),
            WORKTREES => Some(Self::Worktrees),
            _ => None,
        }
    }
}

pub(super) fn search_entries() -> [(u64, &'static str, &'static str, &'static str); 3] {
    [
        (
            PROJECTS,
            "Projects",
            "Projects",
            "add project default project folder new projects start folder",
        ),
        (
            SOURCE_CONTROL,
            "Source control",
            "Source control",
            "keep checkout up to date auto pull fast-forward merging merge method squash rebase agent credits co-author writing style conventional commits review guides pull request templates",
        ),
        (
            WORKTREES,
            "Worktrees",
            "Worktrees",
            "worktree folder location storage start from remote upstream submodules branch naming prefix semantic custom instructions thread id cleanup deletion merged pull request inactivity days settled unique commits files prevent cleanup",
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Select {
    Merge,
    Style,
}

#[derive(Clone)]
pub(crate) enum Change {
    AddProject,
    StartFolder(String),
    GroupClones,
    Loaded(u64, Result<DeliveryPreferences, String>),
    Saved(u64, Result<DeliveryPreferences, String>),
    Retry,
    Credits,
    Guides,
    Templates,
    Choose(Select),
    Pick(u64),
    Dismiss,
    Advanced,
    Instructions(String),
    CommitInstructions,
    ResetStyle,
    AutoPull,
    Pull,
    Paused,
    Fetched(PathBuf, Result<bool, String>),
    Forwarded,
    Folder(Result<PathBuf, String>),
    ChooseFolder,
    Chosen(Result<Option<PathBuf>, String>),
    CopyFolder,
    ClearCopied,
    Project(projects::Event),
}

pub(super) fn change(change: Change) -> Action {
    edit(Edit::Code(Box::new(change)))
}

#[derive(Default)]
struct Delivery {
    value: Option<DeliveryPreferences>,
    error: Option<String>,
    saving: bool,
    revision: u64,
    pending: VecDeque<SetDeliveryPreference>,
    draft: Option<String>,
    submitted: Option<String>,
    retrying: bool,
}

#[derive(Default)]
struct Folder {
    path: Option<PathBuf>,
    busy: bool,
    error: Option<String>,
    copied: Option<bool>,
}

#[derive(Default)]
pub(crate) struct Code {
    project_generation: u64,
    pub(crate) cloning: bool,
    pub(crate) host: Option<Arc<dyn CodeHost>>,
    pub(crate) prefs: CodePreferences,
    pub(crate) saved: bool,
    pub(crate) project_auto_pull: HashMap<String, bool>,
    delivery: Delivery,
    folder: Folder,
    choosing: Option<Select>,
    advanced: bool,
    pulling: bool,
    pull_queue: VecDeque<PathBuf>,
    pub(crate) worktrees: crate::chat::placement::Settings,
    pub(crate) worktree_page: crate::chat::placement::settings::Page,
}

impl Code {
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(crate) fn saved_preferences(&self) -> Option<CodePreferences> {
        self.saved.then(|| self.prefs.clone())
    }

    pub(crate) fn restore(&mut self, saved: Option<CodePreferences>) {
        if let Some(prefs) = saved {
            self.prefs = prefs;
            self.saved = true;
        }
    }

    pub(crate) fn import(&mut self, prefs: Option<CodePreferences>) {
        if let Some(prefs) = prefs.filter(|_| !self.saved) {
            self.prefs = prefs;
        }
    }

    pub(super) fn expand_writer(&mut self) {
        self.advanced = true;
    }

    pub(super) fn choosing(&self) -> bool {
        self.choosing.is_some() || self.worktree_page.choosing.is_some()
    }

    fn auto_pull_for(&self, path: &str) -> bool {
        self.project_auto_pull
            .get(path)
            .copied()
            .unwrap_or(self.prefs.auto_pull)
    }

    fn automatic(&self) -> bool {
        self.host.is_some()
            && (self.prefs.auto_pull || self.project_auto_pull.values().any(|on| *on))
    }

    pub(super) fn open(&mut self, page: Page, cx: &mut Context<Action>) {
        self.choosing = None;
        self.advanced = false;
        self.delivery.retrying = false;
        self.folder.copied = None;
        self.worktree_page.reopen();
        self.commit_instructions(cx);
        match page {
            Page::Projects => {}
            Page::SourceControl => self.load(cx),
            Page::Worktrees => self.read_folder(cx),
        }
    }

    fn load(&mut self, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let state = &mut self.delivery;
        state.value = None;
        state.error = None;
        state.revision = state.revision.wrapping_add(1);
        if state.saving {
            return;
        }
        let revision = state.revision;
        cx.latest(READ, move || {
            change(Change::Loaded(revision, host.delivery()))
        });
    }

    fn queue(&mut self, change: DeliveryPreferenceChange, cx: &mut Context<Action>) {
        self.delivery
            .pending
            .push_back(SetDeliveryPreference { path: None, change });
        self.flush(cx);
    }

    fn flush(&mut self, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let state = &mut self.delivery;
        if state.saving {
            return;
        }
        let Some(edit) = state.pending.pop_front() else {
            return;
        };
        state.saving = true;
        state.error = None;
        state.revision = state.revision.wrapping_add(1);
        let revision = state.revision;
        cx.latest(WRITE, move || {
            change(Change::Saved(revision, host.set_delivery(edit)))
        });
    }

    fn saved_delivery(
        &mut self,
        revision: u64,
        result: Result<DeliveryPreferences, String>,
        cx: &mut Context<Action>,
    ) {
        let state = &mut self.delivery;
        state.saving = false;
        let current = state.revision == revision;
        match result {
            Ok(value) => {
                if state.pending.is_empty() {
                    state.submitted = None;
                }
                if current {
                    state.value = Some(value);
                }
            }
            Err(error) => {
                state.error = Some(error);
                if let Some(text) = state.submitted.take() {
                    state.draft.get_or_insert(text);
                }
            }
        }
        if !state.pending.is_empty() {
            self.flush(cx);
        } else if !current {
            self.load(cx);
        }
    }

    fn read_folder(&mut self, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if self.folder.busy {
            return;
        }
        self.folder.busy = true;
        cx.latest(FOLDER, move || {
            change(Change::Folder(host.worktree_folder()))
        });
    }

    fn toggle(&mut self, flip: fn(&DeliveryPreferences) -> DeliveryPreferenceChange) {
        if let Some(value) = self
            .delivery
            .value
            .as_ref()
            .filter(|_| !self.delivery.saving)
        {
            let change = flip(value);
            self.delivery
                .pending
                .push_back(SetDeliveryPreference { path: None, change });
        }
    }

    fn options(select: Select) -> &'static [&'static str] {
        match select {
            Select::Merge => &["Squash", "Merge commit", "Rebase"],
            Select::Style => &[
                "Match recent commits",
                "Conventional Commits",
                "Custom instructions",
            ],
        }
    }

    fn selected(&self, select: Select) -> Option<u64> {
        let value = self.delivery.value.as_ref()?;
        Some(match select {
            Select::Merge => match value.merge_method {
                MergeMethod::Squash => 0,
                MergeMethod::Merge => 1,
                MergeMethod::Rebase => 2,
            },
            Select::Style => match value.writing_style {
                WritingStyle::Repository => 0,
                WritingStyle::Conventional => 1,
                WritingStyle::Custom => 2,
            },
        })
    }

    fn instructions(&self) -> &str {
        let state = &self.delivery;
        state
            .draft
            .as_deref()
            .or(state.submitted.as_deref())
            .unwrap_or_else(|| {
                state
                    .value
                    .as_ref()
                    .map_or("", |value| value.writer_instructions.as_str())
            })
    }

    fn resettable_style(&self) -> bool {
        self.delivery.value.as_ref().is_some_and(|value| {
            value.writing_style != WritingStyle::Repository || !value.writer_instructions.is_empty()
        })
    }

    fn commit_instructions(&mut self, cx: &mut Context<Action>) {
        let state = &mut self.delivery;
        let Some(value) = &state.value else {
            return;
        };
        cx.cancel(INSTRUCTIONS_TIMER);
        let Some(draft) = state.draft.take() else {
            return;
        };
        let text = draft.trim().to_owned();
        let saved = state
            .submitted
            .as_deref()
            .unwrap_or(&value.writer_instructions);
        if text != saved {
            state.submitted = Some(text.clone());
            self.queue(DeliveryPreferenceChange::WriterInstructions(Some(text)), cx);
        }
    }

    fn fetch_next(&mut self, first: bool, cx: &mut Context<Action>) {
        let (Some(host), Some(path)) = (self.host.clone(), self.pull_queue.pop_front()) else {
            self.pulling = false;
            self.pull_queue.clear();
            return;
        };
        cx.latest(PULL, move || {
            if first && host.background_paused() {
                return change(Change::Paused);
            }
            let fetched = host.fetch_checkout(&path);
            change(Change::Fetched(path, fetched))
        });
    }
}

impl Sidebar {
    pub(super) fn open_code(&mut self, page: Page, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings {
            code: Some(page),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        self.dock.code.open(page, cx);
        cx.focus(page.link());
    }

    pub(crate) fn start_checkout_refresh(&mut self, cx: &mut Context<Action>) {
        if self.dock.code.automatic() {
            cx.after(PULL_TIMER, PULL_INTERVAL, change(Change::Pull));
        } else {
            cx.cancel(PULL_TIMER);
        }
    }

    fn save_code_preferences(&mut self, cx: &mut Context<Action>) {
        self.dock.code.saved = true;
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_code(self.dock.code.prefs.clone(), cx);
        }
        self.schedule_checkpoint(cx, false);
    }

    fn settings_path<'a>(&self, thread: &'a crate::Thread) -> &'a str {
        thread.reply.settings_path()
    }

    fn checkout_paths(&self) -> VecDeque<PathBuf> {
        let code = &self.dock.code;
        let mut paths: Vec<&str> = self
            .projects
            .iter()
            .map(|p| p.path.as_str())
            .chain(
                self.threads
                    .values()
                    .filter(|t| t.project.is_some())
                    .map(|t| self.settings_path(t)),
            )
            .filter(|path| !path.is_empty() && code.auto_pull_for(path))
            .collect();
        paths.sort_unstable();
        paths.dedup();
        paths.into_iter().map(PathBuf::from).collect()
    }

    fn checkout_busy(&self, path: &Path) -> bool {
        let Some(live) = &self.live else {
            return false;
        };
        self.threads.values().any(|t| {
            live.working(t.key)
                && [t.reply.project_path(), self.settings_path(t)]
                    .iter()
                    .any(|busy| Path::new(busy) == path)
        })
    }

    fn pull_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        match event {
            Change::AutoPull => {
                let code = &mut self.dock.code;
                code.prefs.auto_pull = !code.prefs.auto_pull;
                self.start_checkout_refresh(cx);
                self.save_code_preferences(cx);
                cx.focus(view::AUTO_PULL);
            }
            Change::Pull => {
                if !self.dock.code.automatic() {
                    return;
                }
                if !self.dock.code.pulling {
                    let paths = self.checkout_paths();
                    let code = &mut self.dock.code;
                    if !paths.is_empty() {
                        code.pulling = true;
                        code.pull_queue = paths;
                        code.fetch_next(true, cx);
                    }
                }
                self.start_checkout_refresh(cx);
            }
            Change::Paused => {
                let code = &mut self.dock.code;
                code.pulling = false;
                code.pull_queue.clear();
            }
            Change::Fetched(path, fetched) => {
                let forward = matches!(fetched, Ok(true))
                    && self
                        .dock
                        .code
                        .auto_pull_for(path.to_str().unwrap_or_default())
                    && !self.checkout_busy(&path);
                let code = &mut self.dock.code;
                match code.host.clone().filter(|_| forward) {
                    Some(host) => cx.latest(PULL, move || {
                        let _ = host.fast_forward_checkout(&path);
                        change(Change::Forwarded)
                    }),
                    None => code.fetch_next(false, cx),
                }
            }
            Change::Forwarded => self.dock.code.fetch_next(false, cx),
            _ => {}
        }
    }

    fn folder_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        let page = self.dock.settings.code;
        match event {
            Change::Folder(result) => {
                let folder = &mut self.dock.code.folder;
                folder.busy = false;
                match result {
                    Ok(path) => {
                        folder.path = Some(path);
                        folder.error = None;
                    }
                    Err(error) => folder.error = Some(error),
                }
            }
            Change::ChooseFolder => {
                if page != Some(Page::Worktrees) || self.dock.code.folder.busy {
                    return;
                }
                if cx.pick_folder("Choose where to store worktrees", |picked| {
                    change(Change::Chosen(
                        picked
                            .map(|paths| paths.into_iter().next())
                            .map_err(|_| "Could not open the folder picker.".to_owned()),
                    ))
                }) {
                    self.dock.code.folder.busy = true;
                }
            }
            Change::Chosen(result) => {
                let code = &mut self.dock.code;
                code.folder.busy = false;
                match result {
                    Ok(Some(path)) => {
                        if let Some(host) = code.host.clone() {
                            code.folder.busy = true;
                            code.folder.copied = None;
                            cx.latest(FOLDER, move || {
                                change(Change::Folder(host.choose_worktree_folder(&path)))
                            });
                        }
                    }
                    Ok(None) => {}
                    Err(error) => code.folder.error = Some(error),
                }
                cx.focus(view::CHOOSE_FOLDER);
            }
            Change::CopyFolder => {
                let folder = &mut self.dock.code.folder;
                if page != Some(Page::Worktrees) {
                    return;
                }
                let Some(path) = &folder.path else {
                    return;
                };
                folder.copied = Some(cx.copy_text(&path.display().to_string()));
                cx.after(COPIED_TIMER, COPIED_DELAY, change(Change::ClearCopied));
                cx.focus(view::COPY_FOLDER);
            }
            Change::ClearCopied => self.dock.code.folder.copied = None,
            _ => {}
        }
    }

    pub(super) fn code_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        let page = self.dock.settings.code;
        match event {
            Change::AddProject => {
                if page != Some(Page::Projects)
                    || self.dock.settings.project.is_some()
                    || !self.can_choose_project()
                {
                    return;
                }
                self.dock.settings.leave_about(cx);
                self.dock.overlay = Overlay::Closed;
                self.dock.settings = Settings::default();
                cx.emit(Action::Projects);
                cx.emit(Action::Folder(crate::projects::Event::Browse));
            }
            Change::GroupClones
                if cfg!(target_os = "macos")
                    && page == Some(Page::Projects)
                    && self.dock.settings.project.is_none() =>
            {
                self.dock.code.prefs.clone_host_folders ^= true;
                self.save_code_preferences(cx);
            }
            Change::StartFolder(folder)
                if page == Some(Page::Projects) && self.dock.settings.project.is_none() =>
            {
                if self.dock.code.prefs.project_start_folder != folder {
                    self.dock.code.prefs.project_start_folder = folder;
                    self.save_code_preferences(cx);
                }
            }
            Change::Project(event) => self.edit_project_settings(event, cx),
            event @ (Change::AutoPull
            | Change::Pull
            | Change::Paused
            | Change::Fetched(..)
            | Change::Forwarded) => self.pull_edit(event, cx),
            event @ (Change::Folder(_)
            | Change::ChooseFolder
            | Change::Chosen(_)
            | Change::CopyFolder
            | Change::ClearCopied) => self.folder_edit(event, cx),
            event => self.delivery_edit(event, cx),
        }
    }

    fn delivery_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        let code = &mut self.dock.code;
        match event {
            Change::Loaded(revision, result) => {
                let state = &mut code.delivery;
                if state.revision != revision {
                    return;
                }
                let retried = std::mem::take(&mut state.retrying);
                match result {
                    Ok(value) => {
                        state.value = Some(value);
                        if retried {
                            cx.focus(view::CREDITS);
                        }
                        if state.draft.is_some() {
                            code.commit_instructions(cx);
                        }
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            Change::Saved(revision, result) => code.saved_delivery(revision, result, cx),
            Change::Retry => {
                let state = &code.delivery;
                if state.retrying || state.error.is_none() {
                    return;
                }
                code.load(cx);
                code.delivery.retrying = true;
            }
            Change::Credits => {
                code.toggle(|v| {
                    DeliveryPreferenceChange::RemoveAgentCredits(Some(!v.remove_agent_credits))
                });
                code.commit_instructions(cx);
                code.flush(cx);
                cx.focus(view::CREDITS);
            }
            Change::Guides => {
                code.toggle(|v| {
                    DeliveryPreferenceChange::ReviewGuidesEnabled(Some(!v.review_guides_enabled))
                });
                code.commit_instructions(cx);
                code.flush(cx);
                cx.focus(view::GUIDES);
            }
            Change::Templates => {
                code.toggle(|v| {
                    DeliveryPreferenceChange::FollowTemplates(Some(!v.follow_templates))
                });
                code.commit_instructions(cx);
                code.flush(cx);
                cx.focus(view::TEMPLATES);
            }
            Change::Choose(select) => {
                let state = &code.delivery;
                if state.value.is_none() || (state.saving && select == Select::Merge) {
                    return;
                }
                if code.choosing == Some(select) {
                    code.choosing = None;
                    cx.focus(view::select_key(select));
                } else {
                    code.choosing = Some(select);
                    if let Some(id) = code.selected(select) {
                        cx.select(view::OPTIONS, id);
                    }
                    cx.focus(view::OPTIONS);
                }
            }
            Change::Pick(id) => {
                let Some(select) = code.choosing.take() else {
                    return;
                };
                cx.focus(view::select_key(select));
                if code.selected(select) == Some(id) {
                    return;
                }
                let change = match (select, id) {
                    (Select::Merge, 0) => {
                        DeliveryPreferenceChange::MergeMethod(Some(MergeMethod::Squash))
                    }
                    (Select::Merge, 1) => {
                        DeliveryPreferenceChange::MergeMethod(Some(MergeMethod::Merge))
                    }
                    (Select::Merge, 2) => {
                        DeliveryPreferenceChange::MergeMethod(Some(MergeMethod::Rebase))
                    }
                    (Select::Style, 0) => {
                        DeliveryPreferenceChange::WritingStyle(Some(WritingStyle::Repository))
                    }
                    (Select::Style, 1) => {
                        DeliveryPreferenceChange::WritingStyle(Some(WritingStyle::Conventional))
                    }
                    (Select::Style, 2) => {
                        DeliveryPreferenceChange::WritingStyle(Some(WritingStyle::Custom))
                    }
                    _ => return,
                };
                code.queue(change, cx);
            }
            Change::Dismiss => {
                if let Some(select) = code.choosing.take() {
                    cx.focus(view::select_key(select));
                } else if let Some(key) = code.worktree_page.dismiss() {
                    cx.focus(key);
                }
            }
            Change::Advanced => {
                code.advanced = !code.advanced;
                cx.focus(view::ADVANCED);
            }
            Change::Instructions(text) => {
                code.delivery.draft = Some(text);
                cx.after(
                    INSTRUCTIONS_TIMER,
                    INSTRUCTIONS_DELAY,
                    change(Change::CommitInstructions),
                );
            }
            Change::CommitInstructions => code.commit_instructions(cx),
            Change::ResetStyle => {
                if !code.resettable_style() {
                    return;
                }
                code.commit_instructions(cx);
                code.queue(DeliveryPreferenceChange::ResetWritingStyle, cx);
                cx.focus(view::STYLE);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod reveal_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod worktree_tests;
