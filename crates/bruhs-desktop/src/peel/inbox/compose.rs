use super::{super::server_client::ServerError, InboxData, ServerClient};
use bruhs_core::mail::device::{DeviceDraft, DeviceDraftRecord, DeviceDraftScope, MailDeviceStore};
use bruhs_models::{
    connections::{ConnectionState, ServiceProvider},
    mail::*,
};
use bruhs_peel::chat::mail::{self, Operation};

#[cfg(test)]
#[path = "compose/tests.rs"]
mod tests;

const CHANGED: &str =
    "The draft, mailbox or server changed. Reopen the saved draft before continuing.";
const STORE: &str = "Couldn’t access drafts on this device. Keep the editor open and try again.";
const UNCONFIRMED: &str =
    "Sending could not be confirmed. Check send status. Nothing will be resent.";
#[path = "compose/files.rs"]
mod files;
#[path = "compose/recovery.rs"]
mod recovery;

fn failure(error: ServerError) -> String {
    match error {
        ServerError::Status { code, .. } => match code.as_u16() {
            401 | 403 => "Reconnect this email account before reviewing the draft.",
            404 => "The saved draft or send status is unavailable.",
            409 => CHANGED,
            413 => "The email exceeds the provider limit. Shorten the message and review again.",
            429 => "Too many email requests. Wait a moment before trying again.",
            _ => "The server could not complete the email request.",
        },
        _ => "Couldn’t reach the email server or verify its response.",
    }
    .to_owned()
}

#[path = "compose/closing.rs"]
mod closing;
pub(super) use closing::Store;

async fn run(client: &ServerClient, store: MailDeviceStore, request: mail::Request) -> InboxData {
    let mut worker = Worker {
        client,
        store,
        scope: DeviceDraftScope {
            origin: client.mail_compose_origin().into(),
            host_id: request.scope.host,
            mailbox_id: request.scope.mailbox,
        },
        provider: request.scope.provider,
        output: mail::Result::default(),
    };
    let error = worker.perform(request.operation).await.err();
    InboxData {
        compose: Some(Box::new(worker.output)),
        error,
        ..Default::default()
    }
}

struct Worker<'a> {
    client: &'a ServerClient,
    store: MailDeviceStore,
    scope: DeviceDraftScope,
    provider: ServiceProvider,
    output: mail::Result,
}

fn ongoing(state: MailDispatchState) -> bool {
    matches!(
        state,
        MailDispatchState::Dispatching | MailDispatchState::Queued | MailDispatchState::Uncertain
    )
}

fn visible_receipt(value: &DeviceDraft) -> Option<&MailSendStatus> {
    let status = value.latest_send.as_ref()?;
    if let Some(pending) = &value.pending_send {
        if pending.host_id != value.scope.host_id
            || status.host_id != value.scope.host_id
            || status.mailbox_id != value.scope.mailbox_id
            || status.operation_id != pending.operation_id
            || status.draft_revision != pending.revision
            || status.draft_id.is_empty()
        {
            return None;
        }
    }
    Some(status)
}

fn check_draft(value: &DeviceDraft) -> Result<(), String> {
    if !value
        .files
        .iter()
        .filter_map(|f| f.server.as_ref().map(|s| &s.id))
        .eq(value.content.attachments.iter())
    {
        return Err(CHANGED.into());
    }
    if value.latest_send.as_ref().is_some_and(|s| ongoing(s.state)) && value.pending_send.is_none()
    {
        return Err(
            "Another device is checking this send. Return to that device to check its status."
                .into(),
        );
    }
    Ok(())
}

