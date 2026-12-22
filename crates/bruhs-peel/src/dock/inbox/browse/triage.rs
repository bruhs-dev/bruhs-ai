use super::*;
use bruhs_models::{
    connections::{ConnectionState, ServiceProvider},
    mail::MailSyncSchedule,
};

#[cfg(test)]
mod tests;
mod view;

const WRITE: Key = "mail-operation";

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Sync(ServiceProvider),
    Restart,
    Stop,
    Automatic(bool),
    Ask,
    Cancel,
    Remove(u64),
}

#[derive(Default)]
pub(super) struct State {
    held: Option<Vec<String>>,
    schedules: Vec<MailSyncSchedule>,
    confirming: Option<u64>,
    pending: Option<Pending>,
    notice: Option<String>,
}

enum Pending {
    Sync(Sync),
    Automatic {
        host: String,
        mailbox: String,
        provider: ServiceProvider,
        requested: bool,
    },
    Remove {
        host: String,
        mailbox: String,
    },
}

struct Sync {
    host: String,
    provider: ServiceProvider,
    mailbox: Option<String>,
    known: Vec<String>,
    connection: Option<String>,
    restart: bool,
    stop: bool,
    updated: usize,
}

impl Sync {
    fn authorize(&mut self, rows: &[ServiceConnection]) -> bool {
        let connection = rows
            .iter()
            .filter(|row| {
                row.state == ConnectionState::Connected
                    && row.provider == self.provider
                    && row.id.as_ref().is_some_and(|id| !id.is_empty())
                    && self
                        .mailbox
                        .as_ref()
                        .is_none_or(|id| row.mailbox_id.as_ref() == Some(id))
            })
            .min_by_key(|row| {
                row.mailbox_id
                    .as_ref()
                    .is_some_and(|id| self.known.contains(id))
            });
        let Some(connection) = connection else {
            return false;
        };
        self.mailbox.clone_from(&connection.mailbox_id);
        self.connection.clone_from(&connection.id);
        true
    }

    fn page(&self) -> InboxRequest {
        InboxRequest::SyncSaved {
            host: self.host.clone(),
            provider: self.provider,
            mailbox: self.mailbox.clone(),
            connection: self.connection.clone().expect("authorized sync"),
            restart: self.restart,
        }
    }
}

impl State {
    pub(super) fn received(&mut self, data: &InboxData) {
        self.held = data.mail.as_ref().map(|rows| {
            rows.iter()
                .filter(|row| row.id.is_some())
                .filter_map(|row| row.mailbox_id.clone())
                .collect()
        });
        self.schedules.clone_from(&data.schedules);
        self.confirming = None;
    }

    pub(super) fn leave(&mut self) -> Self {
        let notice = self.pending.as_ref().and_then(|_| self.notice.take());
        Self {
            pending: self.pending.take(),
            notice,
            ..Default::default()
        }
    }
}

fn dispatch(service: &InboxService, request: InboxRequest, cx: &mut Context<Action>) {
    let reply = (service.send)(request);
    cx.local(WRITE, async move {
        edit(Edit::MailFinished(Arc::new(reply.await)))
    });
}

impl Browse {
    fn scope(&self) -> u64 {
        self.accounts
            .items()
            .get(self.account)
            .map_or(self.next_id, |item| item.id)
    }

    fn schedule(&self) -> Option<&MailSyncSchedule> {
        let account = self.mailbox()?;
        self.triage
            .schedules
            .iter()
            .find(|row| row.mailbox_id == account.mailbox_id && row.provider == account.provider)
    }

    fn removable(&self) -> bool {
        self.mailbox().is_some_and(|row| {
            self.triage
                .held
                .as_ref()
                .is_some_and(|held| !held.contains(&row.mailbox_id))
        })
    }

    pub(super) fn can_switch_account(&self) -> bool {
        !matches!(self.triage.pending, Some(Pending::Sync(_)))
    }

    pub(super) fn dismiss_question(&mut self) {
        self.triage.confirming = None;
    }

