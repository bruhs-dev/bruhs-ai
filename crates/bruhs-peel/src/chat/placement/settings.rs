use super::{Event, ProjectDefaults, Settings};
use crate::{Action, Sidebar};
use bruhs_models::{
    coordination::worktree::{CleanupMode, KeepWhen, WorktreeRetention},
    logic::run_place::{
        branch_naming::{Mode, Naming},
        WorktreeSubmodules as Submodules,
    },
    num::ToIntSaturating,
};
use peel::{Context, Key};
use std::time::Duration;

pub(crate) const REMOTE: Key = "settings-worktree-remote";
pub(crate) const SUBMODULES: Key = "settings-worktree-submodules";
pub(crate) const NAMING: Key = "settings-branch-naming";
pub(crate) const PREFIX: Key = "settings-branch-prefix";
pub(crate) const RULES: Key = "settings-branch-instructions";
pub(crate) const RESET_MODE: Key = "reset-branch-naming";
pub(crate) const RESET_PREFIX: Key = "reset-branch-prefix";
pub(crate) const RESET_RULES: Key = "reset-branch-instructions";
pub(crate) const DELETED: Key = "settings-cleanup-deleted";
pub(crate) const MERGED: Key = "settings-cleanup-merged";
pub(crate) const UNCHANGED: Key = "settings-cleanup-unchanged";
pub(crate) const KEEP_WHEN: Key = "settings-worktree-keep-when";
pub(crate) const OPTIONS: Key = "settings-worktree-options";
pub(crate) const CREATION_ADVANCED: Key = "worktree-creation-advanced";
pub(crate) const CLEANUP_ADVANCED: Key = "worktree-cleanup-advanced";
pub(crate) const SCOPE: Key = "settings-project-defaults-scope";
pub(crate) const CLEANUP_MODE: Key = "settings-worktree-cleanup-mode";
pub(crate) const RESET_REMOTE: Key = "settings-reset-worktree-remote";
pub(crate) const RESET_SUBMODULES: Key = "settings-worktree-submodules-reset";
const RULES_TIMER: Key = "settings-branch-instructions-timer";
const RULES_DELAY: Duration = Duration::from_millis(800);
const DEFAULT_DAYS: u16 = 8;
const MAX_DAYS: u16 = 3650;

pub(crate) const SUBMODULE_CHOICES: [(Submodules, &str); 3] = [
    (Submodules::Recursive, "Recursive"),
    (Submodules::TopLevel, "Top level only"),
    (Submodules::None, "None"),
];

pub(crate) const CLEANUP_MODE_CHOICES: [(Option<CleanupMode>, &str); 3] = [
    (None, "Inherit"),
    (Some(CleanupMode::Off), "Off"),
    (Some(CleanupMode::Custom), "Custom"),
];

pub(crate) const NAMING_CHOICES: [(Mode, &str); 4] = [
    (Mode::Static, "Static prefix"),
    (Mode::Semantic, "Semantic prefix"),
    (Mode::Custom, "Custom instructions"),
    (Mode::ThreadId, "Thread ID"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Scope,
    Submodules,
    Naming,
    CleanupMode,
    KeepWhen,
}

impl Choice {
    pub(crate) fn key(self) -> Key {
        match self {
            Self::Scope => SCOPE,
            Self::Submodules => SUBMODULES,
            Self::Naming => NAMING,
            Self::CleanupMode => CLEANUP_MODE,
            Self::KeepWhen => KEEP_WHEN,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Scope => "Apply settings to",
            Self::Submodules => "Submodules",
            Self::Naming => "Branch naming",
            Self::CleanupMode => "Project cleanup rules",
            Self::KeepWhen => "Files that prevent cleanup",
        }
    }

    pub(crate) fn labels(self) -> Vec<&'static str> {
        match self {
            Self::Scope => Vec::new(),
            Self::Submodules => SUBMODULE_CHOICES.iter().map(|(_, l)| *l).collect(),
            Self::Naming => NAMING_CHOICES.iter().map(|(_, l)| *l).collect(),
            Self::CleanupMode => CLEANUP_MODE_CHOICES.iter().map(|(_, l)| *l).collect(),
            Self::KeepWhen => KeepWhen::CHOICES.iter().map(|(_, _, l)| *l).collect(),
        }
    }

    pub(crate) fn selected(self, settings: &Settings) -> u64 {
        let index = match self {
            Self::Scope | Self::CleanupMode => None,
            Self::Submodules => {
                let current = submodules(settings);
                SUBMODULE_CHOICES.iter().position(|(v, _)| *v == current)
            }
            Self::Naming => NAMING_CHOICES
                .iter()
                .position(|(v, _)| *v == settings.naming.mode),
            Self::KeepWhen => KeepWhen::CHOICES
                .iter()
                .position(|(v, _, _)| *v == settings.keep_when),
        };
        index.and_then(|i| u64::try_from(i).ok()).unwrap_or(0)
    }
}

