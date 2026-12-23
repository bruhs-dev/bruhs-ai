use super::*;
use bruhs_models::mail::MailStreamEvent;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const EVENTS: Key = "mail-stream";
const READ_LIVE: Key = "mail-read-live";
const COUNTS: Key = "mail-read-counts";

#[derive(Clone)]
pub(crate) enum Event {
    Batch(Option<Vec<mail::Update>>),
    Read(u64, Arc<InboxData>, Option<Arc<InboxData>>),
    Count,
    Counted(Option<Arc<MailboxesSnapshot>>),
    New,
    Above(u64, usize),
    Top,
}

fn action(event: Event) -> Action {
    change(Change::Live(event))
}

#[derive(Default)]
pub(super) struct State {
    feed: Option<service::Feed>,
    failures: u8,
    unreadable: bool,
    active: Option<u64>,
    queued: bool,
    reconnect: bool,
    hinted: i64,
    relaxed: bool,
    new_mail: bool,
    above: usize,
    pub(super) removed: bool,
    counting: bool,
    recount: bool,
    last: Option<Instant>,
}

impl State {
    fn next(&self, cx: &mut Context<Action>) {
        if let Some(next) = &self.feed {
            let batch = next();
            cx.local(EVENTS, async move { action(Event::Batch(batch.await)) });
        }
    }

    fn counts(&mut self, service: &InboxService, cx: &mut Context<Action>) {
        if self.counting || !self.recount {
            return;
        }
        self.counting = true;
        let interval = Duration::from_secs(2);
        if let Some(delay) = self
            .last
            .and_then(|last| interval.checked_sub(last.elapsed()))
        {
            cx.after(COUNTS, delay, action(Event::Count));
        } else {
            self.count_now(service, cx);
        }
    }

    fn count_now(&mut self, service: &InboxService, cx: &mut Context<Action>) {
        self.last = Some(Instant::now());
        self.recount = false;
        let snapshot = (service.send)(InboxRequest::MailCounts);
        cx.local(COUNTS, async move {
            action(Event::Counted(snapshot.await.mailboxes))
        });
    }
}

impl Browse {
    pub(super) fn listen(&mut self, service: &InboxService, cx: &mut Context<Action>) {
        self.live.unreadable = false;
        if self.live.feed.is_none() {
            self.live.feed = service.subscribe.as_ref().map(|start| start());
            self.live.next(cx);
        }
    }

    pub(super) fn stop_listening(&mut self, cx: &mut Context<Action>) {
        for key in [EVENTS, READ_LIVE, COUNTS] {
            cx.cancel(key);
        }
    }

    pub(super) fn interrupt_live(&mut self, request: &InboxRequest, cx: &mut Context<Action>) {
        if self.live.active.take().is_some() {
            cx.cancel(READ_LIVE);
            self.live.queued = true;
        }
        if matches!(request, InboxRequest::Mailboxes) {
            cx.cancel(COUNTS);
            self.live.counting = false;
            self.live.recount = false;
            self.live.last = None;
        }
        if !matches!(request, InboxRequest::Thread { .. }) {
            self.live.hinted = 0;
            self.live.new_mail = false;
            self.live.above = 0;
        }
        self.live.removed = false;
    }

    pub(super) fn live_warning(&self) -> Option<View<Action>> {
        (self.live.unreadable || self.live.failures >= 3).then(|| {
            message(
                "mail-live-warning",
                "Live updates unavailable. Refresh to see new mail.",
            )
        })
    }

    pub(super) fn removed_notice(&self, narrow: bool) -> View<Action> {
        if !self.live.removed {
            return spacer();
        }
        let provider = self
            .thread
            .as_ref()
            .map_or("the server", |thread| thread.connected_mail.provider.name());
        let notice = if narrow {
            format!("Removed from {provider}.")
        } else {
            format!("This conversation was removed from {provider}.")
        };
        message("mail-removed", notice)
    }

    pub(super) fn new_mail(&self) -> Option<View<Action>> {
        if self.live.new_mail {
            Some(button("mail-show-new", "Show new mail", action(Event::New)).width(125))
        } else {
            None
        }
    }

