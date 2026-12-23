mod listing;
pub use listing::{TaskDetails, TaskListing};
#[cfg(target_os = "macos")]
mod rows;
#[cfg(target_os = "macos")]
mod timed;
use super::{code_style, Task, TextBuffer};
use super::{Action, Arc, Backend, Context, Event, Item, Panel, Rows, Snapshot, Tool, WATCH};
#[cfg(target_os = "macos")]
use bruhs_models::EpochMs;
use peel::{Key, RowCommand};
#[cfg(target_os = "macos")]
pub(super) use timed::Presentation;

pub(super) const STOP: Key = "stop-background-task";
pub(super) const DISMISS: Key = "dismiss-background-task";

impl Panel {
    pub(super) fn listen(&self, after: Option<u64>, cx: &mut Context<Action>) {
        let service = self.service.as_ref().expect("live panel");
        #[cfg(target_os = "macos")]
        let changes = service.task_listing(after);
        #[cfg(not(target_os = "macos"))]
        let changes = service.tasks(after);
        cx.local_for(WATCH, 0, async move {
            #[cfg(target_os = "macos")]
            let event = {
                let TaskListing { snapshot, details } = changes.await;
                if details.is_empty() {
                    Event::Changed(Arc::new(snapshot))
                } else {
                    Event::Listed(Arc::new(snapshot), Arc::new(details))
                }
            };
            #[cfg(not(target_os = "macos"))]
            let event = Event::Changed(Arc::new(changes.await));
            Action::Panel(event)
        });
    }

    #[cfg(target_os = "macos")]
    pub(super) fn prepare_task_rows(&mut self, now: EpochMs) {
        if self.presentation.needs_update(self.width, now) {
            if let Some(snapshot) = self.tasks.clone() {
                self.rebuild_tasks(&snapshot, now);
            }
        }
    }
}

impl Panel {
    pub(super) fn task_rows_changed(&mut self, snapshot: &Snapshot) {
        self.rebuild_tasks(
            snapshot,
            #[cfg(target_os = "macos")]
            EpochMs::now(),
        );
    }

    fn rebuild_tasks(&mut self, snapshot: &Snapshot, #[cfg(target_os = "macos")] now: EpochMs) {
        #[cfg(target_os = "macos")]
        self.presentation.start(self.width, now);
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
                #[cfg(target_os = "macos")]
                let mut item = self.presentation.row(id, t);
                #[cfg(not(target_os = "macos"))]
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
        #[cfg(target_os = "macos")]
        {
            self.rows = rows::build(rows, self.presentation.compact);
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.rows = Rows::new(rows).expect("unique registry ids");
        }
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

impl Panel {
    pub(super) fn show_log(&mut self, previous: Option<&Snapshot>) {
        let Some(id) = &self.expanded else {
            self.log = None;
            return;
        };
        let Some(task) = self
            .tasks
            .as_ref()
            .and_then(|s| s.tasks.iter().find(|t| &t.id == id))
        else {
            self.expanded = None;
            self.log = None;
            return;
        };
        let text = task.output();
        let suffix = previous
            .and_then(|s| s.tasks.iter().find(|t| &t.id == id))
            .and_then(|old| text.strip_prefix(old.output()));
        if let (Some(log), Some(added)) = (&mut self.log, suffix) {
            if !added.is_empty() {
                log.push_styled(added, code_style());
            }
        } else {
            let mut log = TextBuffer::default();
            log.push_styled(text, code_style());
            self.log = Some(log);
        }
    }

    pub(super) fn changed(&mut self, snapshot: Arc<Snapshot>, cx: &mut Context<Action>) {
        self.task_rows_changed(&snapshot);
        self.listen(Some(snapshot.version), cx);
        let previous = self.tasks.replace(snapshot);
        self.show_log(previous.as_deref());
    }
}

impl Task {
    fn output(&self) -> &str {
        if !self.log.is_empty() {
            &self.log
        } else if self.running {
            "No output yet..."
        } else {
            "No output."
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
