use super::{group_threads, Action, Context, EpochMs, Sidebar, SidebarFacts};
use bruhs_models::logic::sidebar::{
    section, SidebarSection, ThreadMenuEntry, ThreadMenuFacts, UNDO_MS,
};
use bruhs_models::thread_link::ThreadAccess;
use peel::{Key, RowCommand};
use std::{collections::HashMap, sync::Arc};

const UNDO: &str = "undo-shelf";

pub(super) struct UndoShelf {
    id: String,
    previous: Restore,
    pub message: &'static str,
}

enum Restore {
    Shelf(Shelf),
    Draft(String),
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
    pub(super) fn sent_turn(&mut self, key: u64, cx: &mut Context<Action>) {
        if self.settled || self.snoozed_until_ms.is_some() {
            self.settled = false;
            self.settled_at_ms = None;
            self.snoozed_until_ms = None;
            cx.emit(Action::Snooze(super::snooze::Event::Resumed(key)));
        }
    }

    pub(super) fn restore(&mut self, updated: i64) {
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
        "delete-thread" => return Action::Archive(super::archive::Event::AskRemove(key)),
        "discard" => return Action::DiscardDraft(key),
        "rename" => return Action::StartRename(key),
        "regenerate-title" => return Action::Title(super::titles::Event::Regenerate(key)),
        "messaging-on" | "messaging-off" => return Action::Messaging(key),
        "snooze" => return Action::Snooze(super::snooze::Event::Open(key)),
        _ => unreachable!("only mounted shelf commands are dispatched"),
    };
    Action::Shelf(key, change)
}

#[derive(Default)]
pub(super) struct Menus(HashMap<ThreadMenu, Arc<[RowCommand]>>);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ThreadMenu {
    pinned: bool,
    settled: bool,
    snoozed: bool,
    draft: bool,
    removable: bool,
    task_linked: bool,
    titles: bool,
    titling: bool,
    messaging: Option<bool>,
}

impl ThreadMenu {
    fn commands(self) -> Arc<[RowCommand]> {
        let facts = ThreadMenuFacts {
            pinned: self.pinned,
            settled: self.settled,
            snoozed: self.snoozed,
            has_draft: self.draft,
            title_action_disabled: self.titling,
            ..Default::default()
        };
        let command = |key, entry: ThreadMenuEntry| RowCommand {
            key,
            label: entry.label().into(),
        };
        let mut commands: Vec<_> = facts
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
                command(key, entry)
            })
            .collect();
        commands.push(RowCommand {
            key: "snooze",
            label: "Snooze".into(),
        });
        commands.push(RowCommand::separator());
        for entry in facts.edit_actions() {
            match entry {
                ThreadMenuEntry::Rename => commands.push(command("rename", entry)),
                ThreadMenuEntry::RegenerateTitle { enabled } if self.titles => {
                    commands.push(RowCommand {
                        key: "regenerate-title",
                        label: if enabled {
                            entry.label()
                        } else {
                            "Regenerating…"
                        }
                        .into(),
                    });
                }
                ThreadMenuEntry::DiscardDraft => commands.push(command("discard", entry)),
                _ => {}
            }
        }
        match self.messaging {
            Some(false) => commands.push(RowCommand {
                key: "messaging-on",
                label: "Enable thread messaging".into(),
            }),
            Some(true) => commands.push(RowCommand {
                key: "messaging-off",
                label: "Disable thread messaging".into(),
            }),
            None => {}
        }
        if self.removable {
            commands.push(RowCommand::separator());
            commands.push(command(
                "archive",
                ThreadMenuEntry::Archive { enabled: true },
            ));
            if !self.task_linked {
                commands.push(command("delete-thread", ThreadMenuEntry::Delete));
            }
        }
        commands.into()
    }
}