    pub(super) fn arrival_marker(&self) -> Option<View<Action>> {
        if self.live.above > 0 {
            Some(
                button(
                    "mail-new-above",
                    format!("{} new", self.live.above),
                    action(Event::Top),
                )
                .control_style(ControlStyle {
                    accessibility_label: Some(format!(
                        "Show {} new conversations above",
                        self.live.above
                    )),
                    fill: Some(appearance::theme().selection),
                    ..appearance::outline(&appearance::theme(), appearance::theme().selection)
                })
                .width(if self.live.above < 10 { 58 } else { 76 }),
            )
        } else {
            None
        }
    }

    fn hint(&mut self, update: mail::Update) {
        match update {
            mail::Update::Unreadable => self.live.unreadable = true,
            mail::Update::Disconnected => self.live.failures = self.live.failures.saturating_add(1),
            mail::Update::Event(MailStreamEvent::StreamOpened) => {
                self.live.failures = 0;
                self.live.queued = true;
                self.live.reconnect = true;
                self.live.recount = true;
                self.live.hinted = 0;
            }
            mail::Update::Event(MailStreamEvent::MailboxChanged(change)) => {
                let Some(snapshot) = &self.snapshot else {
                    self.live.queued = true;
                    self.live.recount = true;
                    return;
                };
                if snapshot.mailboxes.iter().any(|row| {
                    row.mailbox_id == change.mailbox_id && row.revision < change.revision
                }) {
                    self.live.recount = true;
                }
                if self
                    .mailbox()
                    .is_none_or(|m| m.mailbox_id != change.mailbox_id)
                {
                    return;
                }
                let shown = if self.live.reconnect || self.live.relaxed {
                    0
                } else {
                    self.page.as_ref().map_or(0, |p| p.revision)
                };
                if change.revision > shown.max(self.live.hinted) {
                    self.live.hinted = change.revision;
                    self.live.queued = true;
                }
            }
        }
    }

    pub(super) fn live_settled(&mut self, service: &InboxService, cx: &mut Context<Action>) {
        if self.snapshot.is_some() && !matches!(self.request, Some(InboxRequest::Mailboxes)) {
            self.live.counts(service, cx);
        }
        if self.live.active.is_some() || self.request.is_some() || !self.live.queued {
            return;
        }
        let Some(page) = &self.page else { return };
        let id = self.next_id;
        self.next_id += 1;
        self.live.active = Some(id);
        self.live.queued = false;
        self.live.relaxed = std::mem::take(&mut self.live.reconnect);
        let rows = (service.send)(InboxRequest::Browse {
            host: page.host_id.clone(),
            mailbox: page.mailbox_id.clone(),
            query: self.applied.clone(),
            filter: self.filter,
            page: page.page,
        });
        let detail = self.selected.as_ref().map(|external| {
            (service.send)(InboxRequest::Thread {
                host: page.host_id.clone(),
                mailbox: page.mailbox_id.clone(),
                external: external.clone(),
            })
        });
        cx.local(READ_LIVE, async move {
            let rows = Arc::new(rows.await);
            let detail = match detail {
                Some(result) => Some(Arc::new(result.await)),
                None => None,
            };
            action(Event::Read(id, rows, detail))
        });
    }

