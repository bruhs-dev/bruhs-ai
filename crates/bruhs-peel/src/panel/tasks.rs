use super::{Backend, Item, Panel, Rows, Snapshot, Tool};
use peel::{Key, RowButton, RowCommand};

pub(super) const STOP: Key = "stop-background-task";
pub(super) const DISMISS: Key = "dismiss-background-task";

impl Panel {
    pub(super) fn task_rows_changed(&mut self, snapshot: &Snapshot) {
        let ids: std::collections::HashMap<_, _> = self
            .entries
            .iter()
            .map(|(id, name, _)| (name.as_str(), *id))
            .collect();
        let mut rows = Vec::with_capacity(snapshot.tasks.len());
        let mut entries = Vec::with_capacity(snapshot.tasks.len());
        for running in [true, false] {
            let mut group = snapshot
                .tasks
                .iter()
                .filter(|t| t.running == running)
                .peekable();
            if cfg!(target_os = "macos") && group.peek().is_some() {
                let (id, label) = if running {
                    (u64::MAX, "Running")
                } else {
                    (u64::MAX - 1, "Recent")
                };
                rows.push(Item::new(id, label).heading());
            }
            for t in group {
                let id = ids.get(t.id.as_str()).copied().unwrap_or_else(|| {
                    self.serial += 1;
                    self.serial
                });
                let mut item = Item::new(id, t.label.as_str()).detail(t.status.as_str());
                if cfg!(target_os = "macos") && self.expanded.as_ref() != Some(&t.id) {
                    let (key, label) = if running {
                        (STOP, "Stop")
                    } else {
                        (DISMISS, "Dismiss")
                    };
                    item = item.context_menu(vec![RowCommand {
                        key,
                        label: label.into(),
                    }]);
                }
                rows.push(item);
                entries.push((id, t.id.clone(), false));
            }
        }
        self.entries = entries;
        self.rows = if cfg!(target_os = "macos") {
            Rows::with_buttons(
                rows,
                [
                    RowButton {
                        key: STOP,
                        width: 64,
                        icon: None,
                    },
                    RowButton {
                        key: DISMISS,
                        width: 78,
                        icon: None,
                    },
                ],
            )
        } else {
            Rows::new(rows)
        }
        .expect("unique registry ids");
    }

    pub(super) fn task_command(&mut self, row: u64, key: Key, service: &dyn Backend) {
        let Some(index) = self.rows.position(row) else {
            return;
        };
        let item = &self.rows.items()[index];
        if !item
            .commands
            .as_ref()
            .is_some_and(|commands| commands.iter().any(|command| command.key == key))
        {
            return;
        }
        let Some((_, id, _)) = self.entries.iter().find(|entry| entry.0 == row) else {
            return;
        };
        self.apply_task_command(&id.clone(), key, service);
    }

    pub(super) fn expanded_command(&mut self, id: &str, key: Key, service: &dyn Backend) {
        if self.expanded.as_deref() == Some(id) {
            self.apply_task_command(id, key, service);
        }
    }

    fn apply_task_command(&mut self, id: &str, key: Key, service: &dyn Backend) {
        if !self.open || self.active != Tool::Tasks || self.adding {
            return;
        }
        let Some(task) = self
            .tasks
            .as_ref()
            .and_then(|s| s.tasks.iter().find(|task| task.id == id))
        else {
            return;
        };
        self.error = match key {
            STOP if task.running => service.stop(id),
            DISMISS if !task.running => service.dismiss(id),
            _ => return,
        }
        .err();
    }
}
