use super::*;
use std::sync::{Arc, Weak};

#[derive(Default)]
pub(in crate::inbox) struct Store {
    active: tokio::sync::Mutex<Weak<MailDeviceStore>>,
}

impl Store {
    async fn open(&self) -> Result<Arc<MailDeviceStore>, String> {
        let mut active = self.active.lock().await;
        if let Some(store) = active.upgrade() {
            return Ok(store);
        }
        #[cfg(not(test))]
        let path = crate::paths::desktop_state_file()
            .and_then(|p| Some(p.parent()?.join("mail-device/drafts.sqlite3")));
        #[cfg(test)]
        let path: Option<std::path::PathBuf> = None;
        let store = Arc::new(
            MailDeviceStore::open(path.ok_or(STORE)?)
                .await
                .map_err(|e| e.to_string())?,
        );
        *active = Arc::downgrade(&store);
        drop(active);
        Ok(store)
    }

    pub(in crate::inbox) async fn execute(
        &self,
        client: Option<&ServerClient>,
        request: mail::Request,
    ) -> InboxData {
        let Some(client) = client else {
            return InboxData {
                error: Some(STORE.into()),
                ..Default::default()
            };
        };
        match self.open().await {
            Ok(store) => run(client, (*store).clone(), request).await,
            Err(error) => InboxData {
                error: Some(error),
                ..Default::default()
            },
        }
    }

    pub(in crate::inbox) fn flush(&self, origin: String, checkpoint: mail::Checkpoint) {
        let result = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .build()
                        .map_err(|_| STORE.to_string())?;
                    runtime.block_on(async {
                        let store = self.open().await?;
                        save_latest(&store, origin, checkpoint).await
                    })
                })
                .join()
        });
        if !matches!(result, Ok(Ok(()))) {
            eprintln!("Could not save the latest email draft before closing.");
        }
    }
}

fn same_text(a: &MailComposeContent, b: &MailComposeContent) -> bool {
    a.to == b.to && a.cc == b.cc && a.bcc == b.bcc && a.subject == b.subject && a.body == b.body
}

pub(super) async fn save_latest(
    store: &MailDeviceStore,
    origin: String,
    checkpoint: mail::Checkpoint,
) -> Result<(), String> {
    use bruhs_core::mail::device::DeviceDraftError;
    let scope = DeviceDraftScope {
        origin,
        host_id: checkpoint.scope.host,
        mailbox_id: checkpoint.scope.mailbox,
    };
    for _ in 0..4 {
        let record = store
            .load(scope.clone(), checkpoint.client.clone())
            .await
            .map_err(|e| e.to_string())?;
        let local = record.as_ref().map(|r| r.revision);
        let mut value = match record {
            Some(r) => {
                let v = r.value;
                if v.scope != scope
                    || v.client_id != checkpoint.client
                    || v.provider != checkpoint.scope.provider
                    || v.reply != checkpoint.reply
                    || v.pending_send.is_some()
                    || v.consumed()
                    || v.latest_send.as_ref().is_some_and(|s| ongoing(s.state))
                {
                    return Err(CHANGED.into());
                }
                if same_text(&v.content, &checkpoint.content) {
                    return Ok(());
                }
                if local != checkpoint.local
                    && !checkpoint
                        .writing
                        .as_ref()
                        .is_some_and(|writing| same_text(writing, &v.content))
                {
                    return Err(CHANGED.into());
                }
                v
            }
            None if checkpoint.local.is_none() => {
                let mut value = DeviceDraft::new(
                    scope.clone(),
                    checkpoint.scope.provider,
                    checkpoint.reply.clone(),
                    MailComposeContent::default(),
                );
                value.client_id.clone_from(&checkpoint.client);
                value
            }
            None => return Err(CHANGED.into()),
        };
        value.content = MailComposeContent {
            attachments: value.content.attachments,
            ..checkpoint.content.clone()
        };
        value.dirty = true;
        value.updated_at_ms = bruhs_models::EpochMs::now().as_millis();
        match store.save(value, local, vec![]).await {
            Ok(_) => return Ok(()),
            Err(DeviceDraftError::Conflict) => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(CHANGED.into())
}
