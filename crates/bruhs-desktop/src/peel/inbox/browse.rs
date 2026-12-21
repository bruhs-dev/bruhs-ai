use super::{super::server_client::ServerError, InboxData, InboxRequest, ServerClient};
use bruhs_models::mail::MailBrowseQuery;
use std::sync::Arc;

#[cfg(test)]
#[path = "browse/tests.rs"]
mod tests;

const OFFLINE: &str = "Can’t reach the mail server. Retry when it’s available.";

// Avoid surfacing response bodies, request URLs or private searches in errors.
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

pub(super) async fn read(server: Option<&ServerClient>, request: InboxRequest) -> InboxData {
    let mut data = InboxData::default();
    let Some(client) = server else {
        data.error = Some(OFFLINE.into());
        return data;
    };
    let result = match request {
        InboxRequest::Mailboxes => client
            .mailboxes()
            .await
            .map(|s| data.mailboxes = Some(Arc::new(s))),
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
                // Each server page is consistent even when the next sync
                // advances the revision since we loaded the mailbox list.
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
            .map(|t| data.thread = Some(Arc::new(t))),
        _ => Err(ServerError::Invalid("Expected a saved mail read")),
    };
    data.error = result.err().map(|error| message(error).into());
    data
}
