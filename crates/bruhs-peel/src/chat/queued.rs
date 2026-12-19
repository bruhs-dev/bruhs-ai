use super::{Action, Conversation, Live, Sidebar, Thread};
use bruhs_models::logic::{context_chip::ContextChip, follow_up::QueueEdit};
use peel::{button, list_box, row, Context, Item, Rows, View};
use std::{collections::HashMap, mem};

#[derive(Clone)]
pub(crate) enum Command {
    Edit(u64),
    Earlier,
    Later,
    Cancel,
    Remove,
}

#[derive(Default)]
pub(super) struct Panel {
    keys: HashMap<String, u64>,
    rows: Rows,
    edit: Option<QueueEdit>,
    prior_chips: Vec<ContextChip>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct SavedEdit {
    pub id: String,
    pub prior_draft: String,
    pub prior_chips: Vec<ContextChip>,
}

impl Conversation {
    pub(super) fn saved_edit(&self) -> Option<SavedEdit> {
        self.panel.edit.as_ref().map(|edit| SavedEdit {
            id: edit.id.clone(),
            prior_draft: edit.prior_draft.clone(),
            prior_chips: self.panel.prior_chips.clone(),
        })
    }

    pub(super) fn restore_rows(&mut self, id: &str, edit: Option<SavedEdit>, last: &mut u64) {
        for row in self.queue.for_thread(id) {
            *last += 1;
            self.panel.keys.insert(row.id, *last);
        }
        if let Some(edit) = edit {
            self.panel.prior_chips = edit.prior_chips;
            self.panel.edit = Some(QueueEdit {
                id: edit.id,
                prior_draft: edit.prior_draft,
            });
        }
        self.refresh_queue(id);
    }
    pub(super) fn editing(&self) -> bool {
        self.panel.edit.is_some()
    }

    pub(super) fn add_row(&mut self, thread_id: &str, id: String, key: u64) {
        self.panel.keys.insert(id, key);
        self.refresh_queue(thread_id);
    }

    fn refresh_queue(&mut self, thread_id: &str) {
        let prompts = self.queue.for_thread(thread_id);
        self.panel.rows = Rows::new(prompts.into_iter().map(|prompt| {
            Item::new(
                self.panel.keys[&prompt.id],
                prompt.text.replace(['\r', '\n'], " "),
            )
        }))
        .expect("unique prompt keys");
    }

    fn finish_edit(&mut self, thread: &mut Thread, removed: bool) {
        let Some(edit) = self.panel.edit.take() else {
            return;
        };
        let chips = mem::take(&mut self.panel.prior_chips);
        if !removed || !edit.prior_draft.is_empty() {
            thread.draft = edit.prior_draft;
            thread.chips = chips;
        }
    }

    pub(super) fn row_left(&mut self, thread_id: &str, thread: &mut Thread, id: &str) {
        self.panel.keys.remove(id);
        if self.panel.edit.as_ref().is_some_and(|edit| edit.id == id) {
            self.finish_edit(thread, true);
        }
        if self.queue.is_empty() {
            self.held = false;
        }
        self.refresh_queue(thread_id);
    }

    pub(super) fn save_edit(&mut self, thread_id: &str, thread: &mut Thread) {
        let Some(edit) = self.panel.edit.as_ref() else {
            return;
        };
        if self
            .queue
            .set_body(&edit.id, &thread.draft, thread.chips.clone())
        {
            self.finish_edit(thread, false);
            self.refresh_queue(thread_id);
        }
    }

    pub(super) fn edit_latest(&mut self, thread_id: &str, thread: &mut Thread) {
        if let Some(key) = self.panel.rows.items().last().map(|item| item.id) {
            self.edit_row(thread_id, thread, key);
        }
    }

    fn edit_row(&mut self, thread_id: &str, thread: &mut Thread, key: u64) {
        let Some(index) = self.panel.rows.position(key) else {
            return;
        };
        let Some(item) = self.queue.for_thread(thread_id).into_iter().nth(index) else {
            return;
        };
        if self
            .panel
            .edit
            .as_ref()
            .is_some_and(|edit| edit.id == item.id)
        {
            return;
        }
        self.finish_edit(thread, false);
        self.panel.edit = Some(QueueEdit {
            id: item.id,
            prior_draft: mem::replace(&mut thread.draft, item.text),
        });
        self.panel.prior_chips = mem::replace(&mut thread.chips, item.chips);
    }
}

impl Live {
    pub(crate) fn queue_controls(&self, key: u64, compact: bool, body: &mut Vec<View<Action>>) {
        let Some(state) = self.conversations.get(&key) else {
            return;
        };
        if state.queue.is_empty() {
            return;
        }
        let mut list = list_box(
            "queued",
            "Queued messages",
            state.panel.rows.clone(),
            |key| Action::Queue(Command::Edit(key)),
        );
        let height = if compact { 44 } else { 32 };
        let count = u16::try_from(state.queue.len().min(if compact { 2 } else { 3 }))
            .expect("at most three rows");
        let edit = state.panel.edit.as_ref();
        if let Some(edit) = edit {
            list = list.initial_selection(state.panel.keys[&edit.id]);
        }
        body.push(list.height(height * count + 6));
        if let Some(edit) = edit {
            body.push(
                row([
                    button("queue-earlier", "Earlier", Action::Queue(Command::Earlier))
                        .enabled(state.queue.can_nudge(&edit.id, true)),
                    button("queue-later", "Later", Action::Queue(Command::Later))
                        .enabled(state.queue.can_nudge(&edit.id, false)),
                    button("queue-cancel", "Cancel", Action::Queue(Command::Cancel)),
                    button("queue-remove", "Remove", Action::Queue(Command::Remove)),
                ])
                .height(height),
            );
        }
    }
}

impl Sidebar {
    pub(crate) fn queue_command(&mut self, command: Command, cx: &mut Context<Action>) {
        let Some(live) = &mut self.live else { return };
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        let Some(state) = live.conversations.get_mut(&thread.key) else {
            return;
        };
        match command {
            Command::Edit(key) => state.edit_row(&self.current, thread, key),
            Command::Cancel => state.finish_edit(thread, false),
            Command::Remove => {
                let Some(edit) = &state.panel.edit else {
                    return;
                };
                let id = edit.id.clone();
                state.queue.remove(&id);
                state.row_left(&self.current, thread, &id);
                if state.queue.is_empty() && state.running.is_none() {
                    self.refresh();
                }
            }
            Command::Earlier | Command::Later => {
                let Some(edit) = &state.panel.edit else {
                    return;
                };
                if state
                    .queue
                    .nudge(&edit.id, matches!(command, Command::Earlier))
                {
                    state.refresh_queue(&self.current);
                }
            }
        }
        cx.focus("draft");
    }
}
