use super::*;
use crate::chat::placement::settings::{self as worktree, Days};
use crate::chat::placement::ProjectDefaults;
use bruhs_models::coordination::worktree::CleanupMode;

pub(super) const ROLES: u64 = 40;
const INTERVAL: u64 = 41;
const TEMPLATES: u64 = 42;
const SUBMODULES: u64 = 43;
const SETTLED: u64 = 44;
const UNCHANGED: u64 = 45;
const KEEP_WHEN: u64 = 46;
const FIRST: u64 = ROLES;
const LAST: u64 = KEEP_WHEN;

pub(super) fn is_row(id: u64) -> bool {
    (FIRST..=LAST).contains(&id)
}

pub(super) fn page_of(id: u64) -> u64 {
    match id {
        ROLES | INTERVAL => PROVIDERS,
        TEMPLATES => SOURCE_CONTROL,
        _ => WORKTREES,
    }
}

pub(super) fn entries() -> [(u64, &'static str, &'static str, &'static str); 7] {
    [
        (
            ROLES,
            "Roles",
            providers::TITLE,
            "effort role presets models access instructions",
        ),
        (
            INTERVAL,
            providers::INTERVAL_LABEL,
            providers::TITLE,
            "provider health check refresh interval seconds scheduled",
        ),
        (
            TEMPLATES,
            "Use the repository template for pull request drafts",
            "Source control",
            "pull request templates description draft",
        ),
        (
            SUBMODULES,
            worktree::Choice::Submodules.name(),
            "Worktrees",
            "git submodules initialize recursive top level",
        ),
        (
            SETTLED,
            Days::Settled.label(),
            "Worktrees",
            "settled days grace period cleanup",
        ),
        (
            UNCHANGED,
            "Remove worktrees with no unique commits",
            "Worktrees",
            "unique commits default branch cleanup",
        ),
        (
            KEEP_WHEN,
            worktree::Choice::KeepWhen.name(),
            "Worktrees",
            "keep tracked untracked ignored files prevent cleanup",
        ),
    ]
}

impl Sidebar {
    pub(super) fn reveal_row(&mut self, id: u64, origin: Key, cx: &mut Context<Action>) {
        match id {
            ROLES | INTERVAL => {
                self.open_providers(origin, cx);
                if id == ROLES {
                    cx.focus(roles::NEW);
                } else {
                    self.dock.runtimes.expand();
                    cx.focus(providers::INTERVAL);
                }
            }
            TEMPLATES => {
                self.open_code(code::Page::SourceControl, origin, cx);
                self.dock.code.expand_writer();
                cx.focus(code::TEMPLATES);
            }
            _ => {
                self.open_code(code::Page::Worktrees, origin, cx);
                let custom = self
                    .worktree_project()
                    .and_then(ProjectDefaults::mode)
                    .is_some_and(|mode| mode == CleanupMode::Custom);
                if id != SUBMODULES && !custom {
                    self.set_worktree_scope(String::new(), cx);
                }
                let page = &mut self.dock.code.worktree_page;
                let key = match id {
                    SUBMODULES => {
                        page.creation_advanced = true;
                        worktree::SUBMODULES
                    }
                    SETTLED => Days::Settled.keys()[0],
                    UNCHANGED => worktree::UNCHANGED,
                    _ => worktree::KEEP_WHEN,
                };
                if id != SUBMODULES {
                    page.cleanup_advanced = true;
                }
                cx.focus(key);
            }
        }
    }
}