impl Worker<'_> {
    async fn perform(&mut self, op: Operation) -> Result<(), String> {
        match op {
            Operation::List { page, revision } => self.list(page, revision).await,
            Operation::Open(id) => self.open(id).await,
            Operation::Save {
                client,
                local,
                reply,
                content,
            } => self.save(client, local, reply, content, None).await,
            Operation::Files {
                client,
                local,
                reply,
                content,
                change,
            } => self.save(client, local, reply, content, Some(change)).await,
            Operation::Recovery {
                client,
                local,
                operation,
                kind,
            } => {
                let record = self.current(&client, local).await?;
                self.recover(record, operation, kind).await
            }
            Operation::Review { client, local } => {
                let record = self.editable(&client, local).await?;
                self.review(record).await
            }
            Operation::Approve {
                client,
                local,
                revision,
                draft,
                connection,
                digest,
            } => {
                let record = self.editable(&client, local).await?;
                if revision != record.value.server_revision
                    || connection.is_empty()
                    || digest.is_empty()
                    || draft.is_empty()
                {
                    return Err(CHANGED.into());
                }
                let request = MailSendRequest {
                    host_id: self.scope.host_id.clone(),
                    connection_id: connection,
                    operation_id: bruhs_models::Uuid::new_v4().to_string(),
                    revision,
                    digest,
                };
                self.approve(record, request, draft).await
            }
            Operation::Status { client, local } => {
                let record = self.current(&client, local).await?;
                self.status(record, None, None).await
            }
        }
    }

    async fn list(&mut self, page: u64, revision: Option<i64>) -> Result<(), String> {
        let local = self
            .store
            .list(self.scope.clone(), page)
            .await
            .map_err(|e| e.to_string())?;
        let mut list = mail::Listing {
            page,
            revision,
            more: local.len() == 50,
            rows: local
                .into_iter()
                .map(|row| mail::PageRow {
                    client: row.client_id,
                    subject: row.subject,
                    recipients: row.recipients,
                    pending: row.pending,
                    device: true,
                })
                .collect(),
        };
        let server = self
            .client
            .mail_drafts(&self.scope.host_id, &self.scope.mailbox_id, page, revision)
            .await
            .map_err(failure);
        let result = match server {
            Ok(remote)
                if remote.host_id == self.scope.host_id
                    && remote.mailbox_id == self.scope.mailbox_id
                    && remote.page == page
                    && revision.is_none_or(|rev| rev == remote.revision) =>
            {
                list.revision = Some(remote.revision);
                list.more |= page
                    .saturating_mul(50)
                    .saturating_add(remote.rows.len() as u64)
                    < remote.total_matches;
                for row in remote.rows {
                    if !list.rows.iter().any(|r| r.client == row.client_id) {
                        list.rows.push(mail::PageRow {
                            client: row.client_id,
                            subject: row.subject,
                            recipients: row.recipients,
                            pending: row.pending_send.is_some_and(ongoing),
                            device: false,
                        });
                    }
                }
                Ok(())
            }
            Err(error) => Err(error),
            _ => Err(CHANGED.into()),
        };
        self.output.drafts = Some(list);
        result
    }

    fn show(&mut self, record: &DeviceDraftRecord) {
        let v = &record.value;
        self.output.files = v
            .files
            .iter()
            .map(|file| mail::Attachment {
                uploaded: file.server.is_some(),
                id: file.id.clone(),
                name: file.file_name.clone(),
                size: file.size_bytes,
            })
            .collect();
        self.output.draft = Some(mail::Draft {
            client: v.client_id.clone(),
            local: Some(record.revision),
            revision: v.server_revision,
            reply: v.reply.clone(),
            content: v.content.clone(),
            dirty: v.dirty
                || !v.pending_remove.is_empty()
                || v.files.iter().any(|file| file.server.is_none()),
            pending: v.pending_send.is_some(),
            consumed: v.consumed(),
            latest: visible_receipt(v).cloned(),
        });
    }

    async fn persist(
        &mut self,
        mut value: DeviceDraft,
        expected: Option<i64>,
    ) -> Result<DeviceDraftRecord, String> {
        value.updated_at_ms = bruhs_models::EpochMs::now().as_millis();
        let record = self
            .store
            .save(value, expected, vec![])
            .await
            .map_err(|e| e.to_string())?;
        self.show(&record);
        Ok(record)
    }

    async fn load(&self, id: &str) -> Result<Option<DeviceDraftRecord>, String> {
        let record = self
            .store
            .load(self.scope.clone(), id.into())
            .await
            .map_err(|e| e.to_string())?;
        if let Some(r) = &record {
            if r.value.provider != self.provider
                || r.value.client_id != id
                || r.value.scope != self.scope
            {
                return Err(CHANGED.into());
            }
            check_draft(&r.value)?;
        }
        Ok(record)
    }

    async fn current(&self, id: &str, local: i64) -> Result<DeviceDraftRecord, String> {
        self.load(id)
            .await?
            .filter(|r| r.revision == local)
            .ok_or_else(|| CHANGED.into())
    }

    async fn editable(&self, id: &str, local: i64) -> Result<DeviceDraftRecord, String> {
        let record = self.current(id, local).await?;
        let v = &record.value;
        if v.pending_send.is_some()
            || v.consumed()
            || v.dirty
            || !v.pending_remove.is_empty()
            || v.files.iter().any(|file| file.server.is_none())
            || v.server_revision <= 0
        {
            return Err(CHANGED.into());
        }
        v.content.validate_send().map_err(|e| e.to_string())?;
        Ok(record)
    }

    fn matches(&self, remote: &MailComposeDraft, id: &str) -> bool {
        remote.host_id == self.scope.host_id
            && remote.mailbox_id == self.scope.mailbox_id
            && remote.client_id == id
            && remote.revision > 0
    }

    async fn open(&mut self, id: String) -> Result<(), String> {
        let local = self.load(&id).await?;
        if let Some(record) = &local {
            if record.value.pending_send.is_some() {
                self.show(record);
                if visible_receipt(&record.value)
                    .is_none_or(|s| s.state == MailDispatchState::Dispatching)
                {
                    return self.status(record.clone(), None, None).await;
                }
                return Ok(());
            }
            if record.value.dirty || !record.value.pending_remove.is_empty() {
                self.show(record);
                return Ok(());
            }
        }
        let remote = match self
            .client
            .mail_draft(&self.scope.host_id, &self.scope.mailbox_id, &id)
            .await
        {
            Ok(remote) if self.matches(&remote, &id) => remote,
            Ok(_) => return Err(CHANGED.into()),
            Err(error) => {
                if let Some(record) = &local {
                    self.show(record);
                }
                return Err(failure(error));
            }
        };
        if local.as_ref().is_some_and(|r| {
            remote.reply != r.value.reply || remote.revision < r.value.server_revision
        }) {
            return Err(CHANGED.into());
        }
        let value = match &local {
            Some(record) => record.value.refresh_from_server(remote),
            None => DeviceDraft::from_server(self.scope.clone(), self.provider, remote),
        }
        .map_err(|e| e.to_string())?;
        check_draft(&value)?;
        self.persist(value, local.map(|r| r.revision)).await?;
        Ok(())
    }

    async fn save(
        &mut self,
        id: String,
        local: Option<i64>,
        reply: Option<MailReplyTarget>,
        content: MailComposeContent,
        change: Option<mail::FileChange>,
    ) -> Result<(), String> {
        let mut value = if let Some(revision) = local {
            let old = self.current(&id, revision).await?.value;
            if old.reply != reply || old.consumed() || old.pending_send.is_some() {
                return Err(CHANGED.into());
            }
            old
        } else {
            let mut value = DeviceDraft::new(
                self.scope.clone(),
                self.provider,
                reply,
                MailComposeContent::default(),
            );
            value.client_id = id;
            value
        };
        value.content = content;
        value.dirty = true;
        check_draft(&value)?;
        let mut record = match change {
            Some(change) => self.store_files(value, local, change).await?,
            None => self.persist(value, local).await?,
        };
        let mailbox = self.scope.mailbox_id.clone();
        let host = self.scope.host_id.clone();
        if record.value.server_revision == 0 {
            let v = &record.value;
            let created = self
                .client
                .mail_draft_create(
                    &mailbox,
                    &MailDraftCreate {
                        host_id: host.clone(),
                        client_id: v.client_id.clone(),
                        reply: v.reply.clone(),
                    },
                )
                .await
                .map_err(failure)?;
            if !self.matches(&created, &v.client_id)
                || created.reply != v.reply
                || created.latest_send.is_some()
                || created.revision != 1
                || !created.content.attachments.is_empty()
                || !created.content.body.is_empty()
                || !created.content.bcc.is_empty()
                || !created.content.cc.is_empty()
                || (v.reply.is_none() && created.content != MailComposeContent::default())
            {
                return Err(CHANGED.into());
            }
            record.value.server_revision = created.revision;
            record = self.persist(record.value, Some(record.revision)).await?;
        }
        record = self.upload(record).await?;
        let v = &record.value;
        let saved = match self
            .client
            .mail_draft_save(
                &mailbox,
                &v.client_id,
                &MailDraftSave {
                    host_id: host.clone(),
                    expected_revision: v.server_revision,
                    content: v.content.clone(),
                },
            )
            .await
        {
            Ok(remote) => remote,
            Err(error) => self
                .client
                .mail_draft(&host, &mailbox, &v.client_id)
                .await
                .map_err(|_| failure(error))?,
        };
        if !self.matches(&saved, &v.client_id)
            || saved.reply != v.reply
            || saved.content != v.content
            || saved.revision < v.server_revision
        {
            return Err(CHANGED.into());
        }
        record.value.latest_send = saved.latest_send;
        record.value.server_revision = saved.revision;
        record.value.dirty = false;
        check_draft(&record.value)?;
        let saved = self.persist(record.value, Some(record.revision)).await?;
        self.cleanup(saved).await
    }

    async fn review(&mut self, mut record: DeviceDraftRecord) -> Result<(), String> {
        let v = &record.value;
        let account = self
            .client
            .mail_connection(self.provider, Some(&self.scope.mailbox_id))
            .await
            .map_err(failure)?;
        let id = account
            .id
            .filter(|id| {
                !id.is_empty()
                    && account.state == ConnectionState::Connected
                    && account.provider == self.provider
                    && account.mailbox_id.as_ref() == Some(&self.scope.mailbox_id)
            })
            .ok_or_else(|| {
                "Reconnect the owning email account before reviewing this draft.".to_string()
            })?;
        let review = self
            .client
            .mail_draft_review(
                &self.scope.mailbox_id,
                &v.client_id,
                &MailReviewRequest {
                    host_id: self.scope.host_id.clone(),
                    connection_id: id.clone(),
                    expected_revision: v.server_revision,
                },
            )
            .await
            .map_err(failure)?;
        if review.host_id != self.scope.host_id
            || review.mailbox_id != self.scope.mailbox_id
            || review.connection_id != id
            || review.client_id != v.client_id
            || review.revision < v.server_revision
            || review.content != v.content
            || review.recipients != v.content.validate_send().map_err(|e| e.to_string())?
            || !v
                .files
                .iter()
                .filter_map(|f| f.server.as_ref())
                .eq(review.files.iter())
            || review.digest.is_empty()
            || review.draft_id.is_empty()
            || review.from.address.is_empty()
        {
            return Err(CHANGED.into());
        }
        record.value.server_revision = review.revision;
        self.persist(record.value, Some(record.revision)).await?;
        self.output.review = Some(review);
        Ok(())
    }

    async fn approve(
        &mut self,
        mut record: DeviceDraftRecord,
        request: MailSendRequest,
        draft: String,
    ) -> Result<(), String> {
        record.value.pending_send = Some(request.clone());
        let saved = self.persist(record.value, Some(record.revision)).await?;
        let reply = self
            .client
            .mail_draft_send(&self.scope.mailbox_id, &saved.value.client_id, &request)
            .await
            .ok();
        self.status(saved, reply, Some(draft)).await
    }

    async fn status(
        &mut self,
        mut record: DeviceDraftRecord,
        reply: Option<MailSendStatus>,
        draft: Option<String>,
    ) -> Result<(), String> {
        let pending = record
            .value
            .pending_send
            .as_ref()
            .ok_or_else(|| CHANGED.to_owned())?;
        if pending.host_id != self.scope.host_id
            || pending.operation_id.is_empty()
            || pending.revision <= 0
            || pending.revision > record.value.server_revision
        {
            return Err(CHANGED.into());
        }
        let status = match reply {
            Some(status) => status,
            None => self
                .client
                .mail_send_status(
                    &self.scope.host_id,
                    &self.scope.mailbox_id,
                    &pending.operation_id,
                )
                .await
                .map_err(|_| UNCONFIRMED.to_owned())?,
        };
        if status.host_id != self.scope.host_id
            || status.mailbox_id != self.scope.mailbox_id
            || status.operation_id != pending.operation_id
            || status.draft_revision != pending.revision
            || status.draft_id.is_empty()
            || draft.is_some_and(|id| id != status.draft_id)
            || record.value.latest_send.as_ref().is_some_and(|previous| {
                previous.draft_id != status.draft_id
                    || (previous.operation_id == status.operation_id
                        && previous.state == MailDispatchState::Accepted
                        && status.state != MailDispatchState::Accepted)
            })
        {
            return Err(UNCONFIRMED.into());
        }
        if !ongoing(status.state) {
            record.value.pending_send = None;
        }
        let error = status.problem.as_ref().map(ToString::to_string);
        record.value.latest_send = Some(status);
        self.persist(record.value, Some(record.revision)).await?;
        if let Some(error) = error {
            return Err(error);
        }
        Ok(())
    }
}
