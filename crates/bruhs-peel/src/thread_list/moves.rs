use super::*;
use bruhs_models::logic::sidebar::{drag_effect, place_id, ranks_for, DragEffect, SidebarSection};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Drop {
    pub(crate) key: u64,
    pub(crate) section: SidebarSection,
    pub(crate) index: usize,
}

fn badge(effect: DragEffect) -> Option<&'static str> {
    match effect {
        DragEffect::PinAt(_) => Some("Pin"),
        DragEffect::UnpinAt(_) => Some("Unpin"),
        DragEffect::Settle => Some("Settle"),
        DragEffect::UnsettleAt(_) => Some("Un-settle"),
        DragEffect::WakeAt(_) => Some("Wake"),
        _ => None,
    }
}

impl Sidebar {
    fn shelf_of(&self, id: &str) -> Option<SidebarSection> {
        let groups = &self.groups;
        [
            (SidebarSection::Pinned, &groups.pinned),
            (SidebarSection::Active, &groups.active),
            (SidebarSection::Working, &groups.working),
            (SidebarSection::Snoozed, &groups.snoozed),
            (SidebarSection::Settled, &groups.settled),
        ]
        .into_iter()
        .find_map(|(section, ids)| ids.iter().any(|t| t == id).then_some(section))
    }

    fn shelf_ids(&self, section: SidebarSection) -> &[String] {
        match section {
            SidebarSection::Pinned => &self.groups.pinned,
            _ => &self.groups.active,
        }
    }

    pub(crate) fn arrangeable(&self) -> bool {
        !self.folders.enabled
            && self.query.trim().is_empty()
            && self.scope.is_empty()
            && !self.dock.page.away()
    }

    pub(crate) fn thread_drop(&self, key: u64, spot: RowSpot) -> Option<Drop> {
        if !self.arrangeable() {
            return None;
        }
        let id = self.ids.get(usize::try_from(key).ok()?)?;
        let from = self.shelf_of(id)?;
        let (section, index) = match folds::shelf(spot.id) {
            Some(section) => (section, 0),
            None => {
                let target = self.ids.get(usize::try_from(spot.id).ok()?)?;
                let section = self.shelf_of(target)?;
                if matches!(section, SidebarSection::Pinned | SidebarSection::Active) {
                    let ids = self.shelf_ids(section);
                    let slot = ids.iter().position(|t| t == target)? + usize::from(spot.after);
                    let own = ids.iter().position(|t| t == id).filter(|_| from == section);
                    let removed_before = own.is_some_and(|own| own < slot);
                    (section, slot - usize::from(removed_before))
                } else {
                    (section, 0)
                }
            }
        };
        Some(Drop {
            key,
            section,
            index,
        })
    }

    fn drop_effect(&self, drop: Drop) -> DragEffect {
        let Some(id) = usize::try_from(drop.key)
            .ok()
            .and_then(|key| self.ids.get(key))
        else {
            return DragEffect::None;
        };
        let Some(from) = self.shelf_of(id) else {
            return DragEffect::None;
        };
        let working = self.live.as_ref().is_some_and(|l| l.working(drop.key));
        if drop.section == SidebarSection::Settled && working {
            return DragEffect::None;
        }
        drag_effect(from, drop.section, drop.index, self.working_section)
    }

    pub(crate) fn thread_move(&self, key: u64, spot: RowSpot) -> Option<RowMove<Action>> {
        let drop = self.thread_drop(key, spot)?;
        let effect = self.drop_effect(drop);
        (effect != DragEffect::None).then_some(RowMove {
            action: Action::MoveThread(drop),
            badge: badge(effect),
        })
    }

    pub(crate) fn move_thread(&mut self, drop: Drop, cx: &mut Context<Action>) {
        let effect = self.drop_effect(drop);
        let (pinned, index) = match effect {
            DragEffect::None => return,
            DragEffect::Settle => {
                self.change_shelf(drop.key, shelf::Change::Settle, cx);
                self.refresh();
                return;
            }
            DragEffect::PinAt(index) | DragEffect::ReorderPinned(index) => (true, index),
            DragEffect::UnpinAt(index)
            | DragEffect::UnsettleAt(index)
            | DragEffect::WakeAt(index)
            | DragEffect::ReorderActive(index) => (false, index),
        };
        let id = self.id(drop.key).to_owned();
        let destination = if pinned {
            SidebarSection::Pinned
        } else {
            SidebarSection::Active
        };
        let previous = self.shelf_ids(destination).to_vec();
        let order = place_id(&previous, &id, index);
        if order == previous {
            return;
        }
        let restoring = matches!(
            self.shelf_of(&id),
            Some(SidebarSection::Settled | SidebarSection::Snoozed)
        );
        let before = self.threads[&id].shelf;
        let mut changed = Vec::new();
        for (other, rank) in ranks_for(&order) {
            let Some(thread) = self.threads.get_mut(&other) else {
                continue;
            };
            let shelf = &mut thread.shelf;
            if other == id {
                match effect {
                    DragEffect::PinAt(_) => {
                        if restoring {
                            shelf.restore(thread.updated_at_ms);
                        }
                        shelf.pinned = true;
                        shelf.settled = false;
                        shelf.snoozed_until_ms = None;
                    }
                    DragEffect::UnpinAt(_) => {
                        shelf.pinned = false;
                        shelf.pin_rank = None;
                    }
                    DragEffect::WakeAt(_) | DragEffect::UnsettleAt(_) => {
                        shelf.snoozed_until_ms = None;
                        shelf.restore(thread.updated_at_ms);
                    }
                    _ => {}
                }
            }
            let slot = if pinned {
                &mut shelf.pin_rank
            } else {
                &mut shelf.active_rank
            };
            if *slot != Some(rank) || other == id {
                *slot = Some(rank);
                changed.push(other);
            }
        }
        if matches!(effect, DragEffect::WakeAt(_) | DragEffect::PinAt(_)) {
            self.cancel_quota(drop.key, cx);
        }
        if matches!(effect, DragEffect::UnpinAt(_)) {
            self.offer_shelf_undo(id, before, "Thread unpinned", cx);
        } else {
            self.forget_undo(&id, cx);
        }
        for other in &changed {
            let thread = &self.threads[other];
            if let Some(writer) = &mut self.workspace_copy {
                writer.save_shelf(thread.key, other, thread.shelf, cx);
            }
        }
        self.regroup();
        self.arm_snooze(cx);
        self.refresh();
        cx.select_in_place("threads", drop.key);
    }
}
