//! Per-mailbox automatic-check settings. The table is added without a schema
//! version bump, so a build that predates it still opens the cache.

use super::{identity::MailboxId, CacheError, CursorScope, MailCache};
use bruhs_models::connections::ServiceProvider;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};

/// A mailbox's row goes with it when the mailbox is deleted.
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS sync_schedule(mailbox TEXT PRIMARY KEY REFERENCES mailboxes(id) ON DELETE CASCADE, automatic INTEGER NOT NULL CHECK(automatic IN (0,1)))";

pub(super) fn ensure(tx: &Transaction<'_>) -> Result<(), CacheError> {
    tx.execute_batch(SCHEMA)?;
    Ok(())
}

impl MailCache {
    /// Whether automatic checks run for `mailbox`. True until turned off.
    pub(in crate::mail) fn automatic(&self, mailbox: &str) -> Result<bool, CacheError> {
        Ok(self
            .connection
            .query_row(
                "SELECT automatic FROM sync_schedule WHERE mailbox=?1",
                [mailbox],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(true))
    }

    pub(in crate::mail) fn set_automatic(
        &mut self,
        mailbox: &str,
        automatic: bool,
    ) -> Result<(), CacheError> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM mailboxes WHERE id=?1)",
            [mailbox],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(CacheError::UnknownMailbox);
        }
        tx.execute(
            "INSERT INTO sync_schedule(mailbox,automatic) VALUES(?1,?2) ON CONFLICT(mailbox) DO UPDATE SET automatic=excluded.automatic",
            params![mailbox, automatic],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// A saved cursor read by mailbox row id, without provider access.
    pub(in crate::mail) fn mailbox_cursor(
        &self,
        provider: ServiceProvider,
        mailbox: &str,
        scope: &CursorScope,
    ) -> Result<Option<String>, CacheError> {
        self.cursor(
            &MailboxId::from_cache_record(provider.id(), mailbox)?,
            scope,
        )
    }
}
