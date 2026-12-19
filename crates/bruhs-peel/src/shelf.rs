use super::{group_threads, Action, Context, EpochMs, Sidebar, SidebarFacts};
use bruhs_models::logic::sidebar::{
    section, SidebarSection, ThreadMenuEntry, ThreadMenuFacts, UNDO_MS,
};
use peel::{Key, RowCommand};
use std::{collections::HashMap, sync::Arc};

const UNDO: &str = "undo-shelf";

pub(super) struct UndoShelf {
    id: String,
    previous: Shelf,
    pub message: &'static str,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Shelf {
    pub pinned: bool,
    pub settled: bool,
    pub pin_rank: Option<i64>,
    pub active_rank: Option<i64>,
    pub snoozed_until_ms: Option<i64>,
    pub settled_at_ms: Option<EpochMs>,
    pub idle_settle_resumed_at: Option<EpochMs>,
    idle_settle_after_ms: Option<i64>,
}

impl From<SidebarFacts<'_>> for Shelf {
    fn from(f: SidebarFacts<'_>) -> Self {
        Self {
            pinned: f.pinned,
            settled: f.settled,
            pin_rank: f.pin_rank,
            active_rank: f.active_rank,
            snoozed_until_ms: f.snoozed_until_ms,
            idle_settle_after_ms: f.idle_settle_after_ms,
            ..Default::default()
        }
    }
}

impl Shelf {
    fn restore(&mut self, updated: i64) {
        self.settled = false;
        self.settled_at_ms = None;
        self.idle_settle_resumed_at = Some(EpochMs::saturating_from_i64(updated));
        self.idle_settle_after_ms = None;
        self.active_rank = None;
    }
}

#[derive(Clone, Copy)]
pub(super) enum Change {
    Pin,
    Settle,
    Wake,
    Snooze(i64),
}

pub(super) fn command(key: u64, operation: Key) -> Action {
    let change = match operation {
        "pin" | "unpin" => Change::Pin,
        "settle" | "unsettle" => Change::Settle,
        "wake" => Change::Wake,
        "archive" => return Action::Archive(super::archive::Event::Store(key)),
        "rename" => return Action::StartRename(key),
        "snooze" => return Action::Snooze(super::snooze::Event::Open(key)),
        _ => unreachable!("only mounted shelf commands are dispatched"),
    };
    Action::Shelf(key, change)
}

#[derive(Default)]
pub(super) struct Menus(HashMap<(bool, bool, bool, bool), Arc<[RowCommand]>>);

impl Menus {
    pub fn for_thread(&mut self, sidebar: &Sidebar, id: &str) -> Arc<[RowCommand]> {
        let facts = sidebar.facts(id);
        let pinned = facts.pinned;
        let now = sidebar.now.as_millis();
        let settled = section(&facts, now, sidebar.working_section) == SidebarSection::Settled;
        let snoozed = facts.snoozed_until_ms.is_some_and(|until| until > now);
        let archive = sidebar.can_archive(sidebar.threads[id].key);
        self.0
            .entry((pinned, settled, snoozed, archive))
            .or_insert_with(|| {
                ThreadMenuFacts {
                    pinned,
                    settled,
                    snoozed,
                    ..Default::default()
                }
                .shelf_actions()
                .into_iter()
                .map(|entry| {
                    let key = match entry {
                        ThreadMenuEntry::Pin { pinned: false } => "pin",
                        ThreadMenuEntry::Pin { pinned: true } => "unpin",
                        ThreadMenuEntry::Settle { settled: false } => "settle",
                        ThreadMenuEntry::Settle { settled: true } => "unsettle",
                        ThreadMenuEntry::Wake => "wake",
                        _ => unreachable!("shelf actions"),
                    };
                    RowCommand {
                        key,
                        label: entry.label().into(),
                    }
                })
                .chain([
                    RowCommand {
                        key: "snooze",
                        label: "Snooze".into(),
                    },
                    RowCommand {
                        key: "rename",
                        label: ThreadMenuEntry::Rename.label().into(),
                    },
                ])
                .chain(archive.then_some(RowCommand {
                    key: "archive",
                    label: ThreadMenuEntry::Archive { enabled: true }.label().into(),
                }))
                .collect()
            })
            .clone()
    }
}

