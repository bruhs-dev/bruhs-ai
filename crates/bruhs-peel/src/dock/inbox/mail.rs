use super::*;
use bruhs_models::{connections::ServiceProvider, mail::*};

mod attachments;
mod recovery;
mod retained;
pub(super) use retained::Retained;
mod view;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    Event(MailStreamEvent),
    Disconnected,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub host: String,
    pub mailbox: String,
    pub provider: ServiceProvider,
}

pub struct Checkpoint {
    pub scope: Scope,
    pub client: String,
    pub local: Option<i64>,
    pub reply: Option<MailReplyTarget>,
    pub content: MailComposeContent,
    pub writing: Option<MailComposeContent>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Request {
    pub scope: Scope,
    pub operation: Operation,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailRequest").finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Operation {
    List {
        page: u64,
        revision: Option<i64>,
    },
    Open(String),
    Save {
        client: String,
        local: Option<i64>,
        reply: Option<MailReplyTarget>,
        content: MailComposeContent,
    },
    Files {
        client: String,
        local: Option<i64>,
        reply: Option<MailReplyTarget>,
        content: MailComposeContent,
        change: FileChange,
    },
    Recovery {
        client: String,
        local: i64,
        operation: String,
        kind: Recovery,
    },
    Review {
        client: String,
        local: i64,
    },
    Approve {
        client: String,
        local: i64,
        revision: i64,
        draft: String,
        connection: String,
        digest: String,
    },
    Status {
        client: String,
        local: i64,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    CheckSent,
    CancelSend,
}

#[derive(Clone, PartialEq, Eq)]
pub enum FileChange {
    Add(Vec<std::path::PathBuf>),
    Remove(String),
}

#[derive(Clone)]
pub struct Attachment {
    pub uploaded: bool,
    pub id: String,
    pub name: String,
    pub size: u64,
}

#[derive(Clone)]
pub struct PageRow {
    pub client: String,
    pub subject: String,
    pub recipients: String,
    pub pending: bool,
    pub device: bool,
}

pub struct Listing {
    pub page: u64,
    pub revision: Option<i64>,
    pub more: bool,
    pub rows: Vec<PageRow>,
}

#[derive(Clone)]
pub struct Draft {
    pub client: String,
    pub local: Option<i64>,
    pub revision: i64,
    pub reply: Option<MailReplyTarget>,
    pub content: MailComposeContent,
    pub dirty: bool,
    pub pending: bool,
    pub consumed: bool,
    pub latest: Option<MailSendStatus>,
}

#[derive(Default)]
pub struct Result {
    pub files: Vec<Attachment>,
    pub drafts: Option<Listing>,
    pub draft: Option<Draft>,
    pub review: Option<MailSendReview>,
}

#[derive(Clone, Copy)]
pub(crate) enum Entry {
    New,
    Drafts,
    Reply(bool),
}

#[derive(Clone)]
pub(crate) enum Event {
    Start(u64, Entry),
    Open(u64),
    Page(bool),
    Update(usize, String),
    Retry,
    Review,
    Approve(u64),
    CloseReview(u64),
    Status,
    Recover(Recovery, String),
    Attach(u64),
    Picked(u64, Option<Vec<std::path::PathBuf>>),
    Remove(u64, usize, String),
    Back,
    Done(Arc<InboxData>),
}

pub(super) fn action(event: Event) -> Action {
    edit(Edit::Compose(event))
}

pub(super) struct Composer {
    scope: Scope,
    account: String,
    origin: Key,
    generation: u64,
    list: Option<Listing>,
    rows: Rows,
    draft: Option<Draft>,
    review: Option<MailSendReview>,
    pending: Option<Operation>,
    changed: bool,
    error: Option<String>,
    closing: bool,
    files: Vec<Attachment>,
    picking: bool,
}

impl Draft {
    fn locked(&self) -> bool {
        self.pending || self.consumed
    }

    fn save(&self) -> Operation {
        Operation::Save {
            client: self.client.clone(),
            local: self.local,
            reply: self.reply.clone(),
            content: self.content.clone(),
        }
    }
}

impl Composer {
    fn request(&mut self, operation: Operation, service: &InboxService, cx: &mut Context<Action>) {
        if self.pending.is_some() {
            return;
        }
        self.pending = Some(operation.clone());
        self.error = None;
        let future = (service.send)(InboxRequest::Compose(Box::new(Request {
            scope: self.scope.clone(),
            operation,
        })));
        cx.local("mail-composition", async move {
            action(Event::Done(Arc::new(future.await)))
        });
    }

    fn editable(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| !d.locked())
            && self.review.is_none()
            && matches!(self.pending, None | Some(Operation::Save { .. }))
            && !self.closing
            && !self.picking
    }

    pub(super) fn can_leave(&self) -> bool {
        !self.picking
            && !self.closing
            && self.pending.is_none()
            && (!self.changed || self.unsaved())
    }

    fn reviewable(&self) -> bool {
        self.editable()
            && self.files.iter().all(|file| file.uploaded)
            && self.pending.is_none()
            && !self.changed
            && self
                .draft
                .as_ref()
                .is_some_and(|draft| !draft.dirty && draft.local.is_some())
    }

    fn submit(&mut self, service: &InboxService, cx: &mut Context<Action>) {
        let Some(draft) = &self.draft else { return };
        if self.pending.is_none() && !draft.locked() {
            if let Err(error) = draft.content.validate_storage() {
                self.error = Some(error.to_string());
                self.closing = false;
                return;
            }
            self.changed = false;
            self.request(draft.save(), service, cx);
        }
    }

    fn finish(
        &mut self,
        data: &InboxData,
        retained: &Retained,
        service: &InboxService,
        cx: &mut Context<Action>,
        visible: bool,
    ) -> bool {
        let Some(sent) = self.pending.take() else {
            return false;
        };
        self.error.clone_from(&data.error);
        let result = data.compose.as_deref();
        if matches!(sent, Operation::List { .. }) {
            let list = result.and_then(|r| r.drafts.as_ref());
            if list.is_none() && self.error.is_none() {
                self.error = Some("Couldn’t verify the saved drafts. Reload to try again.".into());
            }
            self.listing(retained, list, visible, cx);
        } else if let Some(draft) = result.and_then(|r| r.draft.as_ref()) {
            let expected = match &sent {
                Operation::Open(id) => Some(id),
                _ => self.draft.as_ref().map(|d| &d.client),
            };
            if expected != Some(&draft.client) {
                self.changed |= matches!(sent, Operation::Save { .. });
                self.error = Some("The saved draft changed. Reopen it before continuing.".into());
                self.closing = false;
                return false;
            }
            if let Some(output) = result {
                self.files.clone_from(&output.files);
            }
            let mut next = draft.clone();
            if self.changed {
                if let Some(previous) = &self.draft {
                    next.content = MailComposeContent {
                        attachments: next.content.attachments,
                        ..previous.content.clone()
                    };
                    next.dirty = true;
                }
            }
            self.draft = Some(next);
            if self.changed {
                self.submit(service, cx);
                return false;
            }
            if matches!(sent, Operation::Open(_)) {
                self.generation += 1;
            }
            if visible && self.error.is_none() && matches!(sent, Operation::Review { .. }) {
                let review = result.and_then(|r| r.review.as_ref());
                if let Some(review) = review.filter(|r| {
                    r.host_id == self.scope.host
                        && r.mailbox_id == self.scope.mailbox
                        && r.client_id == draft.client
                        && r.revision == draft.revision
                        && r.content == draft.content
                        && !r.digest.is_empty()
                        && !r.connection_id.is_empty()
                }) {
                    self.generation += 1;
                    self.review = Some(review.clone());
                    cx.focus("mail-edit-review");
                } else {
                    self.error = Some("The preview changed. Review the saved draft again.".into());
                }
            }
        } else {
            if matches!(sent, Operation::Save { .. }) {
                self.changed = true;
            }
            self.error
                .get_or_insert_with(|| "Couldn’t verify the saved draft. Reopen it.".into());
        }
        if visible
            && !self.closing
            && matches!(
                sent,
                Operation::Open(_) | Operation::Status { .. } | Operation::Recovery { .. }
            )
        {
            if let Some(draft) = &self.draft {
                cx.focus(if draft.pending {
                    "mail-check-send"
                } else if draft.consumed {
                    "mail-write-back"
                } else {
                    "mail-write-body"
                });
            }
        }
        if visible
            && self.editable()
            && matches!(
                sent,
                Operation::Files {
                    change: FileChange::Remove(_),
                    ..
                }
            )
        {
            cx.focus("mail-attach");
        }
        let close = self.closing && !self.changed;
        self.closing = false;
        close
    }
}

impl Composer {
    fn event(&mut self, event: Event, service: &InboxService, cx: &mut Context<Action>) -> bool {
        match event {
            Event::Picked(generation, paths) if generation == self.generation && self.picking => {
                self.picking = false;
                if let Some(paths) = paths {
                    if !paths.is_empty() {
                        self.files_change(FileChange::Add(paths), service, cx);
                    }
                } else {
                    self.error =
                        Some("Couldn’t open the file chooser. Choose the files again.".into());
                }
                cx.focus("mail-attach");
            }
            _ if self.picking => {}
            Event::CloseReview(token)
                if token == self.generation && self.review.is_some() && self.can_leave() =>
            {
                return true
            }
            Event::Back if self.review.is_some() => {
                self.review = None;
                cx.focus("mail-write-body");
            }
            Event::Back if self.changed || matches!(self.pending, Some(Operation::Save { .. })) => {
                self.closing = true;
                self.submit(service, cx);
            }
            Event::Back if self.pending.is_none() => {
                if self.draft.is_some() && self.list.is_some() {
                    self.draft = None;
                    self.request(
                        Operation::List {
                            page: 0,
                            revision: None,
                        },
                        service,
                        cx,
                    );
                } else {
                    return true;
                }
            }
            Event::Update(index, text) if self.editable() => {
                let Some(draft) = &mut self.draft else {
                    return false;
                };
                let content = &mut draft.content;
                let target = match index {
                    0 => &mut content.to,
                    1 => &mut content.cc,
                    2 => &mut content.bcc,
                    3 if draft.reply.is_none() => &mut content.subject,
                    4 => &mut content.body,
                    _ => return false,
                };
                if text != *target {
                    *target = text;
                    self.changed = true;
                    draft.dirty = true;
                    self.submit(service, cx);
                }
            }
            Event::Retry if self.editable() => self.submit(service, cx),
            _ if self.pending.is_some() => {}
            Event::Attach(generation)
                if generation == self.generation && self.editable() && !self.changed =>
            {
                self.picking = cx.pick_files("Attach email files", move |paths| {
                    action(Event::Picked(generation, paths.ok()))
                });
                if !self.picking {
                    self.error = Some("Close the other file chooser and try again.".into());
                }
            }
            Event::Remove(generation, index, id)
                if self.generation == generation
                    && self.files.get(index).is_some_and(|f| f.id == id) =>
            {
                self.files_change(FileChange::Remove(id), service, cx);
            }
            Event::Recover(kind, id) => self.recover(kind, id, service, cx),
            Event::Review if self.reviewable() => {
                let Some(draft) = self.draft.as_ref() else {
                    return false;
                };
                let Some(local) = draft.local else {
                    return false;
                };
                if let Err(error) = draft.content.validate_send() {
                    self.error = Some(error.to_string());
                    return false;
                }
                self.request(
                    Operation::Review {
                        client: draft.client.clone(),
                        local,
                    },
                    service,
                    cx,
                );
            }
            Event::Approve(token) if token == self.generation => {
                let Some(draft) = self.draft.as_ref().filter(|d| !d.locked() && !d.dirty) else {
                    return false;
                };
                let Some(local) = draft.local else {
                    return false;
                };
                let Some(review) = self.review.take() else {
                    return false;
                };
                self.request(
                    Operation::Approve {
                        client: draft.client.clone(),
                        local,
                        revision: review.revision,
                        draft: review.draft_id,
                        connection: review.connection_id,
                        digest: review.digest,
                    },
                    service,
                    cx,
                );
                cx.focus("mail-write-back");
            }
            Event::Status => {
                let Some(draft) = self.draft.as_ref().filter(|d| d.pending) else {
                    return false;
                };
                let Some(local) = draft.local else {
                    return false;
                };
                self.request(
                    Operation::Status {
                        client: draft.client.clone(),
                        local,
                    },
                    service,
                    cx,
                );
            }
            Event::Open(id) if self.draft.is_none() => {
                if let Some(row) = self
                    .rows
                    .position(id)
                    .and_then(|i| self.list.as_ref()?.rows.get(i))
                {
                    self.request(Operation::Open(row.client.clone()), service, cx);
                }
            }
            Event::Page(next) if self.draft.is_none() => {
                if let Some(list) =
                    self.list
                        .as_ref()
                        .filter(|l| if next { l.more } else { l.page > 0 })
                {
                    self.request(
                        Operation::List {
                            page: if next { list.page + 1 } else { list.page - 1 },
                            revision: list.revision,
                        },
                        service,
                        cx,
                    );
                }
            }
            Event::Retry if self.draft.is_none() => {
                self.request(
                    Operation::List {
                        page: 0,
                        revision: None,
                    },
                    service,
                    cx,
                );
            }
            _ => {}
        }
        false
    }
}

impl Sidebar {
    pub(crate) fn mail_return(&self, focus: Key) -> Option<Action> {
        if self.dock.page != Page::Inbox
            || self.dock.open()
            || self.menu.is_some()
            || self.picker.is_some()
            || self.snooze.open()
            || self.details_modal()
            || self.panel.choosing_editor()
            || self
                .dictation()
                .is_some_and(crate::chat::Dictation::visible)
        {
            return None;
        }
        let composer = self.dock.inbox.composer.as_ref()?;
        match focus {
            "mail-write-to" | "mail-write-cc" | "mail-write-bcc" | "mail-write-subject"
            | "mail-write-body" | "mail-review"
                if composer.reviewable() =>
            {
                Some(action(Event::Review))
            }
            "mail-preview" | "mail-edit-review" | "mail-send"
                if composer.review.is_some() && composer.pending.is_none() =>
            {
                Some(action(Event::Approve(composer.generation)))
            }
            _ => None,
        }
    }
}

impl Inbox {
    pub(super) fn leave_composer(&mut self) {
        if let Some(composer) = &mut self.composer {
            composer.review = None;
            if composer.pending.is_some() {
                composer.closing = true;
            } else if !composer.changed || composer.unsaved() {
                self.retained.keep(composer);
                self.composer = None;
            }
        }
    }

