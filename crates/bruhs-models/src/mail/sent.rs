//! Explicit Sent-lookup validation.
//! Never invoked automatically during restore/status polling.

use crate::connections::{ConnectionState, ServiceConnection, ServiceProvider};

use super::{
    MailDispatchState, MailSendRequest, MailSendStatus, MailSentReconcileRequest, MailboxesSnapshot,
};

pub const SENT_CONTEXT_CHANGED: &str = "The email context changed. Open the owning draft and check saved send status. Nothing was resent.";
pub const SENT_WRONG_ACCOUNT: &str =
    "Open the mail server and account that own this send before checking Sent. Nothing was resent.";
pub const SENT_RECONNECT: &str =
    "Reconnect the email account that owns this send, then check Sent again. Nothing was resent.";
pub const SENT_RATE_LIMITED: &str =
    "The provider is limiting requests. Wait before checking Sent again. Nothing was resent.";
pub const SENT_LOOKUP_FAILED: &str =
    "Sent could not be checked. Check saved send status or try Check Sent again. Nothing was resent.";
pub const SENT_NEWER_EDITS_LOCAL: &str = "Your newer edits remain on this device.";

/// Maps an HTTP status code (if any) from a Sent-lookup call to user-facing copy.
pub fn sent_lookup_error(status: Option<u16>) -> &'static str {
    match status {
        Some(401 | 403) => SENT_RECONNECT,
        Some(409) => SENT_WRONG_ACCOUNT,
        Some(429) => SENT_RATE_LIMITED,
        _ => SENT_LOOKUP_FAILED,
    }
}

/// Borrowed draft identity fields needed to capture a [`SentLookupTarget`].
pub struct SentDraftRef<'a> {
    pub origin: &'a str,
    pub host_id: &'a str,
    pub mailbox_id: &'a str,
    pub client_id: &'a str,
    pub provider: ServiceProvider,
    pub latest_send: Option<&'a MailSendStatus>,
    pub pending_send: Option<&'a MailSendRequest>,
}

/// Immutable identity bound to one explicit Check Sent lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentLookupTarget {
    pub origin: String,
    pub host: String,
    pub mailbox: String,
    pub client: String,
    pub provider: ServiceProvider,
    pub operation: String,
    pub draft: String,
    pub revision: i64,
    pub sequence: u64,
}

impl SentLookupTarget {
    /// Captures a lookup target only when `draft` has a coherent `Uncertain`
    /// send for Gmail or Outlook and any pending send agrees with it.
    pub fn capture(draft: SentDraftRef<'_>, sequence: u64) -> Option<Self> {
        let status = draft.latest_send?;
        if status.state != MailDispatchState::Uncertain
            || status.host_id != draft.host_id
            || status.mailbox_id != draft.mailbox_id
            || status.operation_id.is_empty()
            || status.draft_id.is_empty()
            || status.draft_revision <= 0
            || !matches!(
                draft.provider,
                ServiceProvider::Gmail | ServiceProvider::Outlook
            )
            || draft.pending_send.is_some_and(|pending| {
                pending.host_id != status.host_id
                    || pending.operation_id != status.operation_id
                    || pending.revision != status.draft_revision
            })
        {
            return None;
        }
        Some(Self {
            origin: draft.origin.to_owned(),
            host: draft.host_id.to_owned(),
            mailbox: draft.mailbox_id.to_owned(),
            client: draft.client_id.to_owned(),
            provider: draft.provider,
            operation: status.operation_id.clone(),
            draft: status.draft_id.clone(),
            revision: status.draft_revision,
            sequence,
        })
    }

    /// Whether `status` matches this target's exact reviewed identity and
    /// represents an allowed lookup outcome (`Accepted` or `Uncertain`).
    pub fn response_matches(&self, status: &MailSendStatus) -> bool {
        status.host_id == self.host
            && status.mailbox_id == self.mailbox
            && status.operation_id == self.operation
            && status.draft_id == self.draft
            && status.draft_revision == self.revision
            && matches!(
                status.state,
                MailDispatchState::Accepted | MailDispatchState::Uncertain
            )
    }

    /// Whether `snapshot` still belongs to the same host, mailbox, and provider.
    pub fn snapshot_matches(&self, snapshot: &MailboxesSnapshot) -> bool {
        snapshot.host_id == self.host
            && snapshot
                .mailboxes
                .iter()
                .any(|row| row.mailbox_id == self.mailbox && row.provider == self.provider)
    }

    /// Builds a reconcile request using the live connected account, rejecting
    /// host/mailbox drift or disconnected credentials.
    pub fn request(
        &self,
        snapshot: &MailboxesSnapshot,
        connection: ServiceConnection,
    ) -> Result<MailSentReconcileRequest, String> {
        if !self.snapshot_matches(snapshot) {
            return Err(SENT_WRONG_ACCOUNT.into());
        }
        if connection.provider != self.provider || connection.state != ConnectionState::Connected {
            return Err(SENT_RECONNECT.into());
        }
        // Another account of the same provider never reconciles this send.
        if connection
            .mailbox_id
            .as_ref()
            .is_some_and(|mailbox| mailbox != &self.mailbox)
        {
            return Err(SENT_WRONG_ACCOUNT.into());
        }
        let connection_id = connection
            .id
            .filter(|id| !id.is_empty())
            .ok_or(SENT_RECONNECT)?;
        Ok(MailSentReconcileRequest {
            host_id: self.host.clone(),
            connection_id,
        })
    }
}

#[cfg(test)]
mod tests;
