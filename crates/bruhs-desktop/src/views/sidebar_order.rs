//! Sidebar ordering. The shelf rules live in
//! `bruhs_models::logic::sidebar`. This module adapts desktop thread facts
//! onto that API.

use bruhs_models::logic::sidebar::{group_threads, FoldOpen, SidebarFacts, SidebarGroups};
use bruhs_models::time::{format_relative_ms, RelativeTimeStyle};
use bruhs_models::EpochMs;
use std::collections::HashSet;

/// Idle threads older than this fold into "Settled".
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "sidebar unit tests read the one-day settle window"
    )
)]
pub const SETTLED_AFTER_MS: i64 = bruhs_models::logic::sidebar::SETTLED_AFTER_MS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadMeta<'a> {
    pub id: &'a str,
    pub updated_at_ms: EpochMs,
    pub idle_settle_after_ms: Option<i64>,
    pub pinned: bool,
    pub settled: bool,
    pub pin_rank: Option<i64>,
    pub active_rank: Option<i64>,
    pub snoozed_until_ms: Option<i64>,
}

/// Same rules as the web. A pin does not keep an idle thread out of Settled.
/// Working and a thread that needs an answer never settle. A manual
/// `settled` flag does, including when the thread is also pinned.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "sidebar unit tests check the settle rule directly"
    )
)]
pub fn is_settled(
    thread: &ThreadMeta<'_>,
    now: EpochMs,
    active: Option<&str>,
    working: bool,
    unread: bool,
) -> bool {
    bruhs_models::logic::sidebar::is_settled(
        &facts(thread, active == Some(thread.id), working, false, unread),
        now.as_millis(),
    )
}

fn facts<'a>(
    thread: &'a ThreadMeta<'a>,
    active: bool,
    working: bool,
    needs_you: bool,
    unread: bool,
) -> SidebarFacts<'a> {
    SidebarFacts {
        id: thread.id,
        updated_at_ms: thread.updated_at_ms.as_millis(),
        idle_settle_after_ms: thread.idle_settle_after_ms,
        pinned: thread.pinned,
        settled: thread.settled,
        pin_rank: thread.pin_rank,
        active_rank: thread.active_rank,
        snoozed_until_ms: thread.snoozed_until_ms,
        working,
        needs_you,
        active,
        unread,
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SidebarOrder<'a> {
    pub pinned: Vec<&'a str>,
    pub active: Vec<&'a str>,
    pub working: Vec<&'a str>,
    pub snoozed: Vec<&'a str>,
    pub settled: Vec<&'a str>,
}

impl<'a> SidebarOrder<'a> {
    /// Pinned, active, then the open folds. Closed shelves are skipped.
    pub fn flattened(&self, folds: FoldOpen) -> Vec<&'a str> {
        let mut ids = Vec::new();
        ids.extend(self.pinned.iter().copied());
        ids.extend(self.active.iter().copied());
        if folds.working {
            ids.extend(self.working.iter().copied());
        }
        if folds.snoozed {
            ids.extend(self.snoozed.iter().copied());
        }
        if folds.settled {
            ids.extend(self.settled.iter().copied());
        }
        ids
    }

    fn from_groups(groups: &SidebarGroups, threads: &'a [ThreadMeta<'a>]) -> Self {
        let by_id = threads
            .iter()
            .map(|thread| thread.id)
            .collect::<HashSet<_>>();
        let resolve = |ids: &[String]| {
            ids.iter()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .collect()
        };
        Self {
            pinned: resolve(&groups.pinned),
            active: resolve(&groups.active),
            working: resolve(&groups.working),
            snoozed: resolve(&groups.snoozed),
            settled: resolve(&groups.settled),
        }
    }
}

/// Bucket `threads` with the shared shelf rules.
pub fn sidebar_order<'a>(
    threads: &'a [ThreadMeta<'a>],
    now: EpochMs,
    active: Option<&str>,
    working: &dyn Fn(&str) -> bool,
    needs_you: &dyn Fn(&str) -> bool,
    unread: &dyn Fn(&str) -> bool,
    working_section: bool,
) -> SidebarOrder<'a> {
    let rows: Vec<SidebarFacts<'_>> = threads
        .iter()
        .map(|thread| {
            facts(
                thread,
                active == Some(thread.id),
                working(thread.id),
                needs_you(thread.id),
                unread(thread.id),
            )
        })
        .collect();
    let groups = group_threads(&rows, now.as_millis(), working_section);
    SidebarOrder::from_groups(&groups, threads)
}

/// Compact relative age for sidebar cards: `now`, `5m`, `3h`, `2d`, `1w`.
pub fn relative_age(then: EpochMs, now: EpochMs) -> String {
    format_relative_ms(then, now, RelativeTimeStyle::Compact)
}

#[cfg(test)]
mod tests;