    pub(super) fn compose(&mut self, event: Event, visible: bool, cx: &mut Context<Action>) {
        let Some(service) = &self.service else { return };
        if let Event::Start(scope, entry) = event {
            if !visible || self.composer.is_some() {
                return;
            }
            let Some((scope, account, reply, content)) = self.browse.begin(scope, entry) else {
                return;
            };
            let origin = match entry {
                Entry::Reply(true) => "mail-reply-all",
                Entry::Reply(false) => "mail-reply",
                Entry::New => "mail-new",
                Entry::Drafts => "mail-drafts",
            };
            self.compose_serial += 1;
            let mut composer = Composer {
                scope,
                account,
                origin,
                generation: self.compose_serial << 32,
                list: None,
                rows: Rows::default(),
                draft: None,
                review: None,
                pending: None,
                changed: false,
                error: None,
                closing: false,
                files: vec![],
                picking: false,
            };
            if matches!(entry, Entry::Drafts) {
                composer.request(
                    Operation::List {
                        page: 0,
                        revision: None,
                    },
                    service,
                    cx,
                );
                cx.focus("mail-write-back");
            } else {
                let reply_mode = reply.is_some();
                composer.draft = Some(Draft {
                    client: bruhs_models::Uuid::new_v4().to_string(),
                    local: None,
                    revision: 0,
                    reply,
                    content,
                    dirty: true,
                    pending: false,
                    consumed: false,
                    latest: None,
                });
                cx.focus(if reply_mode {
                    "mail-write-body"
                } else {
                    "mail-write-to"
                });
            }
            self.composer = Some(composer);
            return;
        }
        let Some(composer) = &mut self.composer else {
            return;
        };
        let close = match event {
            Event::Done(data) => {
                let closing = composer.closing;
                composer.finish(&data, &self.retained, service, cx, visible)
                    || ((closing || !visible) && composer.unsaved())
            }
            Event::Open(row) if visible && self.retained.reopen(composer, row, cx) => false,
            Event::Back if visible && composer.unsaved() => {
                self.retained.keep(composer);
                cx.announce("Unsaved changes kept in Drafts until you close the app.");
                if composer.list.is_some() {
                    composer.request(
                        Operation::List {
                            page: 0,
                            revision: None,
                        },
                        service,
                        cx,
                    );
                    false
                } else {
                    true
                }
            }
            other if visible => composer.event(other, service, cx),
            _ => false,
        };
        if close {
            self.retained.keep(composer);
            let origin = composer.origin;
            self.composer = None;
            if visible {
                if self.browse.needs_accounts() {
                    self.browse_event(browse::Change::Refresh, cx);
                } else {
                    cx.focus_first_available(vec![origin, "mail-back", "mail-refresh"]);
                }
            }
        }
    }
}
