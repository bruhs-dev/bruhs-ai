//! Shared thread grouping, search and status for the phone companion.
use crate::mobile::{MobileThread, MobileThreadState, MobileTurn};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Recent,
    Active,
    Projects,
    Usage,
    Context,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Approval,
    Reply,
    Desktop,
    Working,
    Done,
    Failed,
    Stopped,
    Idle,
}

impl Status {
    pub fn of(t: &MobileThread) -> Self {
        match (&t.state, t.needs_answer) {
            (MobileThreadState::NeedsApproval, _) => Self::Approval,
            (_, true) => Self::Reply,
            (MobileThreadState::LaptopAction, _) => Self::Desktop,
            (MobileThreadState::Running, _) => Self::Working,
            (MobileThreadState::Idle, _) => match t.last_turn {
                Some(MobileTurn::Finished) => Self::Done,
                Some(MobileTurn::Failed) => Self::Failed,
                Some(MobileTurn::Stopped) => Self::Stopped,
                _ => Self::Idle,
            },
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Approval => "Needs approval",
            Self::Reply => "Needs an answer",
            Self::Desktop => "Open on computer",
            Self::Working => "Working",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Idle => "Idle",
        }
    }
}

pub struct Directory<'a> {
    pub filter: Filter,
    pub pinned: &'a BTreeSet<String>,
    pub project: Option<&'a str>,
    pub search_open: bool,
    pub choosing_project: bool,
}

pub struct Groups<'a> {
    pub has_working: bool,
    pub sections: Vec<Section<'a>>,
}

pub struct Section<'a> {
    pub order: u8,
    pub name: &'a str,
    pub rows: Vec<&'a MobileThread>,
}

impl Directory<'_> {
    fn matches_project(&self, t: &MobileThread) -> bool {
        self.project.is_none_or(|name| name == t.project)
    }

    fn in_working_section(&self, t: &MobileThread) -> bool {
        self.filter == Filter::Recent
            && !self.search_open
            && !self.choosing_project
            && matches!(Status::of(t), Status::Working)
            && self.matches_project(t)
    }

    pub fn working<'a>(&self, threads: &'a [MobileThread]) -> Vec<&'a MobileThread> {
        let mut rows: Vec<_> = threads
            .iter()
            .filter(|t| self.in_working_section(t))
            .collect();
        rows.sort_by_key(|t| {
            (
                !self.pinned.contains(&t.id),
                std::cmp::Reverse(t.updated_at_ms),
                &t.id,
            )
        });
        rows
    }

    pub fn groups<'a>(&self, threads: &'a [MobileThread], query: &str) -> Groups<'a> {
        let active_only = self.filter == Filter::Active;
        let by_project = self.filter == Filter::Projects;
        let context = self.filter == Filter::Context;
        let mut has_working = false;
        let query = query.trim().to_lowercase();
        let mut groups = BTreeMap::new();
        for t in threads {
            if !self.matches_project(t) {
                continue;
            }
            if self.in_working_section(t) {
                has_working = true;
                continue;
            }
            if active_only && t.state == MobileThreadState::Idle && !t.needs_answer {
                continue;
            }
            let pinned = self.pinned.contains(&t.id);
            let state = Status::of(t).label();
            if !query.split_whitespace().all(|word| {
                [
                    t.title.as_str(),
                    t.project.as_str(),
                    t.model.as_str(),
                    if t.model.is_empty() {
                        ""
                    } else {
                        crate::agent::AgentProvider::for_model(&t.model).label()
                    },
                    t.branch.as_str(),
                    state,
                    if pinned { "pinned" } else { "" },
                ]
                .iter()
                .any(|part| part.to_lowercase().contains(word))
            }) {
                continue;
            }
            let group = if pinned {
                (0, "Pinned")
            } else if !by_project {
                (1, "Recent")
            } else if t.project.is_empty() {
                (2, "Without project")
            } else {
                (1, t.project.as_str())
            };
            groups.entry(group).or_insert_with(Vec::new).push(t);
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|((order, _), rows)| {
            (
                *order,
                std::cmp::Reverse(rows.iter().map(|t| t.updated_at_ms).max()),
            )
        });
        let sections = groups
            .into_iter()
            .map(|((order, name), mut rows)| {
                rows.sort_by_key(|t| (std::cmp::Reverse(t.updated_at_ms), &t.id));
                if context {
                    rows.sort_by(|a, b| {
                        let percent = |t: &MobileThread| {
                            t.context
                                .filter(|r| r.window > 0)
                                .map_or(-1., |r| r.percent())
                        };
                        percent(b).total_cmp(&percent(a))
                    });
                }
                Section { order, name, rows }
            })
            .collect();
        Groups {
            has_working,
            sections,
        }
    }
}

pub fn elapsed(start: i64, now: i64) -> String {
    let secs = now.saturating_sub(start).max(0) / 1000;
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs / 60 % 60),
    }
}

pub fn thread_age(updated: i64, now: i64) -> String {
    if updated <= 0 {
        return String::new();
    }
    let mins = now.saturating_sub(updated) / 60_000;
    match mins {
        ..=0 => "Now".into(),
        1..=59 => format!("{mins}m"),
        60..=1439 => format!("{}h", mins / 60),
        1440..=10079 => format!("{}d", mins / 1440),
        _ => format!("{}w", mins / 10080),
    }
}
