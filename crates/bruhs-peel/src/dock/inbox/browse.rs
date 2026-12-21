use super::*;
use bruhs_models::{
    mail::{ConnectedMailThread, MailThreadsPage, MailboxSummary, MailboxesSnapshot},
    InboxFilter, INBOX_PAGE_SIZE,
};
use peel::TextSnapshot;

mod chrome;
#[cfg(test)]
mod compose_tests;
#[cfg(test)]
mod durability_tests;
mod live;
#[cfg(test)]
mod tests;
mod triage;
mod view;
pub(super) use view::card_date;
#[cfg(test)]
use view::timestamp;

pub(super) const SPLIT_WIDTH: f64 = 1024.;
const READ: Key = "mail-read";
const THREADS: Key = "mail-threads";
const BACK: Key = "mail-back";
const QUERY: Key = "mail-query";
const REFRESH: Key = "mail-refresh";

#[derive(Clone)]
pub(crate) enum Change {
    Live(live::Event),
    Manage(u64, triage::Command),
    Refresh,
    Account(u64),
    Query(String),
    Search,
    Filter(InboxFilter),
    Page(bool),
    Open(u64),
    Back,
    Message(bool),
    Copy,
    Retry,
    Loaded(Arc<InboxData>),
}

fn change(value: Change) -> Action {
    edit(Edit::Browse(value))
}

#[derive(Clone)]
struct ReaderPosition {
    external: String,
    message_id: Option<String>,
}

#[derive(Default)]
pub(super) struct Browse {
    snapshot: Option<Arc<MailboxesSnapshot>>,
    preferred: Option<String>,
    triage: triage::State,
    live: live::State,
    accounts: Rows,
    account: usize,
    query: String,
    applied: String,
    filter: InboxFilter,
    page: Option<Arc<MailThreadsPage>>,
    rows: Rows,
    next_id: u64,
    selected: Option<String>,
    resume: Option<ReaderPosition>,
    thread: Option<Arc<ConnectedMailThread>>,
    index: usize,
    reply_scope: u64,
    document: Option<TextSnapshot>,
    copied: Option<bool>,
    request: Option<InboxRequest>,
    error: Option<String>,
}

impl Browse {
    fn mailbox(&self) -> Option<&MailboxSummary> {
        self.snapshot.as_ref()?.mailboxes.get(self.account)
    }

    fn send(&mut self, service: &InboxService, request: InboxRequest, cx: &mut Context<Action>) {
        self.interrupt_live(&request, cx);
        self.error = None;
        self.request = Some(request.clone());
        let result = (service.send)(request);
        cx.local(READ, async move {
            change(Change::Loaded(Arc::new(result.await)))
        });
    }

    fn clear_detail(&mut self) {
        self.live.removed = false;
        self.selected = None;
        self.resume = None;
        self.thread = None;
        self.document = None;
        self.copied = None;
    }

    fn load_page(&mut self, service: &InboxService, page: u64, cx: &mut Context<Action>) {
        let (Some(snapshot), Some(account)) = (&self.snapshot, self.mailbox()) else {
            return;
        };
        let request = InboxRequest::Browse {
            host: snapshot.host_id.clone(),
            mailbox: account.mailbox_id.clone(),
            query: self.applied.clone(),
            filter: self.filter,
            page,
        };
        self.clear_detail();
        self.page = None;
        self.rows = Rows::default();
        self.send(service, request, cx);
    }

    fn position(&self) -> Option<ReaderPosition> {
        if let Some(position) = &self.resume {
            return Some(position.clone());
        }
        Some(ReaderPosition {
            external: self.selected.clone()?,
            message_id: self
                .thread
                .as_ref()
                .and_then(|thread| thread.conversation.messages.get(self.index))
                .map(|message| message.id.clone()),
        })
    }

    fn open_thread(&mut self, external: String, service: &InboxService, cx: &mut Context<Action>) {
        let Some(page) = &self.page else { return };
        self.selected = Some(external.clone());
        self.send(
            service,
            InboxRequest::Thread {
                host: page.host_id.clone(),
                mailbox: page.mailbox_id.clone(),
                external,
            },
            cx,
        );
    }

