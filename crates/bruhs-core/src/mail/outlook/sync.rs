use super::{
    wire, MailSession, MailboxContext, OutlookClient, OutlookError, SyncProgress, CONCURRENCY,
    MAX_BYTES,
};
use crate::mail::{CursorScope, SyncBatch, ThreadWrite};
use bruhs_models::mail::MailScanState;
use futures_util::{stream, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A pass checks the Inbox again after this many pages of its own, so new
/// mail waits about 30 s at most while a long pass runs.
pub(crate) const INBOX_RECHECK_PAGES: u32 = 15;
/// A pass ends at most this many pages after its last Inbox check: before
/// its last folder it checks the Inbox again if this many pages have passed.
/// The wait between passes is then the longest gap between Inbox checks.
pub(crate) const INBOX_TAIL_PAGES: u32 = 6;

#[derive(Default)]
struct PageStatus {
    full_scan_complete: bool,
    caught_up: bool,
}

/// One folder's delta page, its cursor already advanced.
struct DeltaPage {
    upserts: Vec<ThreadWrite>,
    /// The folder has no further pages this pass.
    complete: bool,
    /// The page can't be applied as changes; an account-wide scan follows.
    needs_scan: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct FolderCursor {
    id: String,
    cursor: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct FolderListing {
    parent: Option<String>,
    next: Option<String>,
    seen: BTreeSet<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
enum Phase {
    Discover {
        pending: Vec<FolderListing>,
        discovered: BTreeSet<String>,
        require_full: bool,
        /// This pass already took the Inbox's delta page, so the delta pages
        /// after discovery start past it. Older checkpoints lack it and check
        /// the Inbox on their next page.
        #[serde(default)]
        inbox_checked: bool,
    },
    Anchor {
        index: usize,
        seen: BTreeSet<String>,
    },
    Full {
        run_id: String,
        next: Option<String>,
        seen: BTreeSet<String>,
    },
    Delta {
        index: usize,
        seen: BTreeSet<String>,
    },
}

#[derive(Clone, Serialize, Deserialize)]
struct Checkpoint {
    generation: String,
    context: MailboxContext,
    folders: Vec<FolderCursor>,
    state: Phase,
    /// An account-wide full pass has finished. Older checkpoints lack it;
    /// `scanned()` reads their phase instead.
    #[serde(default)]
    scanned: bool,
    /// Discovery and delta pages since the Inbox's last delta page.
    #[serde(default)]
    inbox_pages: u32,
    /// The pages of an Inbox check that reported more pages, so a provider
    /// that links back to one is refused. The pass resumes once the Inbox
    /// is caught up.
    #[serde(default)]
    inbox_seen: BTreeSet<String>,
}

impl Checkpoint {
    fn discovery(&mut self, require_full: bool) {
        self.state = Phase::Discover {
            pending: vec![FolderListing {
                parent: None,
                next: None,
                seen: BTreeSet::new(),
            }],
            discovered: BTreeSet::new(),
            require_full,
            inbox_checked: false,
        };
    }

    fn full(&mut self) {
        self.state = Phase::Full {
            run_id: bruhs_models::Uuid::new_v4().to_string(),
            next: None,
            seen: BTreeSet::new(),
        };
    }

    /// Whether an account-wide full pass has finished. Checkpoints saved
    /// before the flag existed show it by their phase: only a finished pass
    /// reaches delta checks or a rediscovery that doesn't require one.
    fn scanned(&self) -> bool {
        self.scanned
            || matches!(
                self.state,
                Phase::Delta { .. }
                    | Phase::Discover {
                        require_full: false,
                        ..
                    }
            )
    }

    /// The Inbox's index when the next page should be its delta page instead
    /// of the phase's own page: at a pass's start, every
    /// `INBOX_RECHECK_PAGES` pages and before the pass's last folder. A check
    /// that reports more pages changes none of these, so its next page comes
    /// next. Never in a first scan, which has no Inbox cursor, nor while
    /// anchoring or scanning the account.
    fn inbox_due(&self) -> Option<usize> {
        let inbox = self
            .folders
            .iter()
            .position(|folder| folder.id == self.context.inbox && folder.cursor.is_some())?;
        let pages = self.inbox_pages;
        let due = match &self.state {
            Phase::Anchor { .. } | Phase::Full { .. } => return None,
            // The phase's own next page is the Inbox's.
            Phase::Delta { index, .. } if *index == inbox => return None,
            Phase::Discover { inbox_checked, .. } => !inbox_checked,
            Phase::Delta { index, seen } => {
                *index + 1 == self.folders.len() && seen.is_empty() && pages >= INBOX_TAIL_PAGES
            }
        };
        (due || pages >= INBOX_RECHECK_PAGES).then_some(inbox)
    }

    fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        !self.generation.is_empty()
            && !self.context.account.is_empty()
            && !self.context.inbox.is_empty()
            && !self.context.sent.is_empty()
            && self.folders.iter().all(|folder| {
                !folder.id.is_empty()
                    && ids.insert(&folder.id)
                    && folder.cursor.as_ref().is_none_or(|value| !value.is_empty())
            })
            && match &self.state {
                Phase::Discover { pending, .. } => {
                    !pending.is_empty()
                        && pending
                            .iter()
                            .all(|listing| listing.parent.as_ref().is_none_or(|id| !id.is_empty()))
                }
                Phase::Full { run_id, .. } => !run_id.is_empty(),
                Phase::Anchor { index, .. } | Phase::Delta { index, .. } => {
                    *index < self.folders.len()
                }
            }
    }
}

/// How far a mailbox's first scan has got, from its saved Outlook cursor.
pub(crate) fn scan_state(cursor: Option<&str>) -> MailScanState {
    let Some(cursor) = cursor else {
        return MailScanState::NotStarted;
    };
    match serde_json::from_str::<Checkpoint>(cursor) {
        Ok(checkpoint) if checkpoint.valid() && !checkpoint.scanned() => MailScanState::Scanning,
        // An unreadable cursor counts as complete, so the next check reports
        // InvalidCheckpoint instead of the mailbox pausing silently.
        _ => MailScanState::Complete,
    }
}

fn scope() -> CursorScope {
    CursorScope::OutlookMailbox
}

impl OutlookClient {
    /// A fresh discovery. `scanned` carries a finished first scan through a
    /// restart, so only clearing the cursor makes it a first scan again.
    async fn begin(
        &self,
        session: &MailSession,
        scanned: bool,
    ) -> Result<Checkpoint, OutlookError> {
        let context = self.context(session).await?;
        let mut checkpoint = Checkpoint {
            generation: session.authorization().connection_id().into(),
            context,
            folders: vec![],
            state: Phase::Discover {
                pending: vec![],
                discovered: BTreeSet::new(),
                require_full: true,
                inbox_checked: false,
            },
            scanned,
            inbox_pages: 0,
            inbox_seen: BTreeSet::new(),
        };
        checkpoint.discovery(true);
        Ok(checkpoint)
    }

    pub async fn sync_page(&self, session: &MailSession) -> Result<SyncProgress, OutlookError> {
        if session.authorization().mailbox().provider()
            != bruhs_models::connections::ServiceProvider::Outlook
        {
            return Err(OutlookError::WrongProvider);
        }
        let (revision, saved) = session.sync_checkpoint(scope()).await?;
        let mut checkpoint = saved
            .as_deref()
            .map(serde_json::from_str::<Checkpoint>)
            .transpose()
            .map_err(|_| OutlookError::InvalidCheckpoint)?;
        if checkpoint
            .as_ref()
            .is_some_and(|checkpoint| !checkpoint.valid())
        {
            return Err(OutlookError::InvalidCheckpoint);
        }
        // Record an older checkpoint's finished scan before its phase moves on.
        if let Some(checkpoint) = &mut checkpoint {
            checkpoint.scanned = checkpoint.scanned();
        }
        let checkpoint = match checkpoint {
            Some(checkpoint)
                if checkpoint.generation == session.authorization().connection_id() =>
            {
                checkpoint
            }
            // Reauthorization keeps the cursor, so a finished scan stays finished.
            other => {
                self.begin(session, other.is_some_and(|checkpoint| checkpoint.scanned))
                    .await?
            }
        };
        self.page(session, revision, checkpoint).await
    }

    /// Explicit restart retains rows/drafts until a new account scan completes.
    pub async fn restart_sync_page(
        &self,
        session: &MailSession,
    ) -> Result<SyncProgress, OutlookError> {
        if session.authorization().mailbox().provider()
            != bruhs_models::connections::ServiceProvider::Outlook
        {
            return Err(OutlookError::WrongProvider);
        }
        let (revision, saved) = session.sync_checkpoint(scope()).await?;
        let scanned = scan_state(saved.as_deref()) == MailScanState::Complete;
        self.page(session, revision, self.begin(session, scanned).await?)
            .await
    }

    async fn page(
        &self,
        session: &MailSession,
        revision: i64,
        checkpoint: Checkpoint,
    ) -> Result<SyncProgress, OutlookError> {
        let scanned = checkpoint.scanned;
        let result = if let Some(inbox) = checkpoint.inbox_due() {
            self.check_inbox(session, revision, checkpoint, inbox).await
        } else {
            self.phase_page(session, revision, checkpoint).await
        };
        match result {
            // Expiration/deleted folders do not establish deletion of cached mail.
            // Restarting anchors avoids replaying unusable provider state.
            Err(OutlookError::SyncExpired) => {
                self.commit(
                    session,
                    revision,
                    self.begin(session, scanned).await?,
                    vec![],
                    None,
                    PageStatus::default(),
                )
                .await
            }
            result => result,
        }
    }

    async fn phase_page(
        &self,
        session: &MailSession,
        revision: i64,
        checkpoint: Checkpoint,
    ) -> Result<SyncProgress, OutlookError> {
        match checkpoint.state.clone() {
            Phase::Discover { .. } => self.discover(session, revision, checkpoint).await,
            Phase::Anchor { .. } => self.delta(session, revision, checkpoint, true).await,
            Phase::Full { .. } => self.full_scan(session, revision, checkpoint).await,
            Phase::Delta { .. } => self.delta(session, revision, checkpoint, false).await,
        }
    }

    async fn commit(
        &self,
        session: &MailSession,
        revision: i64,
        checkpoint: Checkpoint,
        upserts: Vec<ThreadWrite>,
        full: Option<(String, bool)>,
        status: PageStatus,
    ) -> Result<SyncProgress, OutlookError> {
        let value =
            serde_json::to_string(&checkpoint).map_err(|_| OutlookError::InvalidCheckpoint)?;
        if value.len() > MAX_BYTES {
            return Err(OutlookError::TooLarge);
        }
        let threads_updated = upserts.len();
        let batch = SyncBatch {
            upserts,
            confirmed_deleted: vec![],
            cursor: Some((scope(), value)),
        };
        let revision = if let Some((run, complete)) = full {
            session
                .apply_full_sync_page(revision, batch, run, complete)
                .await?
        } else {
            session.apply_sync(revision, batch).await?
        };
        Ok(SyncProgress {
            revision,
            threads_updated,
            full_scan_complete: status.full_scan_complete,
            caught_up: status.caught_up,
        })
    }

    async fn discover(
        &self,
        session: &MailSession,
        revision: i64,
        mut checkpoint: Checkpoint,
    ) -> Result<SyncProgress, OutlookError> {
        let Phase::Discover {
            mut pending,
            mut discovered,
            require_full,
            inbox_checked,
        } = checkpoint.state.clone()
        else {
            return Err(OutlookError::InvalidCheckpoint);
        };
        let mut current = pending
            .first()
            .cloned()
            .ok_or(OutlookError::InvalidCheckpoint)?;
        let segments = current.parent.as_deref().map_or_else(
            || vec!["mailFolders"],
            |id| vec!["mailFolders", id, "childFolders"],
        );
        let url = match &current.next {
            Some(next) => self.checked_link(next, &segments)?,
            None => self.queried(
                &segments,
                &[
                    ("includeHiddenFolders", "true"),
                    ("$select", "id,childFolderCount"),
                ],
            )?,
        };
        if !current.seen.insert(url.as_str().to_owned()) {
            return Err(OutlookError::InvalidResponse);
        }
        let page: wire::Page<wire::Folder> = self.get(session, url).await.map_err(|error| {
            if matches!(error, OutlookError::NotFound) {
                OutlookError::SyncExpired
            } else {
                error
            }
        })?;
        if page.delta.is_some() {
            return Err(OutlookError::InvalidResponse);
        }
        for folder in page.value {
            if folder.id.is_empty() {
                return Err(OutlookError::InvalidResponse);
            }
            if folder.kind.as_deref() == Some("#microsoft.graph.mailSearchFolder") {
                continue;
            }
            if folder
                .kind
                .as_deref()
                .is_some_and(|kind| kind != "#microsoft.graph.mailFolder")
            {
                return Err(OutlookError::InvalidResponse);
            }
            if discovered.insert(folder.id.clone()) && folder.child_folder_count > 0 {
                pending.push(FolderListing {
                    parent: Some(folder.id),
                    next: None,
                    seen: BTreeSet::new(),
                });
            }
        }
        if let Some(next) = page.next {
            self.checked_link(&next, &segments)?;
            if current.seen.contains(&next) {
                return Err(OutlookError::InvalidResponse);
            }
            current.next = Some(next);
            pending[0] = current;
        } else {
            pending.remove(0);
        }
        checkpoint.inbox_pages = checkpoint.inbox_pages.saturating_add(1);
        let mut caught_up = false;
        if pending.is_empty() {
            let old: BTreeSet<&str> = checkpoint
                .folders
                .iter()
                .map(|folder| folder.id.as_str())
                .collect();
            let changed = old != discovered.iter().map(String::as_str).collect();
            let mut retained: std::collections::BTreeMap<String, Option<String>> = checkpoint
                .folders
                .into_iter()
                .map(|folder| (folder.id, folder.cursor))
                .collect();
            checkpoint.folders = discovered
                .into_iter()
                .map(|id| FolderCursor {
                    cursor: retained.remove(&id).flatten(),
                    id,
                })
                .collect();
            // The Inbox goes first, so each pass reaches new mail before the
            // other folders. The rest keep their id order.
            checkpoint
                .folders
                .sort_by_key(|folder| folder.id != checkpoint.context.inbox);
            if let Some(index) = checkpoint
                .folders
                .iter()
                .position(|folder| folder.cursor.is_none())
            {
                checkpoint.state = Phase::Anchor {
                    index,
                    seen: BTreeSet::new(),
                };
            } else if require_full || changed || checkpoint.folders.is_empty() {
                checkpoint.full();
            } else {
                // This pass's Inbox check already took the Inbox's page.
                let index = usize::from(
                    inbox_checked && checkpoint.folders[0].id == checkpoint.context.inbox,
                );
                if index < checkpoint.folders.len() {
                    checkpoint.state = Phase::Delta {
                        index,
                        seen: BTreeSet::new(),
                    };
                } else {
                    caught_up = true;
                    checkpoint.discovery(false);
                }
            }
        } else {
            checkpoint.state = Phase::Discover {
                pending,
                discovered,
                require_full,
                inbox_checked,
            };
        }
        self.commit(
            session,
            revision,
            checkpoint,
            vec![],
            None,
            PageStatus {
                full_scan_complete: caught_up,
                caught_up,
            },
        )
        .await
    }

    /// The Inbox's delta page in place of the phase's own page, which stays
    /// where it was. Discovery records that its pass has checked the Inbox.
    async fn check_inbox(
        &self,
        session: &MailSession,
        revision: i64,
        mut checkpoint: Checkpoint,
        inbox: usize,
    ) -> Result<SyncProgress, OutlookError> {
        let mut seen = std::mem::take(&mut checkpoint.inbox_seen);
        let page = self
            .delta_page(session, &mut checkpoint, inbox, &mut seen, false)
            .await?;
        if page.needs_scan {
            checkpoint.inbox_pages = 0;
            checkpoint.full();
            return self
                .commit(
                    session,
                    revision,
                    checkpoint,
                    vec![],
                    None,
                    PageStatus::default(),
                )
                .await;
        }
        if page.complete {
            checkpoint.inbox_pages = 0;
            if let Phase::Discover { inbox_checked, .. } = &mut checkpoint.state {
                *inbox_checked = true;
            }
        } else {
            // The Inbox's next page comes before the phase resumes.
            checkpoint.inbox_seen = seen;
        }
        self.commit(
            session,
            revision,
            checkpoint,
            page.upserts,
            None,
            PageStatus {
                full_scan_complete: true,
                caught_up: false,
            },
        )
        .await
    }

    async fn delta(
        &self,
        session: &MailSession,
        revision: i64,
        mut checkpoint: Checkpoint,
        anchoring: bool,
    ) -> Result<SyncProgress, OutlookError> {
        let (index, mut seen) = match checkpoint.state.clone() {
            Phase::Anchor { index, seen } | Phase::Delta { index, seen } => (index, seen),
            _ => return Err(OutlookError::InvalidCheckpoint),
        };
        let DeltaPage {
            upserts,
            complete,
            needs_scan,
        } = self
            .delta_page(session, &mut checkpoint, index, &mut seen, anchoring)
            .await?;
        if !anchoring {
            checkpoint.inbox_pages = if checkpoint.folders[index].id == checkpoint.context.inbox {
                0
            } else {
                checkpoint.inbox_pages.saturating_add(1)
            };
        }
        if needs_scan {
            // The offending cursor is already advanced in this same durable state.
            // Retrying after a scan cannot replay the same tombstone forever.
            checkpoint.full();
            return self
                .commit(
                    session,
                    revision,
                    checkpoint,
                    vec![],
                    None,
                    PageStatus::default(),
                )
                .await;
        }
        let mut caught_up = false;
        if !complete {
            checkpoint.state = if anchoring {
                Phase::Anchor { index, seen }
            } else {
                Phase::Delta { index, seen }
            };
        } else if anchoring {
            if let Some(index) = checkpoint
                .folders
                .iter()
                .position(|folder| folder.cursor.is_none())
            {
                checkpoint.state = Phase::Anchor {
                    index,
                    seen: BTreeSet::new(),
                };
            } else {
                checkpoint.full();
            }
        } else if index + 1 < checkpoint.folders.len() {
            checkpoint.state = Phase::Delta {
                index: index + 1,
                seen: BTreeSet::new(),
            };
        } else {
            caught_up = true;
            checkpoint.discovery(false);
        }
        self.commit(
            session,
            revision,
            checkpoint,
            upserts,
            None,
            PageStatus {
                full_scan_complete: !anchoring,
                caught_up,
            },
        )
        .await
    }

    /// One delta page of folder `index`: advances its cursor in `checkpoint`
    /// and resolves the changed threads. An anchoring page only takes the
    /// cursor.
    async fn delta_page(
        &self,
        session: &MailSession,
        checkpoint: &mut Checkpoint,
        index: usize,
        seen: &mut BTreeSet<String>,
        anchoring: bool,
    ) -> Result<DeltaPage, OutlookError> {
        let folder = checkpoint
            .folders
            .get(index)
            .ok_or(OutlookError::InvalidCheckpoint)?;
        let segments = ["mailFolders", folder.id.as_str(), "messages", "delta"];
        let url = match &folder.cursor {
            Some(cursor) => self.checked_link(cursor, &segments)?,
            None if anchoring => self.queried(&segments, &[("$select", "id,conversationId")])?,
            None => return Err(OutlookError::InvalidCheckpoint),
        };
        if !seen.insert(url.as_str().to_owned()) {
            return Err(OutlookError::InvalidResponse);
        }
        let page: wire::Page<wire::Change> = self.get(session, url).await.map_err(|error| {
            if matches!(error, OutlookError::NotFound) {
                OutlookError::SyncExpired
            } else {
                error
            }
        })?;
        if page.next.is_some() == page.delta.is_some()
            || page.value.iter().any(|change| change.id.is_empty())
        {
            return Err(OutlookError::InvalidResponse);
        }
        let complete = page.next.is_none();
        let cursor = page
            .next
            .or(page.delta)
            .ok_or(OutlookError::InvalidResponse)?;
        self.checked_link(&cursor, &segments)?;
        if !complete && seen.contains(&cursor) {
            return Err(OutlookError::InvalidResponse);
        }
        checkpoint.folders[index].cursor = Some(cursor);
        let mut upserts = Vec::new();
        let mut needs_scan = page.value.iter().any(|change| change.removed.is_some());
        if !anchoring && !needs_scan {
            let mut ids = BTreeSet::new();
            // Partial delta records are resolved through the immutable message id.
            let changes: Vec<Option<wire::Change>> = stream::iter(page.value)
                .map(|change| async move {
                    if change
                        .conversation_id
                        .as_deref()
                        .is_some_and(|id| !id.is_empty())
                    {
                        return Ok(Some(change));
                    }
                    let url = self.queried(
                        &["messages", &change.id],
                        &[("$select", "id,conversationId")],
                    )?;
                    match self.get::<wire::Change>(session, url).await {
                        Ok(current) if current.id == change.id => Ok(Some(current)),
                        Ok(_) => Err(OutlookError::InvalidResponse),
                        Err(OutlookError::NotFound) => Ok(None),
                        Err(error) => Err(error),
                    }
                })
                .buffer_unordered(CONCURRENCY)
                .try_collect()
                .await?;
            // A disappearance while resolving a page is handled by reconciliation,
            // not by treating the remaining changes as a complete deletion proof.
            for change in changes {
                match change.and_then(|change| change.conversation_id) {
                    Some(id) if !id.is_empty() => {
                        ids.insert(id);
                    }
                    _ => {
                        needs_scan = true;
                    }
                }
            }
            let (writes, missing) = self.writes(session, ids, &checkpoint.context).await?;
            upserts = writes;
            needs_scan |= missing;
        }
        Ok(DeltaPage {
            upserts,
            complete,
            needs_scan: !anchoring && needs_scan,
        })
    }

    async fn writes(
        &self,
        session: &MailSession,
        ids: BTreeSet<String>,
        context: &MailboxContext,
    ) -> Result<(Vec<ThreadWrite>, bool), OutlookError> {
        stream::iter(ids)
            .map(|id| async move {
                let reference = session
                    .authorization()
                    .mailbox()
                    .thread(&id)
                    .map_err(|_| OutlookError::InvalidResponse)?;
                match self.thread_with_context(session, &id, context).await? {
                    Some(thread) => Ok(Some(ThreadWrite {
                        reference,
                        payload: serde_json::to_string(&thread)
                            .map_err(|_| OutlookError::InvalidResponse)?,
                    })),
                    None => Ok(None),
                }
            })
            .buffer_unordered(CONCURRENCY)
            .try_fold(
                (Vec::new(), 0usize, false),
                |(mut writes, size, mut missing), write| async move {
                    let size =
                        size.saturating_add(write.as_ref().map_or(0, |write| write.payload.len()));
                    if size > MAX_BYTES {
                        return Err(OutlookError::TooLarge);
                    }
                    if let Some(write) = write {
                        writes.push(write);
                    } else {
                        missing = true;
                    }
                    Ok((writes, size, missing))
                },
            )
            .await
            .map(|(writes, _, missing)| (writes, missing))
    }

    async fn full_scan(
        &self,
        session: &MailSession,
        revision: i64,
        mut checkpoint: Checkpoint,
    ) -> Result<SyncProgress, OutlookError> {
        let Phase::Full {
            run_id,
            next,
            mut seen,
        } = checkpoint.state.clone()
        else {
            return Err(OutlookError::InvalidCheckpoint);
        };
        let url = match next {
            Some(next) => self.checked_link(&next, &["messages"])?,
            None => self.queried(
                &["messages"],
                &[("$select", "id,conversationId"), ("$top", "50")],
            )?,
        };
        if !seen.insert(url.as_str().to_owned()) {
            return Err(OutlookError::InvalidResponse);
        }
        let page: wire::Page<wire::Change> = self.get(session, url).await?;
        if page.delta.is_some() {
            return Err(OutlookError::InvalidResponse);
        }
        let mut ids = BTreeSet::new();
        for item in page.value {
            if item.id.is_empty() || item.removed.is_some() {
                return Err(OutlookError::InvalidResponse);
            }
            let id = item
                .conversation_id
                .filter(|id| !id.is_empty())
                .ok_or(OutlookError::InvalidResponse)?;
            ids.insert(id);
        }
        let (upserts, _) = self.writes(session, ids, &checkpoint.context).await?;
        let complete = page.next.is_none();
        if let Some(next) = &page.next {
            self.checked_link(next, &["messages"])?;
            if seen.contains(next) {
                return Err(OutlookError::InvalidResponse);
            }
        }
        let caught_up = complete && checkpoint.folders.is_empty();
        if complete {
            checkpoint.scanned = true;
            if caught_up {
                checkpoint.discovery(false);
            } else {
                checkpoint.state = Phase::Delta {
                    index: 0,
                    seen: BTreeSet::new(),
                };
            }
        } else {
            checkpoint.state = Phase::Full {
                run_id: run_id.clone(),
                next: page.next,
                seen,
            };
        }
        self.commit(
            session,
            revision,
            checkpoint,
            upserts,
            Some((run_id, complete)),
            PageStatus {
                full_scan_complete: complete,
                caught_up,
            },
        )
        .await
    }
}