impl Menus {
    pub fn for_thread(&mut self, sidebar: &Sidebar, id: &str) -> Arc<[RowCommand]> {
        let facts = sidebar.facts(id);
        let pinned = facts.pinned;
        let now = sidebar.now.as_millis();
        let settled = section(&facts, now, sidebar.working_section) == SidebarSection::Settled;
        let snoozed = facts.snoozed_until_ms.is_some_and(|until| until > now);
        let thread = &sidebar.threads[id];
        let menu = ThreadMenu {
            pinned,
            settled,
            snoozed,
            draft: id == sidebar.current && !thread.draft.is_empty(),
            removable: sidebar.can_archive(thread.key),
            task_linked: !sidebar.task_linked_removable(id),
            titles: sidebar.titles.available(),
            titling: sidebar.titles.pending(id),
            messaging: sidebar
                .live
                .is_some()
                .then_some(thread.access != ThreadAccess::Off),
        };
        self.0
            .entry(menu)
            .or_insert_with(|| menu.commands())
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
        let ends_recovery = match change {
            Change::Snooze(_) | Change::Wake => true,
            Change::Settle => !was_settled,
            Change::Pin => false,
        };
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
                self.unread.remove(&id);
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
            self.offer_undo(id.clone(), Restore::Shelf(previous), message, cx);
        } else if self.undo_shelf.as_ref().is_some_and(|undo| undo.id == id) {
            self.undo_shelf = None;
            cx.cancel(UNDO);
        }
        if ends_recovery {
            self.cancel_quota(key, cx);
        }
        if matches!(change, Change::Settle) && !was_settled {
            self.settle_scripts(&id, cx);
        }
        self.shelf_changed(&id, cx);
    }

    pub(super) fn offer_shelf_undo(
        &mut self,
        id: String,
        previous: Shelf,
        message: &'static str,
        cx: &mut Context<Action>,
    ) {
        self.offer_undo(id, Restore::Shelf(previous), message, cx);
    }

    fn offer_undo(
        &mut self,
        id: String,
        previous: Restore,
        message: &'static str,
        cx: &mut Context<Action>,
    ) {
        self.undo_shelf = Some(UndoShelf {
            id,
            previous,
            message,
        });
        cx.after(
            UNDO,
            std::time::Duration::from_millis(UNDO_MS.cast_unsigned()),
            Action::ExpireShelf,
        );
    }

    pub(super) fn discard_draft(&mut self, key: u64, cx: &mut Context<Action>) {
        let id = self.current.clone();
        let thread = &self.threads[&id];
        if thread.key != key || thread.draft.is_empty() {
            return;
        }
        let text = thread.draft.clone();
        self.edit_draft(String::new(), Some(0), cx);
        self.offer_undo(id, Restore::Draft(text), "Draft discarded", cx);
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
        match undo.previous {
            Restore::Draft(text) if undo.id == self.current => {
                let end = text.len();
                self.edit_draft(text, Some(end), cx);
                cx.focus_at("draft", end);
            }
            previous => {
                let Some(thread) = self.threads.get_mut(&undo.id) else {
                    return;
                };
                match previous {
                    Restore::Shelf(previous) => {
                        thread.shelf = previous;
                        self.shelf_changed(&undo.id, cx);
                    }
                    Restore::Draft(text) => thread.draft = text,
                }
            }
        }
    }

    pub(super) fn shelf_changed(&mut self, id: &str, cx: &mut Context<Action>) {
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

    pub(super) fn reconcile_unread(&mut self, cx: &mut Context<Action>) {
        let Some(live) = &self.live else { return };
        let threads = &self.threads;
        let before = self.unread.len();
        self.unread
            .retain(|id| threads.get(id).is_none_or(|t| !live.working(t.key)));
        if self.unread.len() != before {
            self.refresh_shelves();
            cx.keep_selection("threads");
        }
    }

    pub(super) fn facts<'a>(&self, id: &'a str) -> SidebarFacts<'a> {
        let thread = &self.threads[id];
        let shelf = &thread.shelf;
        SidebarFacts {
            id,
            active: id == self.current,
            updated_at_ms: thread.updated_at_ms,
            idle_settle_after_ms: self
                .panel
                .lifecycle
                .as_ref()
                .map_or(shelf.idle_settle_after_ms, |state| state.delay(id, thread)),
            pinned: shelf.pinned,
            settled: shelf.settled,
            pin_rank: shelf.pin_rank,
            active_rank: shelf.active_rank,
            snoozed_until_ms: shelf.snoozed_until_ms,
            working: self.live.as_ref().is_some_and(|l| l.working(thread.key)),
            needs_you: self.live.as_ref().is_some_and(|l| l.waiting(thread.key)),
            unread: self.unread.contains(id),
        }
    }

    pub(super) fn regroup(&mut self) {
        self.panel.scripts.shelves_changed();
        let facts: Vec<_> = self.active_ids().map(|id| self.facts(id)).collect();
        self.groups = group_threads(
            &facts,
            self.now.as_millis(),
            self.working_section && !self.folders.enabled,
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::Sidebar;
    use peel::{Control, Input, Role, Session};

    fn labels(ui: &Session<Sidebar>, key: u64) -> Vec<String> {
        let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
            panic!("thread list");
        };
        let row = &rows.items()[rows.position(key).unwrap()];
        row.commands
            .as_ref()
            .unwrap()
            .iter()
            .map(|c| {
                if c.is_separator() {
                    "-".to_owned()
                } else {
                    c.label.to_string()
                }
            })
            .collect()
    }

    #[test]
    fn thread_menu_groups_match_the_desktop_and_skip_separators() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let key = ui.model().threads["thread-0"].key;
        assert_eq!(
            labels(&ui, key),
            [
                "Unpin",
                "Settle",
                "Snooze",
                "-",
                "Rename",
                "-",
                "Archive thread",
                "Delete thread"
            ]
        );
        assert!(!ui.input("threads", Input::ContextMenu(key, "")));
        assert!(ui.input("draft", Input::Edit("Half a thought".into())));
        assert_eq!(
            labels(&ui, key),
            [
                "Unpin",
                "Settle",
                "Snooze",
                "-",
                "Rename",
                "Discard draft",
                "-",
                "Archive thread",
                "Delete thread"
            ]
        );
        let other = ui.model().threads["thread-1"].key;
        assert!(
            !labels(&ui, other).contains(&"Discard draft".to_owned()),
            "only the open thread's draft can be discarded"
        );
    }

    #[test]
    fn discarding_a_draft_offers_undo() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let key = ui.model().threads["thread-0"].key;
        assert!(ui.input("draft", Input::Edit("Half a thought 🍊".into())));
        assert!(ui.input("threads", Input::ContextMenu(key, "discard")));
        assert!(ui.model().threads["thread-0"].draft.is_empty());
        assert!(ui.find(Role::Label, "Draft discarded").is_some());
        assert!(!labels(&ui, key).contains(&"Discard draft".to_owned()));
        assert!(!ui.input("threads", Input::ContextMenu(key, "discard")));
        assert!(ui.input("undo-shelf", Input::Activate));
        assert_eq!(ui.model().threads["thread-0"].draft, "Half a thought 🍊");
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.node("undo-shelf").is_none());
    }

    #[test]
    fn deleting_the_open_thread_asks_first_and_opens_a_new_one() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let key = ui.model().threads["thread-0"].key;
        assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
        assert_eq!(ui.take_focus(), Some("thread-delete-cancel"));
        assert!(ui.node("thread-delete-detail").is_some());
        assert!(ui.dismiss_dialog());
        assert!(ui.model().threads.contains_key("thread-0"));
        assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
        assert!(ui.input("thread-delete-confirm", Input::Activate));
        assert!(!ui.model().threads.contains_key("thread-0"));
        assert_ne!(ui.model().current, "thread-0");
        assert!(!ui.input("threads", Input::Open(key)));
        assert_eq!(ui.take_focus(), Some("threads"));
    }
}
