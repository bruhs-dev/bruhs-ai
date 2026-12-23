use super::{super::server_client::ServerError, InboxData, InboxRequest, ServerClient};
use bruhs_core::mail::device::{DeviceDraftScope, MailDeviceStore};
use bruhs_models::{
    connections::ServiceProvider,
    mail::{GmailSyncRequest, MailBrowseQuery},
};
use std::sync::Arc;

#[cfg(test)]
#[path = "browse/tests.rs"]
mod tests;

const OFFLINE: &str = "Can’t reach the mail server. Retry when it’s available.";

fn message(error: ServerError) -> &'static str {
    match error {
        ServerError::Status { code, .. } => match code.as_u16() {
            401 | 403 => {
                "Mail access denied. Check your account and server permissions, then retry."
            }
            404 => "This saved mail is no longer available. Refresh the mailbox.",
            409 => "The server or account changed. Refresh the accounts and try again.",
            429 => "Too many mail requests. Wait a moment and retry.",
            _ => "The mail server could not complete this request. Try again.",
        },
        ServerError::Transport { .. } | ServerError::Client(_) => OFFLINE,
        ServerError::Decode { .. } | ServerError::Invalid(_) => {
            "Couldn’t read the mail server’s reply. Refresh and retry."
        }
    }
}

pub(super) async fn execute(server: Option<&ServerClient>, request: InboxRequest) -> InboxData {
    let mut data = InboxData::default();
    let Some(client) = server else {
        data.error = Some(OFFLINE.into());
        return data;
    };
    let syncing = matches!(
        request,
        InboxRequest::ResolveMail { .. } | InboxRequest::SyncSaved { .. }
    );
    let result = match request {
        InboxRequest::MailCounts => client.mailboxes().await.map(|snapshot| {
            data.mailboxes = Some(Arc::new(snapshot));
        }),
        InboxRequest::Mailboxes => match client.mailboxes().await {
            Ok(snapshot) => {
                data.mailboxes = Some(Arc::new(snapshot));
                let (connections, schedules) =
                    tokio::join!(client.connections(), client.sync_schedule());
                data.mail = connections.ok();
                data.schedules = schedules.unwrap_or_default();
                Ok(())
            }
            Err(error) => Err(error),
        },
        InboxRequest::ResolveMail { provider, mailbox } => {
            if let Some(id) = mailbox {
                client
                    .mail_connection(provider, Some(&id))
                    .await
                    .map(|row| data.mail = Some(vec![row]))
            } else {
                client
                    .connections()
                    .await
                    .map(|rows| data.mail = Some(rows))
            }
        }
        InboxRequest::SyncSaved {
            host,
            provider,
            connection,
            mailbox,
            restart,
        } => {
            let request = GmailSyncRequest {
                host_id: host,
                connection_id: connection,
                mailbox_id: mailbox,
                restart,
            };
            client
                .sync_mail(provider, &request)
                .await
                .map(|page| data.synced = Some(page))
        }
        InboxRequest::SetAutomatic {
            host,
            provider,
            mailbox,
            automatic,
        } => automatic_check(client, &host, provider, &mailbox, automatic)
            .await
            .map(|saved| data.schedules = vec![saved]),
        InboxRequest::RemoveSaved { host, mailbox } => {
            #[cfg(not(test))]
            let path = crate::paths::desktop_state_file()
                .and_then(|p| Some(p.parent()?.join("mail-device/drafts.sqlite3")));
            #[cfg(test)]
            let path = None;
            return remove(client, host, mailbox, path).await;
        }
        InboxRequest::Browse {
            host,
            mailbox,
            query,
            filter,
            page,
        } => {
            let query = MailBrowseQuery {
                host_id: host,
                query,
                filter,
                page,
                expected_revision: None,
            };
            client
                .browse_mailbox(&mailbox, &query)
                .await
                .map(|p| data.page = Some(Arc::new(p)))
        }
        InboxRequest::Thread {
            host,
            mailbox,
            external,
        } => client
            .mail_thread(&host, &mailbox, &external)
            .await
            .inspect_err(|error| {
                data.removed_thread =
                    matches!(error, ServerError::Status {code, ..} if code.as_u16() == 404);
            })
            .map(|t| data.thread = Some(Arc::new(t))),
        _ => Err(ServerError::Invalid("Expected a saved mail request")),
    };
    data.error = result.err().map(|error| match error {
        ServerError::Status { code, .. } if syncing && matches!(code.as_u16(), 401 | 403) => {
            "Reconnect mail in Accounts and check mail access, then retry sync.".into()
        }
        other => message(other).into(),
    });
    data
}

async fn automatic_check(
    client: &ServerClient,
    host: &str,
    provider: ServiceProvider,
    mailbox: &str,
    enabled: bool,
) -> Result<bruhs_models::mail::MailSyncSchedule, ServerError> {
    let snapshot = client.mailboxes().await?;
    if snapshot.host_id != host
        || !snapshot
            .mailboxes
            .iter()
            .any(|m| m.mailbox_id == mailbox && m.provider == provider)
    {
        return Err(ServerError::Invalid("Mailbox changed"));
    }
    client.set_sync_schedule(mailbox, enabled).await
}

async fn remove(
    client: &ServerClient,
    host: String,
    mailbox: String,
    path: Option<std::path::PathBuf>,
) -> InboxData {
    let mut data = InboxData::default();
    match client.delete_mailbox(&host, &mailbox).await {
        Ok(()) => {
            data.removed = true;
            if let Some(path) = path {
                let scope = DeviceDraftScope {
                    origin: client.mail_compose_origin().into(),
                    host_id: host,
                    mailbox_id: mailbox,
                };
                let cleanup =
                    async { MailDeviceStore::open(path).await?.delete_scope(scope).await };
                if cleanup.await.is_err() {
                    data.error = Some("Saved mail was removed, but the drafts on this computer could not be removed.".into());
                }
            }
        }
        Err(ServerError::Status { code, .. }) if code.as_u16() == 409 => {
            data.error = Some("Check the selected server, disconnect this account and finish any pending send before removing saved mail.".into());
        }
        Err(error) => data.error = Some(message(error).into()),
    }
    data
}
