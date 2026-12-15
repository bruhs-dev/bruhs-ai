//! Join overlapping checks before they queue for the broker's exclusive account
//! lease. Every caller still obtains its own lease before it can use a result.

use super::{
    gmail::{GmailClient, GmailError},
    outlook::{OutlookClient, OutlookError},
    CacheError, MailAuthorizationRef, MailError, MailRuntime, MailSession,
};
use crate::connections::Connections;
use bruhs_models::{
    connections::ServiceProvider,
    mail::{GmailSyncRequest as SyncRequest, MailSyncResult},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
};
use tokio::sync::OnceCell;

pub enum SyncClient<'a> {
    Gmail(&'a GmailClient),
    Outlook(&'a OutlookClient),
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Mail(#[from] MailError),
    #[error(transparent)]
    Gmail(#[from] GmailError),
    #[error(transparent)]
    Outlook(#[from] OutlookError),
    #[error("The connected {0} account differs from this cached mailbox. Select the connected account before syncing.")]
    WrongMailbox(&'static str),
}

#[derive(Debug, serde::Serialize)]
pub struct SyncProgress {
    pub revision: i64,
    pub threads_updated: usize,
    pub full_scan_complete: bool,
    pub caught_up: bool,
}

type Outcome = Result<MailSyncResult, Arc<SyncError>>;
type Page = OnceCell<(MailAuthorizationRef, Outcome)>;

#[derive(Default)]
pub(super) struct PendingPages(Mutex<HashMap<(ServiceProvider, String), Weak<Page>>>);

impl PendingPages {
    fn join(&self, provider: ServiceProvider, connection: &str) -> Arc<Page> {
        let mut pages = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Only overlapping callers own results. A later check always starts
        // fresh, even while an earlier waiter is still obtaining its lease.
        pages.retain(|_, page| page.strong_count() != 0);
        let slot = pages.entry((provider, connection.to_owned())).or_default();
        if let Some(page) = slot.upgrade().filter(|page| !page.initialized()) {
            return page;
        }
        let page = Arc::new(Page::new());
        *slot = Arc::downgrade(&page);
        drop(pages);
        page
    }
}

impl MailRuntime {
    /// Check one page for the Inbox or a routine. Explicit recovery takes the
    /// same account lease but never joins or supplies an ordinary check.
    pub async fn sync_page(
        &self,
        connections: &Connections,
        client: SyncClient<'_>,
        request: &SyncRequest,
    ) -> Outcome {
        if request.host_id != self.host().as_str() {
            return Err(Arc::new(SyncError::Mail(CacheError::HostChanged.into())));
        }
        let provider = match client {
            SyncClient::Gmail(_) => ServiceProvider::Gmail,
            SyncClient::Outlook(_) => ServiceProvider::Outlook,
        };
        let page =
            (!request.restart).then(|| self.pending_pages.join(provider, &request.connection_id));
        let session = self
            .session(connections, provider, &request.connection_id)
            .await
            .map_err(SyncError::Mail)?;
        let auth = session.authorization();
        if request
            .mailbox_id
            .as_deref()
            .is_some_and(|id| id != auth.mailbox().as_str())
        {
            return Err(Arc::new(SyncError::WrongMailbox(provider.name())));
        }
        let Some(page) = page else {
            return client.fetch(&session, true).await;
        };
        // Cancellation drops the session and leaves an unfinished cell open
        // for the next authorized waiter. Provider errors finish the cell.
        let (source, result) = page
            .get_or_init(|| async { (auth.clone(), client.fetch(&session, false).await) })
            .await;
        if source != auth {
            return Err(Arc::new(SyncError::Mail(
                CacheError::AuthorizationChanged.into(),
            )));
        }
        drop(session);
        result.clone()
    }
}

impl SyncClient<'_> {
    async fn fetch(self, session: &MailSession, restart: bool) -> Outcome {
        let progress = match self {
            Self::Gmail(client) => if restart {
                client.restart_sync_page(session).await
            } else {
                client.sync_page(session).await
            }
            .map_err(SyncError::Gmail),
            Self::Outlook(client) => if restart {
                client.restart_sync_page(session).await
            } else {
                client.sync_page(session).await
            }
            .map_err(SyncError::Outlook),
        };
        if matches!(
            progress,
            Err(SyncError::Gmail(GmailError::SignIn) | SyncError::Outlook(OutlookError::SignIn))
        ) {
            session.mark_needs_sign_in().await;
        }
        let progress = progress?;
        Ok(MailSyncResult {
            host_id: session.runtime.host().as_str().into(),
            mailbox_id: session.authorization().mailbox().as_str().into(),
            revision: progress.revision,
            threads_updated: progress.threads_updated,
            full_scan_complete: progress.full_scan_complete,
            caught_up: progress.caught_up,
        })
    }
}