    fn load_result(&mut self, service: &InboxService, data: &InboxData, cx: &mut Context<Action>) {
        let Some(request) = self.request.take() else {
            return;
        };
        if data.error.is_none() {
            match &request {
                InboxRequest::Mailboxes => {
                    if let Some(snapshot) =
                        data.mailboxes.as_ref().filter(|s| !s.host_id.is_empty())
                    {
                        let current = self
                            .snapshot
                            .as_ref()
                            .filter(|s| s.host_id == snapshot.host_id)
                            .and_then(|_| self.mailbox())
                            .and_then(|old| {
                                snapshot.mailboxes.iter().position(|m| {
                                    m.mailbox_id == old.mailbox_id && m.provider == old.provider
                                })
                            });
                        let page = current.and(self.page.as_ref()).map_or(0, |p| p.page);
                        let resume = current.and_then(|_| self.position());
                        if self
                            .snapshot
                            .as_ref()
                            .is_some_and(|s| s.host_id != snapshot.host_id)
                        {
                            self.query.clear();
                            self.applied.clear();
                            self.preferred = None;
                            self.triage = self.triage.leave();
                        }
                        self.account = current
                            .or_else(|| {
                                self.preferred.take().and_then(|id| {
                                    snapshot.mailboxes.iter().position(|m| m.mailbox_id == id)
                                })
                            })
                            .unwrap_or_default();
                        self.triage.received(data);
                        self.snapshot = Some(snapshot.clone());
                        self.rebuild_accounts();
                        if !snapshot.mailboxes.is_empty() {
                            self.load_page(service, page, cx);
                            self.resume = resume;
                        } else {
                            self.clear_detail();
                            self.page = None;
                            self.rows = Rows::default();
                        }
                        return;
                    }
                }
                InboxRequest::Browse { host, mailbox, .. } => {
                    if let Some(page) = data.page.as_ref().filter(|p| {
                        &p.host_id == host
                            && &p.mailbox_id == mailbox
                            && p.rows.len() <= INBOX_PAGE_SIZE
                    }) {
                        self.page = Some(page.clone());
                        self.rebuild_rows(page);
                        if let Some(position) = &self.resume {
                            self.open_thread(position.external.clone(), service, cx);
                        }
                        return;
                    }
                }
                InboxRequest::Thread {
                    mailbox, external, ..
                } => {
                    if let Some(thread) = data.thread.as_ref().filter(|t| {
                        let meta = &t.connected_mail;
                        &meta.mailbox_id == mailbox
                            && &meta.external_thread_id == external
                            && self.mailbox().is_some_and(|m| m.provider == meta.provider)
                    }) {
                        let messages = &thread.conversation.messages;
                        self.index = self
                            .resume
                            .take()
                            .and_then(|position| position.message_id)
                            .and_then(|id| messages.iter().position(|m| m.id == id))
                            .unwrap_or_else(|| messages.len().saturating_sub(1));
                        self.thread = Some(thread.clone());
                        self.show_message();
                        return;
                    }
                }
                _ => return,
            }
        }
        self.error = Some(data.error.clone().unwrap_or_else(|| {
            "Couldn’t verify this saved mail. Refresh the accounts and try again.".into()
        }));
        self.request = Some(request);
    }

    fn turn_page(&self, next: bool) -> Option<u64> {
        let page = self.page.as_ref()?;
        if next {
            (Self::end(page) < page.total_matches).then(|| page.page.saturating_add(1))
        } else {
            page.page.checked_sub(1)
        }
    }

    fn end(page: &MailThreadsPage) -> u64 {
        page.page
            .saturating_mul(INBOX_PAGE_SIZE as u64)
            .saturating_add(page.rows.len() as u64)
    }