    pub(super) fn live_event(
        &mut self,
        event: Event,
        service: &InboxService,
        cx: &mut Context<Action>,
    ) {
        match event {
            Event::Batch(None) => {
                self.live.feed = None;
                self.live.failures = 3;
            }
            Event::Batch(Some(batch)) => {
                for update in batch {
                    self.hint(update);
                }
                self.live.next(cx);
            }
            Event::Read(id, rows, detail) => {
                if self.live.active != Some(id) {
                    return;
                }
                self.live.active = None;
                if let Some(page) = rows.page.as_ref().filter(|_| rows.error.is_none()) {
                    self.apply_page(page);
                }
                self.live.relaxed = false;
                if let Some(data) = detail {
                    self.apply_thread(&data);
                }
            }
            Event::Count => self.live.count_now(service, cx),
            Event::Counted(snapshot) => {
                self.live.counting = false;
                if let Some(fresh) = snapshot {
                    self.apply_counts(&fresh);
                }
            }
            Event::Above(id, count) if self.rows.position(id).is_some() => {
                self.live.above = if count == 0 {
                    0
                } else {
                    self.live.above.saturating_add(count)
                };
            }
            Event::Top if self.live.above > 0 => {
                self.live.above = 0;
                if let Some(first) = self.rows.items().first() {
                    cx.select(THREADS, first.id);
                    cx.focus(THREADS);
                }
            }
            Event::New if self.live.new_mail && self.request.is_none() => {
                self.query.clear();
                self.applied.clear();
                self.load_page(service, 0, cx);
                cx.focus(QUERY);
            }
            Event::New | Event::Above(..) | Event::Top => {}
        }
        self.live_settled(service, cx);
    }

    fn apply_counts(&mut self, fresh: &MailboxesSnapshot) {
        let Some(snapshot) = self
            .snapshot
            .as_mut()
            .filter(|s| s.host_id == fresh.host_id)
        else {
            return;
        };
        let Some(start) = self.accounts.items().first().map(|item| item.id) else {
            return;
        };
        let mut changed = false;
        for account in &mut Arc::make_mut(snapshot).mailboxes {
            if let Some(row) = fresh.mailboxes.iter().find(|row| {
                row.mailbox_id == account.mailbox_id && row.provider == account.provider
            }) {
                changed |= row.threads != account.threads || row.drafts != account.drafts;
                account.revision = row.revision;
                account.threads = row.threads;
                account.drafts = row.drafts;
            }
        }
        if changed {
            self.account_rows(start);
        }
    }

    fn apply_page(&mut self, page: &Arc<MailThreadsPage>) {
        let Some(previous) = &self.page else { return };
        if previous.mailbox_id != page.mailbox_id
            || previous.host_id != page.host_id
            || page.page != previous.page
            || page.rows.len() > INBOX_PAGE_SIZE
            || (!self.live.relaxed && page.revision <= previous.revision)
        {
            return;
        }
        if page.rows != previous.rows || page.total_matches != previous.total_matches {
            if page.page != 0 || !self.applied.is_empty() {
                self.live.new_mail = true;
                return;
            }
            self.rebuild_rows(page);
        }
        self.page = Some(page.clone());
    }

    fn apply_thread(&mut self, data: &InboxData) {
        let Some(current) = &self.thread else { return };
        if data.removed_thread {
            self.live.removed = true;
            return;
        }
        let Some(next) = data.thread.as_ref().filter(|_| data.error.is_none()) else {
            return;
        };
        let meta = &next.connected_mail;
        if meta.mailbox_id != current.connected_mail.mailbox_id
            || meta.provider != current.connected_mail.provider
            || meta.external_thread_id != current.connected_mail.external_thread_id
        {
            return;
        }
        self.live.removed = false;
        if next == current {
            return;
        }
        let messages = &next.conversation.messages;
        let previous = current.conversation.messages.get(self.index);
        let index = previous
            .and_then(|reading| messages.iter().position(|m| m.id == reading.id))
            .unwrap_or_else(|| self.index.min(messages.len().saturating_sub(1)));
        let same =
            previous == messages.get(index) && self.detail() == Self::matching_detail(next, index);
        self.index = index;
        self.thread = Some(next.clone());
        if !same {
            self.show_message();
        }
    }
}

impl Sidebar {
    pub(crate) fn prepare_inbox(&mut self, bounds: Rect) {
        let inbox = &mut self.dock.inbox;
        if self.dock.page != Page::Inbox
            || inbox.local.is_some()
            || inbox.composer.is_some()
            || inbox.browse.rows.items().is_empty()
            || (bounds.width < SPLIT_WIDTH && inbox.browse.selected.is_some())
        {
            inbox.browse.live.above = 0;
        }
    }
}
