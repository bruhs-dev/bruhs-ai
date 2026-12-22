use super::*;

impl Drop for Inbox {
    fn drop(&mut self) {
        let Some(flush) = self.service.as_ref().and_then(|s| s.flush.as_ref()) else {
            return;
        };
        for draft in self.retained.checkpoints() {
            flush(draft);
        }
        let Some(composer) = &self.composer else {
            return;
        };
        let Some(draft) = composer.draft.as_ref().filter(|d| !d.locked()) else {
            return;
        };
        let writing = match &composer.pending {
            Some(Operation::Save { content, .. }) => Some(content.clone()),
            None if composer.changed => None,
            _ => return,
        };
        flush(Checkpoint {
            scope: composer.scope.clone(),
            client: draft.client.clone(),
            local: draft.local,
            reply: draft.reply.clone(),
            content: draft.content.clone(),
            writing,
        });
    }
}

impl Draft {
    fn recovery(&self, scope: &Scope) -> Option<(Recovery, String)> {
        let status = self.latest.as_ref()?;
        if !self.pending
            || status.host_id != scope.host
            || status.mailbox_id != scope.mailbox
            || status.operation_id.is_empty()
            || status.draft_id.is_empty()
            || status.draft_revision <= 0
        {
            return None;
        }
        let kind = match status.state {
            MailDispatchState::Queued => Recovery::CancelSend,
            MailDispatchState::Uncertain => Recovery::CheckSent,
            _ => return None,
        };
        Some((kind, status.operation_id.clone()))
    }
}

impl Composer {
    pub(super) fn recover(
        &mut self,
        kind: Recovery,
        operation: String,
        service: &InboxService,
        cx: &mut Context<Action>,
    ) {
        let Some(draft) = &self.draft else { return };
        let Some(local) = draft.local else { return };
        let Some((expected, id)) = draft.recovery(&self.scope) else {
            return;
        };
        if kind == expected && operation == id {
            self.request(
                Operation::Recovery {
                    client: draft.client.clone(),
                    local,
                    operation,
                    kind,
                },
                service,
                cx,
            );
        }
    }

    pub(super) fn recovery_controls(&self, parts: &mut Vec<View<Action>>, draft: &Draft) {
        let Some((kind, id)) = draft.recovery(&self.scope) else {
            return;
        };
        let (key, title) = match kind {
            Recovery::CheckSent => ("mail-check-sent", "Check Sent"),
            Recovery::CancelSend => ("mail-cancel-send", "Cancel queued send"),
        };
        parts.push(
            button(key, title, action(Event::Recover(kind, id))).enabled(self.pending.is_none()),
        );
    }
}