pub(crate) fn submodules(settings: &Settings) -> Submodules {
    match settings.prefs.submodules {
        Submodules::FromProject => Submodules::Recursive,
        chosen => chosen,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Days {
    Inactive,
    Settled,
}

impl Days {
    pub(crate) fn value(self, rules: &WorktreeRetention) -> Option<u16> {
        match self {
            Self::Inactive => rules.inactive_days,
            Self::Settled => rules.settled_days,
        }
    }

    fn set(self, rules: &mut WorktreeRetention, days: Option<u16>) {
        match self {
            Self::Inactive => rules.inactive_days = days,
            Self::Settled => rules.settled_days = days,
        }
    }

    pub(crate) fn minimum(self) -> u16 {
        u16::from(self == Self::Inactive)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Inactive => "Cleanup after inactivity",
            Self::Settled => "Cleanup after a thread settles",
        }
    }

    pub(crate) fn keys(self) -> [Key; 4] {
        match self {
            Self::Inactive => [
                "settings-cleanup-inactive",
                "settings-cleanup-inactive-input",
                "settings-cleanup-inactive-decrease",
                "settings-cleanup-inactive-increase",
            ],
            Self::Settled => [
                "settings-cleanup-settled",
                "settings-cleanup-settled-input",
                "settings-cleanup-settled-decrease",
                "settings-cleanup-settled-increase",
            ],
        }
    }

    fn index(self) -> usize {
        usize::from(self == Self::Settled)
    }

    fn clamp(self, days: f64) -> u16 {
        days.round()
            .clamp(f64::from(self.minimum()), f64::from(MAX_DAYS))
            .to_u16_saturating()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Creation,
    Cleanup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Mode,
    Prefix,
    Rules,
    Remote,
    Submodules,
}

#[derive(Clone, Debug)]
pub(crate) enum Edit {
    Remote,
    Advanced(Section),
    Choose(Choice),
    Pick(u64),
    Prefix(String),
    CommitPrefix,
    Rules(String),
    CommitRules,
    Reset(Field),
    Deleted,
    Merged,
    Unchanged,
    Days(Days),
    DaysText(Days, String),
    CommitDays(Days, bool),
    Step(Days, i32),
}

pub(crate) fn edit(edit: Edit) -> Action {
    Action::Placement(Event::Settings(edit))
}

#[derive(Debug, Default)]
pub(crate) struct Page {
    pub(crate) choosing: Option<Choice>,
    pub(crate) creation_advanced: bool,
    pub(crate) cleanup_advanced: bool,
    pub(crate) scope: String,
    prefix: Option<String>,
    rules: Option<String>,
    days: [Option<String>; 2],
}

impl Field {
    pub(crate) fn key(self) -> Key {
        match self {
            Self::Mode => NAMING,
            Self::Prefix => PREFIX,
            Self::Rules => RULES,
            Self::Remote => REMOTE,
            Self::Submodules => SUBMODULES,
        }
    }
}

impl Page {
    pub(crate) fn reopen(&mut self) {
        self.choosing = None;
        self.creation_advanced = false;
        self.cleanup_advanced = false;
    }

    pub(crate) fn dismiss(&mut self) -> Option<Key> {
        self.choosing.take().map(Choice::key)
    }

    pub(crate) fn prefix<'a>(&'a self, naming: &'a Naming) -> &'a str {
        self.prefix.as_deref().unwrap_or(&naming.prefix)
    }

    pub(crate) fn rules<'a>(&'a self, naming: &'a Naming) -> &'a str {
        self.rules.as_deref().unwrap_or(&naming.instructions)
    }

    pub(crate) fn days(&self, rule: Days) -> Option<&str> {
        self.days[rule.index()].as_deref()
    }

    fn commit_prefix(&mut self, naming: &mut Naming) {
        if let Some(draft) = self.prefix.take() {
            draft.trim().clone_into(&mut naming.prefix);
        }
    }

    fn commit_rules(&mut self, naming: &mut Naming) {
        if let Some(draft) = self.rules.take() {
            draft.trim().clone_into(&mut naming.instructions);
        }
    }
}

pub(crate) fn resettable(
    field: Field,
    settings: &Settings,
    project: Option<&ProjectDefaults>,
) -> bool {
    if let Some(project) = project {
        return match field {
            Field::Mode => project.branch_mode.is_some(),
            Field::Prefix => project.branch_prefix.is_some(),
            Field::Rules => project.branch_instructions.is_some(),
            Field::Remote => project.start_from_remote.is_some(),
            Field::Submodules => project.submodules.is_some(),
        };
    }
    let naming = &settings.naming;
    let defaults = Naming::default();
    match field {
        Field::Mode => naming.mode != defaults.mode,
        Field::Prefix => naming.prefix != defaults.prefix,
        Field::Rules => !naming.instructions.is_empty(),
        Field::Remote => settings.prefs.start_from_remote,
        Field::Submodules => settings.prefs.submodules != Submodules::FromProject,
    }
}

pub(crate) fn effective(settings: &Settings, project: Option<&ProjectDefaults>) -> Settings {
    let mut scoped = settings.clone();
    let Some(project) = project else {
        return scoped;
    };
    if let Some(on) = project.start_from_remote {
        scoped.prefs.start_from_remote = on;
    }
    if let Some(value) = project.submodules {
        scoped.prefs.submodules = value;
    }
    if let Some(mode) = project.branch_mode {
        scoped.naming.mode = mode;
    }
    if let Some(prefix) = &project.branch_prefix {
        scoped.naming.prefix.clone_from(prefix);
    }
    if let Some(rules) = &project.branch_instructions {
        scoped.naming.instructions.clone_from(rules);
    }
    match project.mode() {
        None => {}
        Some(CleanupMode::Off) => scoped.cleanup_deleted = false,
        Some(CleanupMode::Custom) => {
            scoped.cleanup_deleted = project
                .cleanup_deleted_worktrees
                .unwrap_or(settings.cleanup_deleted);
            scoped.keep_when = project.cleanup_keep_when.unwrap_or(settings.keep_when);
            scoped.retention = project.worktree_retention.unwrap_or(settings.retention);
        }
    }
    scoped
}

fn write_back(before: &Settings, after: &Settings, project: &mut ProjectDefaults) {
    if after.prefs.start_from_remote != before.prefs.start_from_remote {
        project.start_from_remote = Some(after.prefs.start_from_remote);
    }
    if after.prefs.submodules != before.prefs.submodules {
        project.submodules = Some(after.prefs.submodules);
    }
    if after.naming.mode != before.naming.mode {
        project.branch_mode = Some(after.naming.mode);
    }
    if after.naming.prefix != before.naming.prefix {
        project.branch_prefix = Some(after.naming.prefix.clone());
    }
    if after.naming.instructions != before.naming.instructions {
        project.branch_instructions = Some(after.naming.instructions.clone());
    }
    if project.mode() != Some(CleanupMode::Custom) {
        return;
    }
    if after.cleanup_deleted != before.cleanup_deleted {
        project.cleanup_deleted_worktrees = Some(after.cleanup_deleted);
    }
    if after.keep_when != before.keep_when {
        project.cleanup_keep_when = Some(after.keep_when);
    }
    if after.retention != before.retention {
        project.worktree_retention = Some(after.retention);
    }
}

fn apply(edit: Edit, page: &mut Page, settings: &mut Settings, cx: &mut Context<Action>) -> bool {
    let mut clear = false;
    match edit {
        Edit::Remote => {
            settings.prefs.start_from_remote = !settings.prefs.start_from_remote;
            cx.focus(REMOTE);
        }
        Edit::Advanced(section) => {
            let (open, key) = match section {
                Section::Creation => (&mut page.creation_advanced, CREATION_ADVANCED),
                Section::Cleanup => (&mut page.cleanup_advanced, CLEANUP_ADVANCED),
            };
            *open = !*open;
            page.choosing = None;
            cx.focus(key);
        }
        Edit::Choose(_) => {}
        Edit::Pick(id) => {
            let Some(choice) = page.choosing.take() else {
                return clear;
            };
            cx.focus(choice.key());
            let index = usize::try_from(id).unwrap_or(usize::MAX);
            match choice {
                Choice::Scope | Choice::CleanupMode => {}
                Choice::Submodules => {
                    if let Some((value, _)) = SUBMODULE_CHOICES.get(index) {
                        settings.prefs.submodules = *value;
                    }
                }
                Choice::Naming => {
                    if let Some((mode, _)) = NAMING_CHOICES.get(index) {
                        page.commit_prefix(&mut settings.naming);
                        settings.naming.mode = *mode;
                    }
                }
                Choice::KeepWhen => {
                    if let Some((keep, _, _)) = KeepWhen::CHOICES.get(index) {
                        settings.keep_when = *keep;
                        clear = true;
                    }
                }
            }
        }
        Edit::Prefix(text) => page.prefix = Some(text),
        Edit::CommitPrefix => page.commit_prefix(&mut settings.naming),
        Edit::Rules(text) => {
            page.rules = Some(text);
            cx.after(RULES_TIMER, RULES_DELAY, self::edit(Edit::CommitRules));
        }
        Edit::CommitRules => page.commit_rules(&mut settings.naming),
        Edit::Reset(field) => {
            let defaults = Naming::default();
            match field {
                Field::Mode => settings.naming.mode = defaults.mode,
                Field::Prefix => {
                    page.prefix = None;
                    settings.naming.prefix = defaults.prefix;
                }
                Field::Rules => {
                    page.rules = None;
                    cx.cancel(RULES_TIMER);
                    settings.naming.instructions.clear();
                }
                Field::Remote => settings.prefs.start_from_remote = false,
                Field::Submodules => settings.prefs.submodules = Submodules::FromProject,
            }
            cx.focus(field.key());
        }
        Edit::Deleted => {
            settings.cleanup_deleted = !settings.cleanup_deleted;
            cx.focus(DELETED);
            clear = true;
        }
        Edit::Merged => {
            settings.retention.merged = !settings.retention.merged;
            cx.focus(MERGED);
        }
        Edit::Unchanged => {
            settings.retention.unchanged = !settings.retention.unchanged;
            cx.focus(UNCHANGED);
        }
        Edit::Days(rule) => {
            let [switch, input, ..] = rule.keys();
            if rule.value(&settings.retention).is_some() {
                page.days[rule.index()] = None;
                rule.set(&mut settings.retention, None);
                cx.focus(switch);
            } else {
                page.days[rule.index()] = Some(DEFAULT_DAYS.to_string());
                cx.focus(input);
            }
        }
        Edit::DaysText(rule, text) => page.days[rule.index()] = Some(text),
        Edit::CommitDays(rule, enter) => {
            let Some(draft) = page.days[rule.index()].take() else {
                return clear;
            };
            let Some(days) = draft
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(|n| rule.clamp(n))
            else {
                return clear;
            };
            let saved = rule.value(&settings.retention);
            if enter || days != saved.unwrap_or(DEFAULT_DAYS) {
                rule.set(&mut settings.retention, Some(days));
            }
        }
        Edit::Step(rule, delta) => {
            let draft = &mut page.days[rule.index()];
            let saved = rule.value(&settings.retention);
            let value = draft
                .as_deref()
                .and_then(|text| text.trim().parse::<u16>().ok())
                .or(saved)
                .unwrap_or(DEFAULT_DAYS);
            let days = rule.clamp(f64::from(value) + f64::from(delta));
            if draft.is_some() {
                *draft = Some(days.to_string());
                if saved.is_none() {
                    return clear;
                }
                *draft = None;
            }
            rule.set(&mut settings.retention, Some(days));
        }
    }
    clear
}

impl Sidebar {
    pub(crate) fn worktree_project(&self) -> Option<&ProjectDefaults> {
        let scope = &self.dock.code.worktree_page.scope;
        if scope.is_empty() {
            return None;
        }
        self.live.as_ref()?.places.projects.get(scope)
    }

    pub(crate) fn scoped_worktrees(&self) -> Settings {
        effective(&self.dock.code.worktrees, self.worktree_project())
    }

    pub(crate) fn worktree_scopes(&self) -> Vec<(String, String)> {
        let Some(live) = self.live.as_ref() else {
            return Vec::new();
        };
        let mut projects = std::collections::BTreeMap::new();
        for project in self
            .projects
            .iter()
            .filter(|project| !project.path.is_empty())
        {
            projects.insert(project.path.clone(), project.name.clone());
        }
        let saved = live
            .places
            .projects
            .keys()
            .chain(std::iter::once(&self.dock.code.worktree_page.scope));
        for path in saved.filter(|path| !path.is_empty()) {
            projects.entry(path.clone()).or_insert_with(|| {
                std::path::Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path)
                    .to_owned()
            });
        }
        projects.into_iter().collect()
    }

    pub(crate) fn worktree_labels(&self, choice: Choice) -> Vec<String> {
        match choice {
            Choice::Scope => std::iter::once("This environment".to_owned())
                .chain(self.worktree_scopes().into_iter().map(|(_, name)| name))
                .collect(),
            other => other.labels().into_iter().map(str::to_owned).collect(),
        }
    }

    pub(crate) fn worktree_selected(&self, choice: Choice) -> u64 {
        let index = match choice {
            Choice::Scope => {
                let scope = &self.dock.code.worktree_page.scope;
                self.worktree_scopes()
                    .iter()
                    .position(|(path, _)| path == scope)
                    .map_or(0, |index| index + 1)
            }
            Choice::CleanupMode => {
                let mode = self.worktree_project().and_then(ProjectDefaults::mode);
                CLEANUP_MODE_CHOICES
                    .iter()
                    .position(|(value, _)| *value == mode)
                    .unwrap_or_default()
            }
            other => return other.selected(&self.scoped_worktrees()),
        };
        u64::try_from(index).unwrap_or_default()
    }

    pub(crate) fn worktree_settings(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let scope = self.dock.code.worktree_page.scope.clone();
        match edit {
            Edit::Choose(choice) => {
                let selected = self.worktree_selected(choice);
                let page = &mut self.dock.code.worktree_page;
                if page.choosing == Some(choice) {
                    page.choosing = None;
                    cx.focus(choice.key());
                } else {
                    page.choosing = Some(choice);
                    cx.select(OPTIONS, selected);
                    cx.focus(OPTIONS);
                }
                return;
            }
            Edit::Pick(id)
                if matches!(
                    self.dock.code.worktree_page.choosing,
                    Some(Choice::Scope | Choice::CleanupMode)
                ) =>
            {
                let choice = self.dock.code.worktree_page.choosing.take();
                let index = usize::try_from(id).unwrap_or(usize::MAX);
                if choice == Some(Choice::Scope) {
                    cx.focus(SCOPE);
                    let next = match index {
                        0 => Some(String::new()),
                        i => self
                            .worktree_scopes()
                            .get(i - 1)
                            .map(|(path, _)| path.clone()),
                    };
                    if let Some(next) = next {
                        self.set_worktree_scope(next, cx);
                    }
                } else {
                    cx.focus(CLEANUP_MODE);
                    if let Some((mode, _)) = CLEANUP_MODE_CHOICES.get(index) {
                        self.choose_cleanup_mode(&scope, *mode);
                    }
                }
                return;
            }
            _ => {}
        }
        if scope.is_empty() {
            let code = &mut self.dock.code;
            if apply(edit, &mut code.worktree_page, &mut code.worktrees, cx) {
                self.clear_cleanup_status();
            }
            return;
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let code = &mut self.dock.code;
        let project = live.places.projects.entry(scope).or_default();
        if let Edit::Reset(field) = edit {
            match field {
                Field::Mode => project.branch_mode = None,
                Field::Prefix => {
                    code.worktree_page.prefix = None;
                    project.branch_prefix = None;
                }
                Field::Rules => {
                    code.worktree_page.rules = None;
                    cx.cancel(RULES_TIMER);
                    project.branch_instructions = None;
                }
                Field::Remote => project.start_from_remote = None,
                Field::Submodules => project.submodules = None,
            }
            cx.focus(field.key());
            return;
        }
        let before = effective(&code.worktrees, Some(project));
        let mut after = before.clone();
        let clear = apply(edit, &mut code.worktree_page, &mut after, cx);
        write_back(&before, &after, project);
        if clear {
            live.places.cleanup.status = None;
        }
    }

    pub(crate) fn set_worktree_scope(&mut self, next: String, cx: &mut Context<Action>) {
        if self.dock.code.worktree_page.scope == next {
            return;
        }
        if self.dock.code.worktree_page.prefix.is_some() {
            self.worktree_settings(Edit::CommitPrefix, cx);
        }
        if self.dock.code.worktree_page.rules.is_some() {
            self.worktree_settings(Edit::CommitRules, cx);
        }
        cx.cancel(RULES_TIMER);
        let page = &mut self.dock.code.worktree_page;
        page.scope = next;
        page.prefix = None;
        page.rules = None;
        page.days = Default::default();
    }

    fn choose_cleanup_mode(&mut self, scope: &str, mode: Option<CleanupMode>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let code = &mut self.dock.code;
        let project = live.places.projects.entry(scope.to_owned()).or_default();
        if project.mode() == mode {
            return;
        }
        let current = effective(&code.worktrees, Some(project));
        let custom = mode == Some(CleanupMode::Custom);
        code.worktree_page.cleanup_advanced = false;
        code.worktree_page.days = Default::default();
        project.cleanup_mode = mode;
        project.worktree_retention = custom.then_some(current.retention);
        project.cleanup_deleted_worktrees = custom.then_some(current.cleanup_deleted);
        project.cleanup_keep_when = custom.then_some(current.keep_when);
        live.places.cleanup.status = None;
    }

    fn clear_cleanup_status(&mut self) {
        if let Some(live) = self.live.as_mut() {
            live.places.cleanup.status = None;
        }
    }
}
