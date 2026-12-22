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
const FIRST_RUNTIME: u64 = KEEP_WHEN + 1;
const LAST: u64 = KEEP_WHEN + providers::RUNTIMES.len() as u64;
const _: () = assert!(LAST < keyboard::COMMAND_BASE);

pub(super) fn is_row(id: u64) -> bool {
    (FIRST..=LAST).contains(&id)
}

pub(super) fn page_of(id: u64) -> u64 {
    match id {
        ROLES | INTERVAL | FIRST_RUNTIME..=LAST => PROVIDERS,
        TEMPLATES => SOURCE_CONTROL,
        _ => WORKTREES,
    }
}

pub(super) fn entries<'a>() -> impl Iterator<Item = (u64, &'static str, &'static str, &'a str)> {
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
    .into_iter()
    .chain(
        (FIRST_RUNTIME..=LAST)
            .zip(providers::RUNTIMES)
            .map(|(id, provider)| {
                (
                    id,
                    provider.label(),
                    providers::TITLE,
                    "agents runtimes enable disable health status",
                )
            }),
    )
}

impl Sidebar {
    pub(super) fn reveal_row(&mut self, id: u64, origin: Key, cx: &mut Context<Action>) {
        match id {
            FIRST_RUNTIME..=LAST => {
                let index = usize::try_from(id - FIRST_RUNTIME).expect("built-in runtime index");
                let provider = providers::RUNTIMES[index];
                self.open_providers(origin, cx);
                self.runtime_event(providers::Change::Select(provider), cx);
                cx.focus(providers::select_key(provider));
            }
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
