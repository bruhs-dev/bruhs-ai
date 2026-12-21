use super::*;

fn lookup(error: ServerError) -> String {
    sent_lookup_error(match error {
        ServerError::Status { code, .. } => Some(code.as_u16()),
        _ => None,
    })
    .into()
}

fn target(record: &DeviceDraftRecord) -> Option<SentLookupTarget> {
    let v = &record.value;
    SentLookupTarget::capture(
        SentDraftRef {
            origin: &v.scope.origin,
            host_id: &v.scope.host_id,
            mailbox_id: &v.scope.mailbox_id,
            client_id: &v.client_id,
            provider: v.provider,
            latest_send: v.latest_send.as_ref(),
            pending_send: v.pending_send.as_ref(),
        },
        u64::try_from(record.revision).ok()?,
    )
}

impl Worker<'_> {
    pub(super) async fn recover(
        &mut self,
        record: DeviceDraftRecord,
        operation: String,
        kind: mail::Recovery,
    ) -> Result<(), String> {
        let v = &record.value;
        let pending = v.pending_send.as_ref().ok_or(CHANGED)?;
        let latest = v.latest_send.as_ref().ok_or(CHANGED)?;
        if operation.is_empty()
            || pending.operation_id != operation
            || pending.host_id != self.scope.host_id
            || latest.operation_id != operation
            || latest.host_id != self.scope.host_id
            || latest.mailbox_id != self.scope.mailbox_id
            || latest.draft_revision != pending.revision
            || latest.draft_id.is_empty()
        {
            return Err(CHANGED.into());
        }
        let id = latest.draft_id.clone();
        let response = match kind {
            mail::Recovery::CancelSend if latest.state == MailDispatchState::Queued => self
                .client
                .mail_send_cancel(&self.scope.host_id, &self.scope.mailbox_id, &operation)
                .await
                .map_err(failure)?,
            mail::Recovery::CancelSend => return Err(CHANGED.into()),
            mail::Recovery::CheckSent => {
                let scope = target(&record).ok_or(SENT_CONTEXT_CHANGED)?;
                let snapshot = self.client.mailboxes().await.map_err(lookup)?;
                if !scope.snapshot_matches(&snapshot) {
                    return Err(SENT_WRONG_ACCOUNT.into());
                }
                let connection = self
                    .client
                    .mail_connection(scope.provider, Some(&scope.mailbox))
                    .await
                    .map_err(lookup)?;
                let request = scope.request(&snapshot, connection)?;
                let current = self.current(&scope.client, record.revision).await?;
                if target(&current).as_ref() != Some(&scope) {
                    return Err(SENT_CONTEXT_CHANGED.into());
                }
                let response = self
                    .client
                    .mail_send_reconcile(&scope.mailbox, &scope.operation, &request)
                    .await
                    .map_err(lookup)?;
                if !scope.response_matches(&response) {
                    return Err(SENT_CONTEXT_CHANGED.into());
                }
                if response.state == MailDispatchState::Uncertain {
                    return Err("No matching Sent copy was verified. Sending remains unconfirmed. Nothing was resent.".into());
                }
                response
            }
        };
        self.status(record, Some(response), Some(id)).await
    }
}