impl Sidebar {
    pub(super) fn change_shelf(&mut self, key: u64, change: Change, cx: &mut Context<Action>) {
        let id = self.id(key).to_owned();
        let was_settled = self.groups.settled.contains(&id);
        let thread = self.threads.get_mut(&id).expect("target thread");
        let shelf = &mut thread.shelf;
        let previous = *shelf;
        let undo = match change {
            Change::Snooze(until) => {
                shelf.snoozed_until_ms = Some(until);
                Some("Thread snoozed")
            }
            Change::Pin => {
                shelf.pinned = !shelf.pinned;
                shelf.pin_rank = None;
                if shelf.pinned {
                    if was_settled {
                        shelf.restore(thread.updated_at_ms);
                    }
                    shelf.settled = false;
                    shelf.snoozed_until_ms = None;
                    None
                } else {
                    Some("Thread unpinned")
                }
            }
            Change::Settle if !was_settled => {
                shelf.settled = true;
                shelf.settled_at_ms = Some(EpochMs::now());
                shelf.idle_settle_resumed_at = None;
                shelf.pinned = false;
                shelf.pin_rank = None;
                shelf.active_rank = None;
                shelf.snoozed_until_ms = None;
                Some("Thread settled")
            }
            Change::Settle | Change::Wake => {
                if matches!(change, Change::Wake) {
                    shelf.snoozed_until_ms = None;
                }
                shelf.restore(thread.updated_at_ms);
                None
            }
        };
        if let Some(message) = undo {
            self.undo_shelf = Some(UndoShelf {
                id: id.clone(),
                previous,
                message,
            });
            cx.after(
                UNDO,
                std::time::Duration::from_millis(UNDO_MS.cast_unsigned()),
                Action::ExpireShelf,
            );
        } else if self.undo_shelf.as_ref().is_some_and(|undo| undo.id == id) {
            self.undo_shelf = None;
            cx.cancel(UNDO);
        }
        self.shelf_changed(&id, cx);
    }

    pub(super) fn forget_undo(&mut self, id: &str, cx: &mut Context<Action>) {
        if self.undo_shelf.as_ref().is_some_and(|u| u.id == id) {
            self.undo_shelf = None;
            cx.cancel(UNDO);
        }
    }

    pub(super) fn undo_shelf(&mut self, cx: &mut Context<Action>) {
        let Some(undo) = self.undo_shelf.take() else {
            return;
        };
        cx.cancel(UNDO);
        let Some(thread) = self.threads.get_mut(&undo.id) else {
            return;
        };
        thread.shelf = undo.previous;
        self.shelf_changed(&undo.id, cx);
    }

    fn shelf_changed(&mut self, id: &str, cx: &mut Context<Action>) {
        let thread = &self.threads[id];
        if let Some(writer) = &mut self.workspace_copy {
            writer.save_shelf(thread.key, id, thread.shelf, cx);
        }
        self.regroup();
        self.arm_snooze(cx);
    }

    pub(super) fn refresh_shelves(&mut self) {
        self.regroup();
        self.refresh();
    }

    fn facts<'a>(&self, id: &'a str) -> SidebarFacts<'a> {
        let thread = &self.threads[id];
        let shelf = &thread.shelf;
        SidebarFacts {
            id,
            active: id == self.current,
            updated_at_ms: thread.updated_at_ms,
            idle_settle_after_ms: shelf.idle_settle_after_ms,
            pinned: shelf.pinned,
            settled: shelf.settled,
            pin_rank: shelf.pin_rank,
            active_rank: shelf.active_rank,
            snoozed_until_ms: shelf.snoozed_until_ms,
            working: self.live.as_ref().is_some_and(|l| l.working(thread.key)),
            needs_you: self.live.as_ref().is_some_and(|l| l.waiting(thread.key)),
            unread: false,
        }
    }

    pub(super) fn regroup(&mut self) {
        let facts: Vec<_> = self.active_ids().map(|id| self.facts(id)).collect();
        self.groups = group_threads(&facts, self.now.as_millis(), self.working_section);
    }
}
