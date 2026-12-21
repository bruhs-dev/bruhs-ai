use super::*;

impl Composer {
    pub(super) fn files_change(
        &mut self,
        change: FileChange,
        service: &InboxService,
        cx: &mut Context<Action>,
    ) {
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        if !self.editable() || self.changed || self.pending.is_some() {
            return;
        }
        self.request(
            Operation::Files {
                client: draft.client.clone(),
                local: draft.local,
                reply: draft.reply.clone(),
                content: draft.content.clone(),
                change,
            },
            service,
            cx,
        );
    }
    pub(super) fn file_controls(&self, parts: &mut Vec<View<Action>>, narrow: bool) {
        let Some(file) = self.files.get(self.file) else {
            return;
        };
        parts.push(
            label(
                "mail-file-name",
                format!(
                    "{} of {} · {} · {} bytes",
                    self.file + 1,
                    self.files.len(),
                    file.name,
                    file.size
                ),
            )
            .height(24),
        );
        let mut buttons = Vec::new();
        if self.files.len() > 1 {
            buttons.push(
                button(
                    "mail-file-previous",
                    if narrow { "Previous" } else { "Previous file" },
                    action(Event::File(false)),
                )
                .enabled(self.file > 0 && self.pending.is_none()),
            );
            buttons.push(
                button(
                    "mail-file-next",
                    if narrow { "Next" } else { "Next file" },
                    action(Event::File(true)),
                )
                .enabled(self.file + 1 < self.files.len() && self.pending.is_none()),
            );
        }
        if self.editable() {
            buttons.push(
                button(
                    "mail-file-remove",
                    if narrow { "Remove" } else { "Remove file" },
                    action(Event::Remove(self.generation, file.id.clone())),
                )
                .enabled(self.pending.is_none() && !self.changed),
            );
        }
        if !buttons.is_empty() {
            parts.push(row(buttons).height(32));
        }
    }
}