    fn update(&mut self, event: Change, service: &InboxService, cx: &mut Context<Action>) {
        if !matches!(
            event,
            Change::Live(_) | Change::Manage(..) | Change::Loaded(_)
        ) {
            self.dismiss_question();
        }
        match event {
            Change::Manage(scope, command) => self.manage(scope, command, service, cx),
            Change::Live(event) => self.live_event(event, service, cx),
            Change::Loaded(data) => {
                self.load_result(service, &data, cx);
                self.live_settled(service, cx);
            }
            Change::Refresh => {
                self.listen(service, cx);
                self.send(service, InboxRequest::Mailboxes, cx);
                cx.focus(REFRESH);
            }
            Change::Retry if self.error.is_some() => {
                if let Some(request) = self.request.take() {
                    cx.focus(if self.selected.is_some() {
                        BACK
                    } else {
                        REFRESH
                    });
                    self.send(service, request, cx);
                }
            }
            Change::Back => {
                if let Some(external) = self.selected.take() {
                    cx.cancel(READ);
                    self.clear_detail();
                    self.error = None;
                    self.request = None;
                    self.live_settled(service, cx);
                    cx.focus(if self.rows.items().is_empty() {
                        QUERY
                    } else {
                        THREADS
                    });
                    if let Some(index) = self
                        .page
                        .as_ref()
                        .and_then(|p| p.rows.iter().position(|row| row.external_id == external))
                    {
                        cx.select_in_place(THREADS, self.rows.items()[index].id);
                    }
                }
            }
            Change::Message(next) => {
                let Some(thread) = &self.thread else { return };
                self.index = if next {
                    (self.index + 1).min(thread.conversation.messages.len().saturating_sub(1))
                } else {
                    self.index.saturating_sub(1)
                };
                self.show_message();
            }
            Change::Copy => {
                if let Some(message) = self
                    .thread
                    .as_ref()
                    .and_then(|t| t.conversation.messages.get(self.index))
                {
                    self.copied = Some(cx.copy_text(&message.body));
                }
            }
            Change::Account(id) => {
                if !self.can_switch_account() {
                    return;
                }
                if let Some(index) = self.accounts.position(id) {
                    self.account = index;
                    self.load_page(service, 0, cx);
                    cx.focus(QUERY);
                }
            }
            _ if self.mailbox().is_none() => {}
            Change::Query(text) => self.query = text,
            Change::Search | Change::Filter(_) => {
                if let Change::Filter(filter) = event {
                    self.filter = filter;
                }
                self.applied.clone_from(&self.query);
                self.load_page(service, 0, cx);
                cx.focus(QUERY);
            }
            Change::Page(next) => {
                if let Some(page) = self.turn_page(next) {
                    self.load_page(service, page, cx);
                    cx.focus(QUERY);
                }
            }
            Change::Open(id) => {
                let Some(index) = self.rows.position(id) else {
                    return;
                };
                let Some(page) = &self.page else { return };
                let external = page.rows[index].external_id.clone();
                self.clear_detail();
                self.open_thread(external, service, cx);
                cx.select_in_place(THREADS, id);
                cx.focus_first_available(vec![THREADS, BACK]);
            }
            Change::Retry => {}
        }
    }
}

impl Inbox {
    pub(crate) fn cancel_reader(&self) -> Option<Action> {
        if let Some(local) = &self.local {
            return local.cancel();
        }
        if self.composer.is_some() {
            return Some(mail::action(mail::Event::Back));
        }
        self.browse.selected.as_ref().map(|_| change(Change::Back))
    }

    pub(crate) fn available(&self) -> bool {
        self.service.is_some()
    }

    pub(crate) fn leave(&mut self, cx: &mut Context<Action>) {
        self.leave_local(cx);
        self.leave_composer();
        cx.cancel(READ);
        self.browse.stop_listening(cx);
        self.browse = Browse {
            next_id: self.browse.next_id + 1,
            triage: self.browse.triage.leave(),
            ..Default::default()
        };
    }

    pub(super) fn browse_event(&mut self, event: Change, cx: &mut Context<Action>) {
        if matches!(event, Change::Filter(_)) {
            if self.composer.as_ref().is_some_and(|c| !c.can_leave()) {
                return;
            }
            self.leave_composer();
        }
        if let Some(service) = &self.service {
            self.browse.update(event, service, cx);
        }
    }
}

impl Sidebar {
    pub(crate) fn open_inbox(&mut self, cx: &mut Context<Action>) {
        if self.dock.library.available() && self.dock.inbox.composer.is_none() {
            self.show_local(None, false, cx);
        } else {
            self.open_connected(cx);
        }
    }

    pub(super) fn open_connected(&mut self, cx: &mut Context<Action>) {
        if !self.dock.inbox.available() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.dock.agenda.drawer = false;
        self.details = None;
        self.compact_detail = true;
        self.dock.page = Page::Inbox;
        if self.dock.inbox.composer.is_none() {
            self.dock.inbox.browse_event(Change::Refresh, cx);
        }
    }
}