    pub(super) fn manage(
        &mut self,
        scope: u64,
        command: Command,
        service: &InboxService,
        cx: &mut Context<Action>,
    ) {
        if let Command::Stop = command {
            if let Some(Pending::Sync(sync)) = &mut self.triage.pending {
                sync.stop = true;
                self.triage.notice = Some("Stopping after the current page is saved…".into());
            }
            return;
        }
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if scope != self.scope() || self.triage.pending.is_some() || self.request.is_some() {
            return;
        }
        let host = snapshot.host_id.clone();
        let account = self.mailbox();
        let (pending, request, notice) = match command {
            Command::Sync(_) | Command::Restart => {
                let provider = match command {
                    Command::Sync(p) => p,
                    _ => {
                        let Some(row) = account else { return };
                        row.provider
                    }
                };
                if !matches!(provider, ServiceProvider::Gmail | ServiceProvider::Outlook) {
                    return;
                }
                let mailbox = account
                    .filter(|m| m.provider == provider)
                    .map(|m| m.mailbox_id.clone());
                let known = snapshot
                    .mailboxes
                    .iter()
                    .filter(|m| m.provider == provider)
                    .map(|m| m.mailbox_id.clone())
                    .collect();
                let sync = Sync {
                    host,
                    provider,
                    mailbox: mailbox.clone(),
                    known,
                    connection: None,
                    restart: matches!(command, Command::Restart),
                    stop: false,
                    updated: 0,
                };
                (
                    Pending::Sync(sync),
                    InboxRequest::ResolveMail { provider, mailbox },
                    format!("Connecting to {}…", provider.name()),
                )
            }
            Command::Automatic(requested) => {
                let Some(schedule) = self.schedule().filter(|row| row.automatic != requested)
                else {
                    return;
                };
                let provider = schedule.provider;
                let mailbox = schedule.mailbox_id.clone();
                (
                    Pending::Automatic {
                        host: host.clone(),
                        mailbox: mailbox.clone(),
                        provider,
                        requested,
                    },
                    InboxRequest::SetAutomatic {
                        host,
                        mailbox,
                        provider,
                        automatic: requested,
                    },
                    "Saving automatic checks…".into(),
                )
            }
            Command::Ask if self.removable() => {
                self.next_id += 1;
                self.triage.confirming = Some(self.next_id);
                cx.focus("mail-keep");
                return;
            }
            Command::Cancel => {
                self.dismiss_question();
                cx.focus("mail-remove");
                return;
            }
            Command::Remove(token) if self.removable() && self.triage.confirming == Some(token) => {
                let Some(row) = account else { return };
                let mailbox = row.mailbox_id.clone();
                (
                    Pending::Remove {
                        host: host.clone(),
                        mailbox: mailbox.clone(),
                    },
                    InboxRequest::RemoveSaved { host, mailbox },
                    "Removing saved mail and drafts…".into(),
                )
            }
            _ => return,
        };
        self.dismiss_question();
        self.triage.pending = Some(pending);
        self.triage.notice = Some(notice);
        cx.focus(if matches!(self.triage.pending, Some(Pending::Sync(_))) {
            "mail-stop"
        } else {
            REFRESH
        });
        dispatch(service, request, cx);
    }

    fn finish(&mut self, data: &InboxData, service: &InboxService, cx: &mut Context<Action>) {
        let Some(operation) = self.triage.pending.take() else {
            return;
        };
        let host = match &operation {
            Pending::Sync(sync) => &sync.host,
            Pending::Automatic { host, .. } | Pending::Remove { host, .. } => host,
        };
        let visible = self.snapshot.as_ref().is_some_and(|s| &s.host_id == host);
        if self.snapshot.is_some() && !visible {
            self.triage.notice = Some("The server changed. Refresh and try again.".into());
            return;
        }
        let mut refresh = !matches!(operation, Pending::Sync(_)) || data.error.is_none();
        let mut notice = data.error.clone();
        match operation {
            Pending::Sync(mut sync) if notice.is_none() => {
                let mut done = false;
                if sync.connection.is_none() {
                    if !sync.authorize(data.mail.as_deref().unwrap_or_default()) {
                        notice = Some(format!(
                            "Connect {} in Accounts, then try again.",
                            sync.provider.name()
                        ));
                    }
                } else if let Some(page) = data.synced.as_ref().filter(|p| {
                    p.host_id == sync.host
                        && !p.mailbox_id.is_empty()
                        && sync.mailbox.as_ref().is_none_or(|id| *id == p.mailbox_id)
                }) {
                    sync.updated = sync.updated.saturating_add(page.threads_updated);
                    sync.mailbox = Some(page.mailbox_id.clone());
                    sync.restart = false;
                    done = page.caught_up;
                } else {
                    notice = Some("The server or mailbox changed. Refresh and try again.".into());
                }
                if notice.is_none() {
                    if done {
                        notice = Some(format!(
                            "{} sync finished. {} threads updated.",
                            sync.provider.name(),
                            sync.updated
                        ));
                    } else if sync.stop {
                        notice =
                            Some("Sync stopped. Saved pages will be used when you resume.".into());
                    } else {
                        self.triage.notice = Some(format!(
                            "Syncing {}. {} threads saved so far.",
                            sync.provider.name(),
                            sync.updated
                        ));
                        dispatch(service, sync.page(), cx);
                        self.triage.pending = Some(Pending::Sync(sync));
                        return;
                    }
                }
                if visible && self.mailbox().is_none() {
                    self.preferred = sync.mailbox;
                }
            }
            Pending::Automatic {
                mailbox, provider, ..
            } if notice.is_none() => {
                if let Some(saved) = data
                    .schedules
                    .iter()
                    .find(|r| r.mailbox_id == mailbox && r.provider == provider)
                {
                    if let Some(previous) = self
                        .triage
                        .schedules
                        .iter_mut()
                        .find(|r| r.mailbox_id == mailbox && r.provider == provider)
                    {
                        previous.clone_from(saved);
                    }
                    refresh = false;
                } else {
                    notice =
                        Some("Couldn’t verify automatic checks. Refresh and try again.".into());
                }
            }
            Pending::Remove { mailbox, .. } if data.removed => {
                if visible && self.mailbox().is_some_and(|m| m.mailbox_id == mailbox) {
                    self.clear_detail();
                    self.page = None;
                    self.rows = Rows::default();
                    self.snapshot = None;
                    self.accounts = Rows::default();
                }
                notice.get_or_insert_with(|| {
                    "Saved mail and drafts removed from this computer.".into()
                });
            }
            _ => {}
        }
        self.triage.notice = notice;
        if visible && refresh {
            self.send(service, InboxRequest::Mailboxes, cx);
        }
        if visible && cx.focused() == Some("mail-stop") {
            cx.focus(REFRESH);
        }
    }
}

