use super::{Event, Settings};
use crate::{Action, Sidebar};
use bruhs_models::{
    coordination::worktree::{KeepWhen, WorktreeRetention},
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
const RULES_TIMER: Key = "settings-branch-instructions-timer";
const RULES_DELAY: Duration = Duration::from_millis(800);
const DEFAULT_DAYS: u16 = 8;
const MAX_DAYS: u16 = 3650;

pub(crate) const SUBMODULE_CHOICES: [(Submodules, &str); 3] = [
    (Submodules::Recursive, "Recursive"),
    (Submodules::TopLevel, "Top level only"),
    (Submodules::None, "None"),
];

pub(crate) const NAMING_CHOICES: [(Mode, &str); 4] = [
    (Mode::Static, "Static prefix"),
    (Mode::Semantic, "Semantic prefix"),
    (Mode::Custom, "Custom instructions"),
    (Mode::ThreadId, "Thread ID"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Submodules,
    Naming,
    KeepWhen,
}

impl Choice {
    pub(crate) fn key(self) -> Key {
        match self {
            Self::Submodules => SUBMODULES,
            Self::Naming => NAMING,
            Self::KeepWhen => KEEP_WHEN,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Submodules => "Submodules",
            Self::Naming => "Branch naming",
            Self::KeepWhen => "Files that prevent cleanup",
        }
    }

    pub(crate) fn labels(self) -> Vec<&'static str> {
        match self {
            Self::Submodules => SUBMODULE_CHOICES.iter().map(|(_, l)| *l).collect(),
            Self::Naming => NAMING_CHOICES.iter().map(|(_, l)| *l).collect(),
            Self::KeepWhen => KeepWhen::CHOICES.iter().map(|(_, _, l)| *l).collect(),
        }
    }

    pub(crate) fn selected(self, settings: &Settings) -> u64 {
        let index = match self {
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
    prefix: Option<String>,
    rules: Option<String>,
    days: [Option<String>; 2],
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

pub(crate) fn resettable(field: Field, naming: &Naming) -> bool {
    let defaults = Naming::default();
    match field {
        Field::Mode => naming.mode != defaults.mode,
        Field::Prefix => naming.prefix != defaults.prefix,
        Field::Rules => !naming.instructions.is_empty(),
    }
}

impl Sidebar {
    pub(crate) fn worktree_settings(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let code = &mut self.dock.code;
        let page = &mut code.worktree_page;
        let settings = &mut code.worktrees;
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
            Edit::Choose(choice) => {
                if page.choosing == Some(choice) {
                    page.choosing = None;
                    cx.focus(choice.key());
                } else {
                    page.choosing = Some(choice);
                    cx.select(OPTIONS, choice.selected(settings));
                    cx.focus(OPTIONS);
                }
            }
            Edit::Pick(id) => {
                let Some(choice) = page.choosing.take() else {
                    return;
                };
                cx.focus(choice.key());
                let index = usize::try_from(id).unwrap_or(usize::MAX);
                match choice {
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
                            self.clear_cleanup_status();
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
                    Field::Mode => {
                        settings.naming.mode = defaults.mode;
                        cx.focus(NAMING);
                    }
                    Field::Prefix => {
                        page.prefix = None;
                        settings.naming.prefix = defaults.prefix;
                        cx.focus(PREFIX);
                    }
                    Field::Rules => {
                        page.rules = None;
                        cx.cancel(RULES_TIMER);
                        settings.naming.instructions.clear();
                        cx.focus(RULES);
                    }
                }
            }
            Edit::Deleted => {
                settings.cleanup_deleted = !settings.cleanup_deleted;
                cx.focus(DELETED);
                self.clear_cleanup_status();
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
                    return;
                };
                let Some(days) = draft
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(|n| rule.clamp(n))
                else {
                    return;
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
                        return;
                    }
                    *draft = None;
                }
                rule.set(&mut settings.retention, Some(days));
            }
        }
    }

    fn clear_cleanup_status(&mut self) {
        if let Some(live) = self.live.as_mut() {
            live.places.cleanup.status = None;
        }
    }
}
