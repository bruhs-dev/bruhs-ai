use super::*;
use bruhs_models::{
    connections::ServiceProvider,
    mail::{
        ConnectedMailThread, MailSyncResult, MailSyncSchedule, MailThreadsPage, MailboxesSnapshot,
    },
};
use std::{future::Future, pin::Pin};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InboxRequest {
    Compose(Box<mail::Request>),
    Mailboxes,
    MailCounts,
    Browse {
        host: String,
        mailbox: String,
        query: String,
        filter: bruhs_models::InboxFilter,
        page: u64,
    },
    Thread {
        host: String,
        mailbox: String,
        external: String,
    },
    ResolveMail {
        provider: ServiceProvider,
        mailbox: Option<String>,
    },
    SyncSaved {
        host: String,
        provider: ServiceProvider,
        connection: String,
        mailbox: Option<String>,
        restart: bool,
    },
    SetAutomatic {
        host: String,
        provider: ServiceProvider,
        mailbox: String,
        automatic: bool,
    },
    RemoveSaved {
        host: String,
        mailbox: String,
    },
    List,
    ListCalendars,
    Mail {
        provider: InboxProvider,
        reconnect: Option<String>,
        hint: Option<String>,
    },
    Calendar {
        hint: Option<String>,
    },
    Pause {
        account: String,
        paused: bool,
    },
    Show {
        id: String,
        enabled: bool,
    },
    Sync,
    SetMailboxAccess {
        mailbox_id: String,
        agent_id: String,
        granted: bool,
    },
    Disconnect {
        provider: InboxProvider,
        mail: Option<String>,
        calendar: Option<String>,
    },
}

#[derive(Default)]
pub struct InboxData {
    pub compose: Option<Box<mail::Result>>,
    pub mailboxes: Option<Arc<MailboxesSnapshot>>,
    pub page: Option<Arc<MailThreadsPage>>,
    pub removed_thread: bool,
    pub thread: Option<Arc<ConnectedMailThread>>,
    pub schedules: Vec<MailSyncSchedule>,
    pub synced: Option<MailSyncResult>,
    pub removed: bool,
    pub apps: Option<bruhs_models::apps::AppsListing>,
    pub access_error: Option<String>,
    pub mail: Option<Vec<ServiceConnection>>,
    pub google: Option<(Vec<GoogleCalendarSyncState>, Vec<Calendar>)>,
    pub disconnected: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct CalendarUpdates {
    pub events: Vec<CalendarSyncEvent>,
    pub unreadable: bool,
}

type Response = Pin<Box<dyn Future<Output = InboxData>>>;
type Batch = Pin<Box<dyn Future<Output = Option<CalendarUpdates>>>>;
type MailBatch = Pin<Box<dyn Future<Output = Option<Vec<mail::Update>>>>>;
pub(super) type Feed = Box<dyn Fn() -> MailBatch>;

pub struct InboxService {
    pub(super) subscribe: Option<Box<dyn Fn() -> Feed>>,
    pub(super) flush: Option<Box<dyn Fn(mail::Checkpoint)>>,
    pub(super) send: Box<dyn Fn(InboxRequest) -> Response>,
    pub(super) next: Option<Box<dyn Fn() -> Batch>>,
}

impl InboxService {
    pub fn new<F: Future<Output = InboxData> + 'static>(
        send: impl Fn(InboxRequest) -> F + 'static,
    ) -> Self {
        Self {
            send: Box::new(move |request| Box::pin(send(request))),
            next: None,
            subscribe: None,
            flush: None,
        }
    }

    pub fn with_draft_flush(mut self, flush: impl Fn(mail::Checkpoint) + 'static) -> Self {
        self.flush = Some(Box::new(flush));
        self
    }

    pub fn with_mail_events<N, F>(mut self, subscribe: impl Fn() -> N + 'static) -> Self
    where
        N: Fn() -> F + 'static,
        F: Future<Output = Option<Vec<mail::Update>>> + 'static,
    {
        self.subscribe = Some(Box::new(move || {
            let next = subscribe();
            Box::new(move || Box::pin(next()))
        }));
        self
    }

    pub fn with_events<F: Future<Output = Option<CalendarUpdates>> + 'static>(
        mut self,
        next: impl Fn() -> F + 'static,
    ) -> Self {
        self.next = Some(Box::new(move || Box::pin(next())));
        self
    }
}