impl Inbox {
    pub(in crate::dock::inbox) fn mail_finished(
        &mut self,
        data: &InboxData,
        cx: &mut Context<Action>,
    ) {
        if let Some(service) = &self.service {
            if let Some(Pending::Remove { host, mailbox }) = &self.browse.triage.pending {
                if data.removed {
                    self.retained.forget(host, mailbox);
                }
            }
            self.browse.finish(data, service, cx);
        }
    }
}

impl Browse {
    pub(in crate::dock::inbox) fn needs_accounts(&self) -> bool {
        self.snapshot.is_none()
    }

    fn compose_scope(&self, entry: mail::Entry) -> u64 {
        if self.selected.is_some() || matches!(entry, mail::Entry::Reply(_)) {
            self.reply_scope
        } else {
            self.scope()
        }
    }

    pub(in crate::dock::inbox) fn begin(
        &self,
        scope: u64,
        entry: mail::Entry,
    ) -> Option<(
        mail::Scope,
        String,
        Option<bruhs_models::mail::MailReplyTarget>,
        bruhs_models::mail::MailComposeContent,
    )> {
        use bruhs_models::mail::{reply_content, MailComposeContent, MailReplyTarget};
        if scope != self.compose_scope(entry)
            || matches!(entry, mail::Entry::Reply(_))
                && (self.live.removed || self.selected.is_none())
            || self.request.is_some()
            || self.triage.pending.is_some()
            || self.triage.confirming.is_some()
        {
            return None;
        }
        let account = self.mailbox()?;
        let scope = mail::Scope {
            host: self.snapshot.as_ref()?.host_id.clone(),
            mailbox: account.mailbox_id.clone(),
            provider: account.provider,
        };
        let mut reply = None;
        let mut content = MailComposeContent::default();
        if let mail::Entry::Reply(all) = entry {
            let thread = self.thread.as_ref()?;
            let message = thread.conversation.messages.get(self.index)?;
            let detail = self.detail()?;
            content = reply_content(detail, message.direction, &account.account_label, all);
            reply = Some(MailReplyTarget {
                external_thread_id: thread.connected_mail.external_thread_id.clone(),
                message_id: message.id.clone(),
            });
        }
        Some((scope, account.account_label.clone(), reply, content))
    }

    pub(super) fn compose_controls(&self, parts: &mut Vec<View<Action>>, reply: bool) {
        if self.mailbox().is_none() || self.triage.confirming.is_some() {
            return;
        }
        let entry = |key, title: &'static str, kind| {
            button(
                key,
                title,
                mail::action(mail::Event::Start(self.compose_scope(kind), kind)),
            )
            .control_style(chrome::plain())
            .enabled(self.triage.pending.is_none() && self.request.is_none())
        };
        if !reply {
            parts.push(
                row([
                    entry("mail-new", "New email", mail::Entry::New),
                    entry("mail-drafts", "Drafts", mail::Entry::Drafts),
                ])
                .height(32),
            );
        } else if !self.live.removed && self.detail().is_some() {
            parts.push(
                row([
                    entry("mail-reply", "Reply", mail::Entry::Reply(false)),
                    entry("mail-reply-all", "Reply all", mail::Entry::Reply(true)),
                ])
                .height(32),
            );
        }
    }
}
