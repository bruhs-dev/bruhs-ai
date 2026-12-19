use super::*;
use bruhs_models::{
    calendar::sync::{
        delete_google_event, google_account_of_calendar, merge_google_calendars,
        upsert_google_event,
    },
    connections::ServiceConnection,
    inbox_accounts::*,
    time::{format_relative_ms, RelativeTimeStyle},
    Calendar, CalendarEvent, CalendarSyncEvent, EpochMs, GoogleCalendarSyncState,
};
use std::{future::Future, pin::Pin, sync::Arc};

mod access;
mod overview;

const JOB: Key = "inbox-account-request";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InboxRequest {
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
pub struct InboxService {
    send: Box<dyn Fn(InboxRequest) -> Response>,
    next: Option<Box<dyn Fn() -> Batch>>,
}

impl InboxService {
    pub fn new<F: Future<Output = InboxData> + 'static>(
        send: impl Fn(InboxRequest) -> F + 'static,
    ) -> Self {
        Self {
            send: Box::new(move |request| Box::pin(send(request))),
            next: None,
        }
    }

    pub fn with_events<F: Future<Output = Option<CalendarUpdates>> + 'static>(
        mut self,
        next: impl Fn() -> F + 'static,
    ) -> Self {
        self.next = Some(Box::new(move || Box::pin(next())));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Edit {
    Open(Key),
    Add,
    SignIn(InboxProvider),
    Pick(u64),
    Overview(u64, Option<bool>),
    Access(u64),
    Grant(u64, Option<bool>),
    Calendar,
    Reconnect,
    Confirm,
    MailOnly,
    Keep,
    Disconnect,
    Refresh,
    Sync,
    Toggle(u64, Option<bool>),
    Cancel,
    Received(Arc<InboxData>),
    Events(Option<Arc<CalendarUpdates>>),
}

pub(super) fn message(key: Key, text: impl Into<peel::Caption>) -> View<Action> {
    label(key, text).control_style(ControlStyle {
        text: appearance::theme().body,
        wrap_label: true,
        ..Default::default()
    })
}

fn edit(value: Edit) -> Action {
    action(Event::Inbox(value))
}

pub(super) fn open(origin: Key) -> Action {
    edit(Edit::Open(origin))
}

#[derive(Default, PartialEq, Eq)]
enum Work {
    #[default]
    Idle,
    Loading,
    Browser,
    Updating,
}

#[derive(Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CalendarSources {
    calendars: Vec<Calendar>,
    paused: Vec<String>,
}

impl CalendarSources {
    pub(crate) fn is_empty(&self) -> bool {
        self.calendars.is_empty() && self.paused.is_empty()
    }
}

#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) sources: Arc<CalendarSources>,
    pub(crate) service: Option<InboxService>,
    work: Work,
    listening: bool,
    missed_updates: bool,
    reload: bool,
    error: Option<String>,
    mail: Vec<ServiceConnection>,
    google: Vec<GoogleCalendarSyncState>,
    calendars: Vec<Calendar>,
    accounts: Vec<InboxAccount>,
    overview: overview::Overview,
    account_rows: Rows,
    rail_rows: Rows,
    selected_calendars: Rows,
    access: access::Access,
    selected: usize,
    generation: u64,
    adding: bool,
    signing_in: Option<InboxProvider>,
    confirming: Option<(Key, InboxRequest)>,
}

fn mail_id(account: &InboxAccount) -> Option<&str> {
    account.mail.as_ref()?.id.as_deref()
}

fn calendar_id(account: &InboxAccount) -> Option<&str> {
    Some(account.calendar.as_ref()?.account_id())
}

fn same_account(a: &InboxAccount, b: &InboxAccount) -> bool {
    a.key() == b.key() && mail_id(a) == mail_id(b) && calendar_id(a) == calendar_id(b)
}

impl Inbox {
    pub(crate) fn restore(
        &mut self,
        sources: Arc<CalendarSources>,
        agenda: &mut super::agenda::Agenda,
    ) {
        self.google = sources
            .paused
            .iter()
            .map(|id| {
                let mut state = GoogleCalendarSyncState::default().with_account(id);
                state.paused = true;
                state
            })
            .collect();
        self.calendars.clone_from(&sources.calendars);
        self.sources = sources;
        self.reindex();
        agenda.project_provider(&self.calendars, &self.google);
    }

    fn update_sources(&mut self) -> bool {
        let mut copy = self.calendars.clone();
        for calendar in &mut copy {
            calendar.provider_id = None;
            calendar.last_synced_at = None;
        }
        let paused = self
            .google
            .iter()
            .filter(|s| s.paused)
            .map(|s| s.account_id().to_owned())
            .collect();
        let next = CalendarSources {
            calendars: copy,
            paused,
        };
        if *self.sources == next {
            return false;
        }
        self.sources = Arc::new(next);
        true
    }
    fn send(&mut self, request: InboxRequest, cx: &mut Context<Action>) {
        let Some(service) = &self.service else { return };
        if self.work != Work::Idle {
            return;
        }
        if !matches!(request, InboxRequest::SetMailboxAccess { .. }) {
            self.error = None;
        }
        self.work = match &request {
            InboxRequest::List | InboxRequest::ListCalendars => Work::Loading,
            InboxRequest::Mail { .. } | InboxRequest::Calendar { .. } => Work::Browser,
            _ => Work::Updating,
        };
        let reply = (service.send)(request);
        cx.local(
            JOB,
            async move { edit(Edit::Received(Arc::new(reply.await))) },
        );
    }

    pub(super) fn refresh(&mut self, settings: bool, cx: &mut Context<Action>) {
        if !self.listening {
            self.listen(cx);
        }
        self.send(
            if settings {
                InboxRequest::List
            } else {
                InboxRequest::ListCalendars
            },
            cx,
        );
    }

    fn listen(&mut self, cx: &mut Context<Action>) {
        let Some(next) = self.service.as_ref().and_then(|s| s.next.as_ref()) else {
            return;
        };
        self.listening = true;
        let receive = next();
        cx.local("inbox-calendar-events", async move {
            edit(Edit::Events(receive.await.map(Arc::new)))
        });
    }

    fn forget(&mut self, account: Option<&str>, events: &mut Arc<Vec<CalendarEvent>>) {
        let Some(id) = account else {
            self.google.clear();
            self.calendars.clear();
            *events = Arc::default();
            return;
        };
        Arc::make_mut(events).retain(|event| {
            google_account_of_calendar(&self.calendars, event.calendar_id.as_deref()) != id
        });
        self.calendars
            .retain(|c| bruhs_models::google_account(c.account.as_deref()) != id);
        self.google.retain(|state| state.account_id() != id);
    }

    fn apply_batch(
        &mut self,
        batch: &[CalendarSyncEvent],
        events: &mut Arc<Vec<CalendarEvent>>,
    ) -> (bool, bool) {
        let mut changed = false;
        let mut accounts = false;
        let mut status_changed = false;
        for event in batch {
            match event {
                CalendarSyncEvent::Disconnected { account } => {
                    self.forget(account.as_deref(), events);
                    accounts = true;
                    changed = true;
                    self.reload |= self.work != Work::Idle;
                }
                CalendarSyncEvent::EventUpserted { event } => {
                    upsert_google_event(
                        Arc::make_mut(events),
                        &self.calendars,
                        event.as_ref().clone(),
                    );
                    changed = true;
                }
                CalendarSyncEvent::EventDeleted {
                    calendar_id,
                    google_event_id,
                } => {
                    delete_google_event(
                        Arc::make_mut(events),
                        &self.calendars,
                        google_event_id,
                        calendar_id.as_deref(),
                    );
                    changed = true;
                }
                CalendarSyncEvent::CalendarsRefreshed { calendars, account } => {
                    merge_google_calendars(
                        &mut self.calendars,
                        calendars.clone(),
                        account.as_deref(),
                    );
                    accounts = true;
                    self.reload |= self.work != Work::Idle
                        || account
                            .as_ref()
                            .is_some_and(|id| !self.google.iter().any(|s| s.account_id() == id));
                }
                CalendarSyncEvent::StreamOpened => {}
                status => {
                    if status
                        .account()
                        .is_some_and(|id| !self.google.iter().any(|s| s.account_id() == id))
                    {
                        self.reload = true;
                    }
                    for state in &mut self.google {
                        state.apply_status(status);
                    }
                    for account in &mut self.accounts {
                        if let Some(calendar) = &mut account.calendar {
                            let before = (calendar.last_synced_at, calendar.last_error.is_some());
                            calendar.apply_status(status);
                            status_changed |=
                                before != (calendar.last_synced_at, calendar.last_error.is_some());
                        }
                    }
                }
            }
        }
        if accounts {
            self.reindex();
        } else if status_changed {
            self.refresh_overview();
        }
        (changed, accounts)
    }

    fn reindex(&mut self) {
        self.calendars
            .sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.name.cmp(&b.name)));
        let previous = self.accounts.get(self.selected);
        let next = inbox_accounts(&self.mail, &self.google);
        let exact = previous.and_then(|a| next.iter().position(|b| same_account(a, b)));
        if exact.is_none() {
            self.overview.cursor = None;
            self.confirming = None;
        }
        self.selected = exact
            .or_else(|| {
                let a = previous?;
                next.iter().position(|b| {
                    a.provider == b.provider
                        && (mail_id(a).is_some_and(|id| Some(id) == mail_id(b))
                            || calendar_id(a).is_some_and(|id| Some(id) == calendar_id(b)))
                })
            })
            .unwrap_or_default();
        self.accounts = next;
        self.access.select(self.accounts.get(self.selected));
        self.generation = self
            .generation
            .checked_add(1)
            .expect("account generations exhausted");
        self.account_rows = Rows::new(self.accounts.iter().enumerate().map(|(i, a)| {
            Item::new(self.row_id(i), a.address.as_str()).trailing(a.provider.name())
        }))
        .expect("unique accounts");
        self.rail_rows = Rows::new(
            self.calendars
                .iter()
                .enumerate()
                .map(|(i, c)| overview::calendar_item(self.row_id(i), c)),
        )
        .expect("unique calendars");
        self.select_calendars();
        self.refresh_overview();
    }

    fn refresh_overview(&mut self) {
        self.overview
            .rebuild(&self.accounts, &self.calendars, &self.access, self.selected);
    }

    fn select_calendars(&mut self) {
        let Some(state) = self
            .accounts
            .get(self.selected)
            .and_then(|a| a.calendar.as_ref())
            .filter(|c| !c.paused)
        else {
            self.selected_calendars = Rows::default();
            return;
        };
        self.selected_calendars = Rows::new(
            self.rail_rows
                .items()
                .iter()
                .zip(&self.calendars)
                .filter(|(_, c)| {
                    bruhs_models::google_account(c.account.as_deref()) == state.account_id()
                })
                .map(|(row, calendar)| {
                    if calendar.primary {
                        row.clone().trailing(PRIMARY_CALENDAR)
                    } else {
                        row.clone()
                    }
                }),
        )
        .expect("unique calendar subset");
    }

    fn receive(&mut self, data: &InboxData) {
        self.work = Work::Idle;
        if self
            .access
            .receive(data, data.mail.as_ref() == Some(&self.mail))
        {
            self.refresh_overview();
            return;
        }
        self.error.clone_from(&data.error);
        if let Some(mail) = &data.mail {
            self.mail.clone_from(mail);
        }
        if let Some((google, calendars)) = data.google.as_ref().filter(|_| !self.reload) {
            self.google.clone_from(google);
            self.calendars.clone_from(calendars);
        }
        self.reindex();
    }

    pub(super) fn has_calendars(&self) -> bool {
        !self.calendars.is_empty()
    }

    fn row_id(&self, index: usize) -> u64 {
        (self.generation << 32) | u64::try_from(index).expect("account index")
    }

    fn index(&self, id: u64) -> Option<usize> {
        (id >> 32 == self.generation)
            .then(|| usize::try_from(id & u64::from(u32::MAX)).ok())
            .flatten()
    }

    pub(super) fn issue(&self) -> Option<&str> {
        self.error.as_deref().or(self
            .missed_updates
            .then_some("Calendar may be out of date. Update Bruhs and its server."))
    }

    pub(super) fn rail(&self) -> View<Action> {
        if !self.has_calendars() {
            let color = if appearance::theme().dark {
                0xa1cbff
            } else {
                0x214d7c
            };
            return row([button(
                "calendar-connect",
                "Connect Google Calendar",
                open("calendar-connect"),
            )
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(color)),
                    size: 11,
                    ..appearance::small_label()
                },
                leading: true,
                accessibility_label: Some("Connect Google Calendar in Settings".into()),
                ..Default::default()
            })])
            .padding_xy(8, 0)
            .height(24);
        }
        Self::switches("calendar-accounts", &self.rail_rows)
            .height(u16::try_from(self.calendars.len().min(4)).unwrap_or(4) * 36)
    }

    fn switches(key: Key, rows: &Rows) -> View<Action> {
        list_box(key, "Google calendars", rows.clone(), |id| {
            edit(Edit::Toggle(id, None))
        })
        .on_check(|id, on| edit(Edit::Toggle(id, Some(on))))
    }

    fn sign_in_origin(&self) -> Key {
        if self.signing_in == Some(InboxProvider::Microsoft) {
            "inbox-microsoft"
        } else {
            "inbox-google"
        }
    }

    pub(super) fn back(&mut self, cx: &mut Context<Action>) -> bool {
        if self.access.close() {
            if self.overview.details {
                cx.focus("inbox-access");
            } else {
                self.overview.cursor = Some(overview::Target::Access);
                self.refresh_overview();
                self.overview
                    .restore(self.selected, overview::Target::Access, cx);
            }
            return true;
        }
        if let Some((origin, _)) = self.confirming.take() {
            if self.overview.details {
                cx.focus(origin);
            } else {
                self.overview
                    .restore(self.selected, overview::Target::Mail, cx);
            }
            return true;
        }
        if std::mem::take(&mut self.adding) {
            cx.focus("inbox-add");
            return true;
        }
        if self.work == Work::Browser {
            cx.cancel(JOB);
            self.work = Work::Idle;
        }
        if std::mem::take(&mut self.overview.details) {
            self.overview
                .restore(self.selected, overview::Target::Manage, cx);
            return true;
        }
        false
    }

    pub(super) fn view(&self, height: f64) -> View<Action> {
        if self.service.is_none() {
            return column([message(
                "inbox-unavailable",
                "Account connections are unavailable in this window.",
            )
            .height(64)]);
        }
        if self.adding {
            return column(InboxProvider::ALL.map(|provider| {
                button(
                    if provider == InboxProvider::Google {
                        "inbox-google"
                    } else {
                        "inbox-microsoft"
                    },
                    add_provider_account(provider),
                    edit(Edit::SignIn(provider)),
                )
                .height(42)
            }))
            .gap(8);
        }
        let idle = self.work == Work::Idle;
        if self.overview.details || !self.access.inline() {
            if let Some(panel) = self.access.panel(idle) {
                return panel;
            }
        }
        let mut body = Vec::new();
        let empty = self.accounts.is_empty();
        if self.overview.details && !empty {
            body.push(button("inbox-back", "‹  Accounts", action(Event::Close)).height(28));
        }
        if !empty {
            body.push(
                row([
                    label("inbox-description", INBOX_ACCOUNTS),
                    button("inbox-refresh", "Refresh", edit(Edit::Refresh))
                        .enabled(idle)
                        .width(86),
                    button("inbox-add", INBOX_ADD_ACCOUNT, edit(Edit::Add))
                        .enabled(idle)
                        .width(148),
                ])
                .height(36)
                .gap(8),
            );
        }
        match self.work {
            Work::Loading => body.push(label("inbox-status", INBOX_LOADING).height(32)),
            Work::Updating => body.push(label("inbox-status", "Updating accounts…").height(32)),
            Work::Browser => body.push(
                row([
                    label(
                        "inbox-status",
                        "Waiting for you to sign in through your browser…",
                    ),
                    button("inbox-cancel", "Cancel", edit(Edit::Cancel)).width(92),
                ])
                .height(38),
            ),
            Work::Idle => {}
        }
        if let Some(error) = self.issue() {
            body.push(message("inbox-error", error).height(50));
        }
        if let Some(account) = self.accounts.get(self.selected) {
            if let Some((_, InboxRequest::Disconnect { mail, calendar, .. })) = &self.confirming {
                return column([
                    message(
                        "inbox-question",
                        disconnect_account_confirm(
                            &account.address,
                            mail.is_some(),
                            calendar.is_some(),
                        ),
                    )
                    .height(112),
                    row([
                        button("inbox-keep", "Keep", edit(Edit::Keep)),
                        button("inbox-confirm", DISCONNECT_ACCOUNT, edit(Edit::Disconnect)),
                    ])
                    .height(42)
                    .gap(8),
                ])
                .gap(8);
            }
            if !self.overview.details {
                if self.access.inline() {
                    if let Some(error) = self.access.inline_error() {
                        body.push(message("inbox-access-error", error).height(60));
                    }
                }
                body.push(column([self.overview.list(self.selected)]));
                return column(body).gap(8);
            }
            let rows = self.account_rows.clone();
            body.push(
                list_box("inbox-accounts", INBOX_ACCOUNTS, rows, |id| {
                    edit(Edit::Pick(id))
                })
                .initial_selection(self.row_id(self.selected))
                .height(96),
            );
            body.push(heading("inbox-address", account.address.clone()).height(30));
            body.push(
                row([
                    button(
                        "inbox-mail",
                        if account.mail.is_some() {
                            RECONNECT_MAIL
                        } else {
                            "Connect mail"
                        },
                        edit(Edit::Reconnect),
                    )
                    .enabled(idle),
                    button("inbox-disconnect", DISCONNECT_ACCOUNT, edit(Edit::Confirm))
                        .enabled(idle),
                ])
                .height(36)
                .gap(8),
            );
            if let Some(mail) = &account.mail {
                let status = match mail.state {
                    bruhs_models::connections::ConnectionState::Unavailable => MAIL_KEYCHAIN,
                    _ if mail_needs_attention(mail) => MAIL_NEEDS_SIGN_IN,
                    _ => "Mail connected",
                };
                body.push(
                    row([
                        label("inbox-mail-status", status),
                        button("inbox-mail-off", "Disconnect mail", edit(Edit::MailOnly))
                            .enabled(idle && mail.id.is_some()),
                    ])
                    .height(32)
                    .gap(8),
                );
            }
            if let Some(button) = self.access.button(idle) {
                body.push(button);
            }
            if account.provider.has_calendar() {
                let text = match &account.calendar {
                    None => "Connect Calendar",
                    Some(c) if c.paused => "Resume Calendar",
                    _ => "Pause Calendar",
                };
                body.push(
                    row([
                        button("inbox-calendar", text, edit(Edit::Calendar)).enabled(idle),
                        button("inbox-sync", SYNC_CALENDAR, edit(Edit::Sync))
                            .enabled(idle && account.calendar.is_some()),
                    ])
                    .height(36)
                    .gap(8),
                );
                if let Some(c) = &account.calendar {
                    let status = overview::calendar_status(c);
                    body.push(label("inbox-calendar-status", status).height(30));
                    if !self.selected_calendars.items().is_empty() {
                        body.push(
                            Self::switches("inbox-calendars", &self.selected_calendars)
                                .flex_basis(76),
                        );
                    }
                }
            }
        } else if idle {
            body.push(heading("inbox-empty", "Connect Gmail or Outlook").height(32));
            body.push(message("inbox-hint", "Google accounts can also sync calendars.").height(40));
            body.push(
                row([
                    button(
                        "inbox-google",
                        add_provider_account(InboxProvider::Google),
                        edit(Edit::SignIn(InboxProvider::Google)),
                    ),
                    button(
                        "inbox-microsoft",
                        add_provider_account(InboxProvider::Microsoft),
                        edit(Edit::SignIn(InboxProvider::Microsoft)),
                    ),
                ])
                .height(38)
                .gap(8),
            );
            body.push(button("inbox-refresh", "Refresh", edit(Edit::Refresh)).height(34));
        }
        column(body).gap(if height < 520. { 4 } else { 8 })
    }
}

impl Sidebar {
    pub(super) fn edit_inbox(&mut self, change: Edit, cx: &mut Context<Action>) {
        let inbox = &mut self.dock.inbox;
        let opened = matches!(self.dock.overlay, Overlay::Inbox(_));
        let restore_focus = opened && !self.dock.settings.expanded;
        match change {
            Edit::Open(key) => {
                inbox.overview.details = false;
                inbox.overview.cursor = None;
                self.dock.settings = Default::default();
                self.dock.overlay = Overlay::Inbox(key);
                if inbox.work == Work::Loading {
                    cx.cancel(JOB);
                    inbox.work = Work::Idle;
                }
                if inbox.work == Work::Idle {
                    inbox.refresh(true, cx);
                } else {
                    inbox.reload = true;
                }
                cx.focus("settings-close");
            }
            Edit::Received(data) => {
                let browser = inbox.work == Work::Browser;
                let was_access = inbox.access.open;
                if let Some(id) = data.disconnected.as_deref() {
                    inbox.forget(Some(id), &mut self.dock.agenda.google_events);
                }
                inbox.receive(&data);
                if std::mem::take(&mut inbox.reload) {
                    inbox.refresh(opened, cx);
                }
                let filters_changed = inbox.update_sources();
                if filters_changed || data.disconnected.is_some() {
                    self.dock
                        .agenda
                        .project_provider(&inbox.calendars, &inbox.google);
                    if self.dock.page == Page::Calendar {
                        self.dock.agenda.refresh(false, &self.dock.board.items);
                    }
                }
                if restore_focus && was_access && (inbox.overview.details || !inbox.access.inline())
                {
                    inbox.access.restore_focus(cx);
                }
                if restore_focus && browser {
                    cx.focus(if inbox.accounts.is_empty() {
                        inbox.sign_in_origin()
                    } else if inbox.overview.details {
                        "inbox-accounts"
                    } else {
                        overview::LIST
                    });
                }
                if filters_changed || data.disconnected.is_some() {
                    self.schedule_checkpoint(cx, false);
                }
            }
            Edit::Events(batch) => {
                let Some(batch) = batch else {
                    inbox.listening = false;
                    return;
                };
                inbox.missed_updates |= batch.unreadable;
                let confirming = inbox.confirming.is_some();
                let (changed, accounts) =
                    inbox.apply_batch(&batch.events, &mut self.dock.agenda.google_events);
                if restore_focus && confirming && inbox.confirming.is_none() {
                    cx.focus("settings-close");
                }
                inbox.listen(cx);
                if inbox.work == Work::Idle && std::mem::take(&mut inbox.reload) {
                    inbox.refresh(opened, cx);
                }
                let filters_changed = accounts && inbox.update_sources();
                if changed || filters_changed {
                    self.dock
                        .agenda
                        .project_provider(&inbox.calendars, &inbox.google);
                    if self.dock.page == Page::Calendar {
                        self.dock.agenda.refresh(false, &self.dock.board.items);
                    }
                }
                if changed || filters_changed {
                    self.schedule_checkpoint(cx, false);
                }
            }
            Edit::Toggle(id, on)
                if (opened
                    && !inbox.access.open
                    && inbox.selected_calendars.position(id).is_some()
                    && inbox.confirming.is_none()
                    && !inbox.adding)
                    || (matches!(self.dock.overlay, Overlay::Closed)
                        && self.dock.page == Page::Calendar) =>
            {
                if let Some(c) = inbox.index(id).and_then(|i| inbox.calendars.get(i)) {
                    inbox.send(
                        InboxRequest::Show {
                            id: c.id.clone(),
                            enabled: on.unwrap_or(!c.sync_enabled),
                        },
                        cx,
                    );
                }
            }
            _ if !opened => {}
            Edit::Cancel if inbox.work == Work::Browser => {
                cx.cancel(JOB);
                inbox.work = Work::Idle;
                cx.focus(if inbox.accounts.is_empty() {
                    inbox.sign_in_origin()
                } else {
                    "inbox-add"
                });
            }
            _ if inbox.work != Work::Idle => {}
            Edit::Access(id) if !inbox.adding && inbox.confirming.is_none() => {
                inbox.access.show(id, cx);
            }
            Edit::Grant(id, on) => {
                if let Some(request) = inbox.access.change(id, on) {
                    inbox.send(request, cx);
                }
            }
            Edit::Refresh => inbox.refresh(true, cx),
            _ if inbox.access.open && (inbox.overview.details || !inbox.access.inline()) => {}
            Edit::Overview(id, desired)
                if !inbox.overview.details && !inbox.adding && inbox.confirming.is_none() =>
            {
                use overview::Target;
                let Some((index, target)) = inbox.overview.lookup(id, desired) else {
                    return;
                };
                if inbox.access.open && !matches!(target, Target::Grant(_)) {
                    let collapse = inbox.selected == index && target == Target::Access;
                    inbox.access.close();
                    inbox.refresh_overview();
                    if collapse {
                        inbox.overview.restore(index, Target::Access, cx);
                        return;
                    }
                }
                inbox.selected = index;
                inbox.access.select(inbox.accounts.get(index));
                inbox.select_calendars();
                cx.select_in_place(overview::LIST, id);
                let account = &inbox.accounts[index];
                match target {
                    Target::Manage => {
                        inbox.overview.details = true;
                        cx.focus("inbox-accounts");
                    }
                    Target::Access => {
                        inbox.access.expand(cx);
                        inbox.refresh_overview();
                    }
                    Target::Grant(agent) => {
                        if let Some(request) = inbox.access.change_agent(&agent, desired) {
                            inbox.refresh_overview();
                            inbox.send(request, cx);
                        }
                    }
                    Target::Mail if account.mail.is_some() => {
                        self.edit_inbox(Edit::MailOnly, cx);
                    }
                    Target::Mail => self.edit_inbox(Edit::Reconnect, cx),
                    Target::Calendar => self.edit_inbox(Edit::Calendar, cx),
                    Target::Show(id) => {
                        if let Some(i) = inbox.calendars.iter().position(|c| c.id == *id) {
                            let row = inbox.row_id(i);
                            self.edit_inbox(Edit::Toggle(row, desired), cx);
                        }
                    }
                }
            }
            Edit::Add => {
                if inbox.access.close() {
                    inbox.refresh_overview();
                }
                inbox.adding = true;
                cx.focus("inbox-google");
            }
            Edit::SignIn(provider) if inbox.adding || inbox.accounts.is_empty() => {
                inbox.adding = false;
                inbox.signing_in = Some(provider);
                inbox.send(
                    InboxRequest::Mail {
                        provider,
                        reconnect: None,
                        hint: None,
                    },
                    cx,
                );
                cx.focus("inbox-cancel");
            }
            Edit::Pick(id) if inbox.confirming.is_none() => {
                if let Some(index) = inbox.index(id).filter(|i| *i < inbox.accounts.len()) {
                    inbox.selected = index;
                    inbox.access.select(inbox.accounts.get(index));
                    inbox.select_calendars();
                    cx.select_in_place("inbox-accounts", id);
                }
            }
            Edit::Keep => {
                inbox.back(cx);
            }
            Edit::Disconnect => {
                if let Some((_, request)) = inbox.confirming.take() {
                    inbox.send(request, cx);
                    cx.focus("settings-close");
                }
            }
            _ => {
                let Some(account) = inbox.accounts.get(inbox.selected) else {
                    return;
                };
                let hint = (!account.address.is_empty()).then(|| account.address.clone());
                let mail = account.mail.as_ref().and_then(|m| m.id.clone());
                let request = match change {
                    Edit::Calendar if account.provider.has_calendar() => match &account.calendar {
                        Some(state) => InboxRequest::Pause {
                            account: state.account_id().into(),
                            paused: !state.paused,
                        },
                        None => InboxRequest::Calendar { hint },
                    },
                    Edit::Sync => InboxRequest::Sync,
                    Edit::Reconnect => InboxRequest::Mail {
                        provider: account.provider,
                        reconnect: mail,
                        hint,
                    },
                    Edit::Confirm | Edit::MailOnly => {
                        let calendar = if matches!(change, Edit::Confirm) {
                            account.calendar.as_ref().map(|s| s.account_id().into())
                        } else {
                            None
                        };
                        if calendar.is_some() || mail.is_some() {
                            let origin = if matches!(change, Edit::MailOnly) {
                                "inbox-mail-off"
                            } else {
                                "inbox-disconnect"
                            };
                            inbox.confirming = Some((
                                origin,
                                InboxRequest::Disconnect {
                                    provider: account.provider,
                                    mail,
                                    calendar,
                                },
                            ));
                            cx.focus("inbox-keep");
                        }
                        return;
                    }
                    _ => return,
                };
                inbox.send(request, cx);
                if inbox.work == Work::Browser {
                    cx.focus("inbox-cancel");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_models::connections::ConnectionState;
    use peel::{Input, Session};
    use std::{cell::RefCell, rc::Rc};

    fn account(owner: &str) -> GoogleCalendarSyncState {
        GoogleCalendarSyncState::connected(Some(format!("{owner}@example.test")))
            .with_account(owner)
    }
    fn mail(provider: InboxProvider, id: &str) -> ServiceConnection {
        ServiceConnection {
            provider: provider.mail(),
            id: Some(id.into()),
            account: Some(format!("{id}@example.test")),
            state: ConnectionState::Connected,
            scopes: vec![],
            configured: true,
            mailbox_id: None,
        }
    }
    fn settings(service: InboxService) -> Session<Sidebar> {
        let mut model = Sidebar::fixture();
        model.dock.inbox.service = Some(service);
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-inbox", Input::Activate));
        ui.poll_local(|| {});
        ui
    }
    fn manage(service: InboxService) -> Session<Sidebar> {
        let mut ui = settings(service);
        if let Some(first) = ui
            .node("inbox-overview")
            .and_then(|node| match &node.control {
                peel::Control::List { rows, .. } => rows.items().first(),
                _ => None,
            })
        {
            assert!(ui.input("inbox-overview", Input::Open(first.id)));
        }
        ui
    }
    fn access_listing() -> bruhs_models::apps::AppsListing {
        use bruhs_models::apps::{AppMailbox, AppsBruh, AppsListing};
        AppsListing {
            protocol: bruhs_models::crew::CREW_PROTOCOL,
            mailboxes: ["a", "b"]
                .map(|owner| AppMailbox {
                    mailbox_id: format!("box-{owner}"),
                    provider: InboxProvider::Google.mail(),
                    account: format!("{owner}@example.test"),
                })
                .to_vec(),
            bruhs: ["ash", "cody"]
                .map(|name| AppsBruh {
                    name: name.into(),
                    agent_id: name.into(),
                    mail: vec![if name == "ash" { "box-a" } else { "box-b" }.into()],
                    apps: vec!["not-a-mailbox".into()],
                    unavailable: (name == "cody").then(|| "unavailable".into()),
                    look: Default::default(),
                })
                .to_vec(),
            ..Default::default()
        }
    }

    fn access_data() -> InboxData {
        InboxData {
            mail: Some(vec![connected_mail("a"), connected_mail("b")]),
            apps: Some(access_listing()),
            google: Some((vec![account("a")], vec![])),
            ..Default::default()
        }
    }

    fn access_row(ui: &Session<Sidebar>, name: &str) -> Item {
        let peel::Control::List { rows, .. } = &ui.node("inbox-bruhs").unwrap().control else {
            panic!("no access list")
        };
        rows.items()
            .iter()
            .find(|i| &*i.label == name)
            .unwrap()
            .clone()
    }

    #[test]
    fn inbox_overview_exposes_all_accounts_and_rejects_stale_switches() {
        let requests = Rc::new(RefCell::new(vec![]));
        let calls = requests.clone();
        let mut ui = settings(InboxService::new(move |request| {
            calls.borrow_mut().push(request.clone());
            async move {
                let mut data = access_data();
                let (states, calendars) = data.google.as_mut().unwrap();
                states.push(account("b"));
                for id in ["a", "b"] {
                    let mut c = Calendar::new_google(id, "Team", true);
                    c.account = Some(id.into());
                    calendars.push(c);
                }
                if let InboxRequest::Pause { account, paused } = request {
                    assert_eq!(account, "b");
                    states[1].paused = paused;
                }
                data
            }
        }));
        let rows = |ui: &Session<Sidebar>| {
            let node = ui
                .node("inbox-overview")
                .expect("all accounts must be reachable in one list");
            let peel::Control::List { rows, .. } = &node.control else {
                panic!("accounts")
            };
            rows.clone()
        };
        let first = rows(&ui);
        let items = first.items();
        assert_eq!(items.len(), 10);
        assert_eq!(&*items[0].label, "a@example.test");
        assert_eq!(&*items[5].label, "b@example.test");
        assert_eq!(&*items[6].label, "Mail");
        assert!(items[7].label.contains("cody"));
        assert_eq!(&*items[8].label, "Calendar");
        assert_eq!(items[8].checked, Some(true));
        assert_eq!(&*items[9].label, "Team");
        assert!(ui.input("inbox-overview", Input::Check(items[8].id, false)));
        ui.poll_local(|| {});
        let next = rows(&ui);
        assert_eq!(next.items().len(), 9);
        assert_eq!(next.items()[3].checked, Some(true));
        assert_eq!(next.items()[8].checked, Some(false));
        assert_eq!(
            ui.node("inbox-overview").unwrap().selected,
            Some(next.items()[8].id)
        );
        assert!(!ui.input("inbox-overview", Input::Check(items[3].id, false)));
        assert_eq!(
            *requests.borrow(),
            [
                InboxRequest::List,
                InboxRequest::Pause {
                    account: "b".into(),
                    paused: true
                }
            ]
        );
    }

    #[test]
    fn inbox_overview_inline_grants_follow_the_mailbox_and_agent_after_reorder() {
        let mut ui = settings(InboxService::new(|request| async move {
            let mut data = access_data();
            if request != InboxRequest::List {
                assert_eq!(
                    request,
                    InboxRequest::SetMailboxAccess {
                        mailbox_id: "box-b".into(),
                        agent_id: "ash".into(),
                        granted: true,
                    }
                );
                let agents = &mut data.apps.as_mut().unwrap().bruhs;
                agents[0].mail.push("box-b".into());
                agents.reverse();
            }
            data
        }));
        let rows = |ui: &Session<Sidebar>| {
            let node = ui
                .node("inbox-overview")
                .expect("access must expand inside the account list");
            let peel::Control::List { rows, .. } = &node.control else {
                panic!("accounts")
            };
            rows.clone()
        };
        let initial = rows(&ui);
        assert!(ui.input("inbox-overview", Input::Open(initial.items()[6].id)));
        let expanded = rows(&ui);
        assert_eq!(expanded.items().len(), 10);
        let ash = &expanded.items()[7];
        assert_eq!(ash.check_label.as_deref(), Some("ash: b@example.test"));
        assert_eq!(ash.checked, Some(false));
        assert!(ui.input("inbox-overview", Input::Check(ash.id, true)));
        assert_eq!(rows(&ui).items()[7].checked, Some(true));
        ui.poll_local(|| {});
        let next = rows(&ui);
        assert_eq!(next.items()[8].checked, Some(true));
        assert_eq!(
            ui.node("inbox-overview").unwrap().selected,
            Some(next.items()[8].id)
        );
        assert!(!ui.input("inbox-overview", Input::Check(ash.id, false)));
        assert!(ui.input("inbox-overview", Input::Open(next.items()[6].id)));
        assert_eq!(rows(&ui).items().len(), initial.items().len());
        assert!(ui.input(
            "inbox-overview",
            Input::Check(rows(&ui).items()[5].id, false)
        ));
        assert!(ui.input("inbox-keep", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-overview"));
        assert_eq!(
            ui.node("inbox-overview").unwrap().selected,
            Some(rows(&ui).items()[5].id)
        );
    }

    #[test]
    fn inbox_overview_does_not_advertise_grants_from_ambiguous_listings() {
        let mut ui = settings(InboxService::new(|_| async {
            let mut data = access_data();
            data.apps.as_mut().unwrap().bruhs[1].agent_id = "ash".into();
            data
        }));
        let peel::Control::List { rows, .. } = &ui.node("inbox-overview").unwrap().control else {
            panic!("accounts")
        };
        let row = &rows.items()[6];
        assert!(!row.label.contains("cody"), "ambiguous access listing");
        assert!(ui.input("inbox-overview", Input::Open(row.id)));
        assert!(ui.node("inbox-access-reason").is_some());
        assert!(ui.node("inbox-bruhs").is_none());
    }

    #[test]
    fn inbox_overview_empty_accounts_start_either_provider_and_cancel_locally() {
        for (key, expected) in [
            ("inbox-google", InboxProvider::Google),
            ("inbox-microsoft", InboxProvider::Microsoft),
        ] {
            let mut ui = settings(InboxService::new(move |request| async move {
                if request == InboxRequest::List {
                    return InboxData::default();
                }
                assert_eq!(
                    request,
                    InboxRequest::Mail {
                        provider: expected,
                        hint: None,
                        reconnect: None
                    }
                );
                std::future::pending().await
            }));
            assert!(ui.input(key, Input::Activate));
            ui.poll_local(|| {});
            assert_eq!(ui.take_focus(), Some("inbox-cancel"));
            assert!(ui.input("inbox-cancel", Input::Activate));
            assert_eq!(ui.take_focus(), Some(key));
        }
    }

    #[test]
    fn inbox_shows_calendar_sync_age_and_identifies_the_primary_calendar() {
        let mut ui = manage(InboxService::new(|_| async {
            let mut data = access_data();
            let (accounts, calendars) = data.google.as_mut().unwrap();
            accounts[0].last_synced_at = Some(bruhs_models::EpochMs::now().as_millis() - 150_000);
            for (name, primary) in [("Home", true), ("Team", false)] {
                let mut calendar = Calendar::new_google(name, name, primary);
                calendar.account = Some("a".into());
                calendars.push(calendar);
            }
            data
        }));
        assert_eq!(
            ui.node("inbox-calendar-status").unwrap().control.name(),
            "Synced 2m ago"
        );
        let peel::Control::List { rows, .. } = &ui.node("inbox-calendars").unwrap().control else {
            panic!("missing calendars")
        };
        assert_eq!(rows.items()[0].trailing.as_deref(), Some("Primary"));
        assert!(rows.items()[1].trailing.is_none());
        let second = ui.model().dock.inbox.row_id(1);
        assert!(ui.input("inbox-accounts", Input::Open(second)));
        assert!(ui.node("inbox-calendar-status").is_none());
    }

    #[test]
    fn inbox_settings_return_to_the_new_calendar_list_after_switching_pages() {
        let mut model = Sidebar::fixture();
        model.dock.inbox.service = Some(InboxService::new(|_| async {
            let mut data = access_data();
            let mut team = Calendar::new_google("team", "Team", true);
            team.account = Some("a".into());
            data.google.as_mut().unwrap().1.push(team);
            data
        }));
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-connect", Input::Activate));
        ui.poll_local(|| {});
        assert!(ui.input("settings-appearance", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert!(ui.node("calendar-accounts").is_some());
        assert_eq!(ui.take_focus(), Some("calendar-accounts"));
    }

    #[test]
    fn inbox_settings_search_keeps_focus_when_account_login_finishes() {
        for width in [650., 1280.] {
            let mut ui = manage(InboxService::new(|_| async { access_data() }));
            ui.resize(width, 900.);
            assert!(ui.input("inbox-add", Input::Activate));
            assert!(ui.input("inbox-google", Input::Activate));
            assert_eq!(ui.take_focus(), Some("inbox-cancel"));
            assert!(ui.shortcut(
                peel::Shortcut::character('f', false, false),
                Some("inbox-cancel")
            ));
            assert_eq!(ui.take_focus(), Some("settings-search"));
            assert!(ui.input("settings-search", Input::Edit("chat".into())));
            ui.poll_local(|| {});
            assert_eq!(ui.take_focus(), None);
            assert!(ui.input("settings-search", Input::Activate));
            assert!(ui.node("width-wide").is_some());
        }
    }

    #[test]
    fn inbox_account_and_calendar_lists_stay_reachable_with_a_warning() {
        let mut ui = manage(InboxService::new(|_| async {
            let mut data = access_data();
            let mut team = Calendar::new_google("team", "Team", true);
            team.account = Some("a".into());
            data.google.as_mut().unwrap().1.push(team);
            data
        }));
        ui.dispatch(edit(Edit::Events(Some(Arc::new(CalendarUpdates {
            unreadable: true,
            events: vec![CalendarSyncEvent::StreamOpened],
        })))));
        assert!(ui.node("inbox-error").is_some());
        for (height, min_accounts) in [(900., 60.), (640., 60.), (480., 32.)] {
            ui.resize(800., height);
            for (key, min) in [("inbox-accounts", min_accounts), ("inbox-calendars", 32.)] {
                let bounds = ui.node(key).unwrap().bounds;
                assert!(
                    bounds.height >= min && bounds.y + bounds.height <= height,
                    "{key} at {height}: {bounds:?}"
                );
            }
        }
    }

    #[test]
    fn a_banner_click_closes_the_inbox_and_its_access_sheet_before_opening_the_thread() {
        let mut ui = manage(InboxService::new(|_| async { access_data() }));
        assert!(ui.input("inbox-access", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-bruhs"));
        let thread = ui.model().current.clone();
        assert!(ui.activate_alert(&thread));
        assert!(!ui.model().dock.overlay_open());
        assert!(ui.node("inbox-bruhs").is_none());
        assert_eq!(ui.model().current, thread);
    }

    #[test]
    fn inbox_mailbox_access_rejects_delayed_clicks_and_restores_the_agent_after_reorder() {
        let requests = Rc::new(RefCell::new(Vec::new()));
        let record = requests.clone();
        let mut ui = manage(InboxService::new(move |request| {
            record.borrow_mut().push(request.clone());
            async move {
                if request == InboxRequest::List {
                    return access_data();
                }
                let mut apps = access_listing();
                apps.bruhs[0].mail.push("box-b".into());
                apps.bruhs.reverse();
                InboxData {
                    apps: Some(apps),
                    ..Default::default()
                }
            }
        }));
        assert!(ui
            .node("inbox-access")
            .unwrap()
            .control
            .name()
            .contains("ash"));
        assert!(ui.input("inbox-access", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-bruhs"));
        let old = access_row(&ui, "ash");
        assert_eq!(old.checked, Some(true));
        assert!(ui.dismiss_dialog());
        let second = ui.model().dock.inbox.account_rows.items()[1].id;
        assert!(ui.input("inbox-accounts", Input::Open(second)));
        assert!(ui
            .node("inbox-access")
            .unwrap()
            .control
            .name()
            .contains("cody"));
        assert!(ui.input("inbox-access", Input::Activate));
        ui.dispatch(edit(Edit::Grant(old.id, Some(false))));
        assert_eq!(requests.borrow().len(), 1);
        let ash = access_row(&ui, "ash");
        assert_eq!(ash.checked, Some(false));
        assert_eq!(
            access_row(&ui, "cody").detail.as_deref(),
            Some(bruhs_models::crew::APPS_NEED_ASK)
        );
        assert!(ui.input("inbox-bruhs", Input::Check(ash.id, true)));
        assert_eq!(access_row(&ui, "ash").checked, Some(true));
        assert!(!ui.input("inbox-bruhs", Input::ToggleCheck));
        let next = access_row(&ui, "cody");
        ui.dispatch(edit(Edit::Grant(next.id, Some(false))));
        ui.poll_local(|| {});
        assert_eq!(
            ui.node("inbox-bruhs").unwrap().selected,
            Some(access_row(&ui, "ash").id)
        );
        assert_eq!(ui.take_focus(), Some("inbox-bruhs"));
        assert_eq!(
            *requests.borrow(),
            [
                InboxRequest::List,
                InboxRequest::SetMailboxAccess {
                    mailbox_id: "box-b".into(),
                    agent_id: "ash".into(),
                    granted: true
                }
            ]
        );
    }

    #[test]
    fn inbox_mailbox_access_refusal_rolls_back_and_stays_on_the_original_mailbox() {
        let mut ui = manage(InboxService::new(|request| async move {
            match request {
                InboxRequest::List => access_data(),
                InboxRequest::SetMailboxAccess {
                    mailbox_id,
                    agent_id,
                    granted,
                } => {
                    assert_eq!(mailbox_id, "box-a");
                    assert_eq!(agent_id, "ash");
                    assert!(!granted);
                    InboxData {
                        access_error: Some("Not allowed".into()),
                        ..Default::default()
                    }
                }
                _ => panic!("unexpected request"),
            }
        }));
        assert!(ui.input("inbox-access", Input::Activate));
        assert!(ui.input("inbox-bruhs", Input::ToggleCheck));
        assert_eq!(access_row(&ui, "ash").checked, Some(false));
        ui.poll_local(|| {});
        assert_eq!(access_row(&ui, "ash").checked, Some(true));
        assert_eq!(
            ui.node("inbox-access-error").unwrap().control.name(),
            "Not allowed"
        );
        assert!(ui.dismiss_dialog());
        let second = ui.model().dock.inbox.account_rows.items()[1].id;
        assert!(ui.input("inbox-accounts", Input::Open(second)));
        assert!(ui.input("inbox-access", Input::Activate));
        assert!(ui.node("inbox-access-error").is_none());
    }

    #[test]
    fn inbox_mailbox_access_survives_calendar_changes_without_a_new_listing() {
        let mut ui = manage(InboxService::new(|request| async move {
            let mut data = access_data();
            if let InboxRequest::Pause { paused, .. } = request {
                data.apps = None;
                data.google.as_mut().unwrap().0[0].paused = paused;
            }
            data
        }));
        assert!(ui.input("inbox-calendar", Input::Activate));
        ui.poll_local(|| {});
        assert!(ui.input("inbox-access", Input::Activate));
        assert_eq!(access_row(&ui, "ash").checked, Some(true));
    }

    #[test]
    fn inbox_mailbox_access_fails_closed_on_old_or_ambiguous_listings() {
        for case in 0..4 {
            let mut ui = manage(InboxService::new(move |request| async move {
                assert_eq!(request, InboxRequest::List);
                let mut data = access_data();
                let apps = data.apps.as_mut().unwrap();
                match case {
                    0 => apps.protocol = 0,
                    1 => apps.mailboxes.retain(|row| row.mailbox_id != "box-a"),
                    2 => apps.bruhs[1].agent_id = "ash".into(),
                    _ => apps.mailboxes[0].provider = InboxProvider::Microsoft.mail(),
                }
                data
            }));
            assert!(ui.input("inbox-access", Input::Activate));
            assert!(ui.node("inbox-access-reason").is_some());
            assert!(ui.node("inbox-bruhs").is_none());
            assert_eq!(ui.take_focus(), Some("inbox-refresh"));
        }
    }
    fn connected_mail(owner: &str) -> ServiceConnection {
        let mut connection = mail(InboxProvider::Google, owner);
        connection.mailbox_id = Some(format!("box-{owner}"));
        connection
    }

    #[test]
    fn inbox_mailbox_access_is_available_only_for_connected_mail() {
        let mut ui = manage(InboxService::new(|_| async {
            let mut expired = connected_mail("b");
            expired.state = ConnectionState::NeedsSignIn;
            InboxData {
                mail: Some(vec![connected_mail("a"), expired]),
                ..Default::default()
            }
        }));
        assert!(ui.input("inbox-access", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("inbox-access"));
        let second = ui.model().dock.inbox.account_rows.items()[1].id;
        assert!(ui.input("inbox-accounts", Input::Open(second)));
        assert!(ui.node("inbox-access").is_none());
    }

    #[test]
    fn inbox_warns_on_missed_updates_even_after_refreshing_account_metadata() {
        let service = InboxService::new(|_| async {
            InboxData {
                google: Some((vec![account("a")], vec![])),
                ..Default::default()
            }
        });
        let mut ui = manage(service);
        assert!(ui.node("inbox-error").is_none());
        let updates = CalendarUpdates {
            unreadable: true,
            events: vec![CalendarSyncEvent::StreamOpened],
        };
        ui.dispatch(edit(Edit::Events(Some(Arc::new(updates)))));
        for _ in 0..2 {
            let warning = ui.node("inbox-error").expect("missing Calendar warning");
            assert!(warning.control.name().contains("out of date"));
            assert_eq!(ui.model().dock.inbox.issue(), Some(warning.control.name()));
            assert!(ui.input("inbox-refresh", Input::Activate));
            ui.poll_local(|| {});
        }
    }

    #[test]
    fn inbox_settings_only_changes_calendars_of_the_chosen_account() {
        let mut ui = manage(InboxService::new(|request| async move {
            let mut shared = Calendar::new_google("id", "Team", true);
            shared.id = "team".into();
            shared.account = Some("a".into());
            let mut work = Calendar::new_google("id", "Work", true);
            work.id = "work".into();
            work.account = Some("b".into());
            match request {
                InboxRequest::List => {}
                InboxRequest::Show { id, enabled } => {
                    assert_eq!(id, "work");
                    assert!(!enabled);
                    work.sync_enabled = false;
                }
                _ => panic!("unexpected action"),
            }
            InboxData {
                google: Some((vec![account("a"), account("b")], vec![shared, work])),
                ..Default::default()
            }
        }));
        let current = |ui: &Session<Sidebar>, title: &str, enabled| {
            let peel::Control::List { rows, .. } = &ui
                .node("inbox-calendars")
                .expect("per-account Calendar switches")
                .control
            else {
                panic!("calendar list")
            };
            let [row] = rows.items() else {
                panic!("another account's calendar was visible")
            };
            assert_eq!(&*row.label, title);
            assert_eq!(row.checked, Some(enabled));
            row.id
        };
        let old = current(&ui, "Team", true);
        let second = ui.model().dock.inbox.row_id(1);
        assert!(ui.input("inbox-accounts", Input::Open(second)));
        let work = current(&ui, "Work", true);
        assert!(!ui.input("inbox-calendars", Input::Check(old, false)));
        assert!(ui.input("inbox-calendars", Input::Check(work, false)));
        ui.poll_local(|| {});
        current(&ui, "Work", false);
        assert!(!ui.input("inbox-calendars", Input::Open(work)));
    }

    #[test]
    fn inbox_keep_mail_returns_to_the_mail_control_and_shows_the_full_consequences() {
        let mut ui = manage(InboxService::new(|_| async move {
            InboxData {
                mail: Some(vec![mail(InboxProvider::Google, "a")]),
                google: Some((vec![account("a")], vec![])),
                ..Default::default()
            }
        }));
        assert!(ui.input("inbox-mail-off", Input::Activate));
        let control = &ui.node("inbox-question").unwrap().control;
        assert_eq!(
            control.name(),
            disconnect_account_confirm("a@example.test", true, false)
        );
        assert!(
            matches!(control,peel::Control::Label{style:Some(style),..} if style.wrap_label),
            "the explanation must wrap"
        );
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("inbox-mail-off"));
        assert!(ui.input("inbox-disconnect", Input::Activate));
        assert_eq!(
            ui.node("inbox-question").unwrap().control.name(),
            disconnect_account_confirm("a@example.test", true, true)
        );
        assert!(ui.input("inbox-keep", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-disconnect"));
    }

    #[test]
    fn inbox_connecting_a_calendar_keeps_the_selected_mail_identity() {
        let mut ui = manage(InboxService::new(|request| async move {
            let calendars = match request {
                InboxRequest::List => vec![],
                InboxRequest::Calendar { hint } => {
                    assert_eq!(hint.as_deref(), Some("b@example.test"));
                    vec![account("b")]
                }
                _ => panic!("unexpected account action"),
            };
            InboxData {
                mail: Some(vec![
                    mail(InboxProvider::Google, "a"),
                    mail(InboxProvider::Google, "b"),
                ]),
                google: Some((calendars, vec![])),
                ..Default::default()
            }
        }));
        let id = ui.model().dock.inbox.row_id(1);
        assert!(ui.input("inbox-accounts", Input::Open(id)));
        assert!(ui.input("inbox-calendar", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(
            ui.node("inbox-address").unwrap().control.name(),
            "b@example.test"
        );
        assert_eq!(
            ui.node("inbox-calendar").unwrap().control.name(),
            "Pause Calendar"
        );
    }

    #[test]
    fn inbox_disconnect_confirmation_cannot_transfer_to_another_account() {
        let mut ui = manage(InboxService::new(|request| async move {
            assert_eq!(request, InboxRequest::List);
            InboxData {
                google: Some((vec![account("a"), account("b")], vec![])),
                ..Default::default()
            }
        }));
        assert!(ui.input("inbox-disconnect", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-keep"));
        assert!(ui.input("inbox-keep", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-disconnect"));
        assert!(ui.input("inbox-disconnect", Input::Activate));
        ui.dispatch(edit(Edit::Events(Some(Arc::new(CalendarUpdates {
            unreadable: false,
            events: vec![
                CalendarSyncEvent::Disconnected {
                    account: Some("a".into()),
                },
                CalendarSyncEvent::SyncStarted {
                    at_ms: 1.,
                    account: Some("b".into()),
                },
            ],
        })))));
        assert!(
            !ui.input("inbox-confirm", Input::Activate),
            "the old confirmation now targets another account"
        );
        assert_eq!(
            ui.node("inbox-address").unwrap().control.name(),
            "b@example.test"
        );
    }

    #[test]
    fn inbox_sign_in_hint_cancel_reconnect_and_disconnect_are_scoped() {
        let requests = Rc::new(RefCell::new(vec![]));
        let calls = requests.clone();
        let mut ui = manage(InboxService::new(move |request| {
            calls.borrow_mut().push(request.clone());
            async move {
                match request {
                    InboxRequest::List => InboxData {
                        mail: Some(vec![
                            mail(InboxProvider::Google, "a"),
                            mail(InboxProvider::Microsoft, "b"),
                        ]),
                        ..Default::default()
                    },
                    InboxRequest::Disconnect { .. } => InboxData {
                        mail: Some(vec![mail(InboxProvider::Google, "a")]),
                        ..Default::default()
                    },
                    _ => std::future::pending().await,
                }
            }
        }));
        assert!(ui.input("inbox-calendar", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(ui.take_focus(), Some("inbox-cancel"));
        assert!(ui.input("inbox-cancel", Input::Activate));
        let id = ui.model().dock.inbox.row_id(1);
        assert!(ui.input("inbox-accounts", Input::Open(id)));
        assert!(ui.node("inbox-calendar").is_none());
        assert!(ui.input("inbox-mail", Input::Activate));
        ui.poll_local(|| {});
        assert!(ui.input("inbox-cancel", Input::Activate));
        assert!(ui.input("inbox-disconnect", Input::Activate));
        assert!(ui.input("inbox-confirm", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(
            ui.node("inbox-address").unwrap().control.name(),
            "a@example.test"
        );
        assert!(ui.input("inbox-add", Input::Activate));
        assert!(ui.input("inbox-google", Input::Activate));
        ui.poll_local(|| {});
        assert!(ui.dismiss_dialog());
        assert_eq!(
            *requests.borrow(),
            vec![
                InboxRequest::List,
                InboxRequest::Calendar {
                    hint: Some("a@example.test".into())
                },
                InboxRequest::Mail {
                    provider: InboxProvider::Microsoft,
                    reconnect: Some("b".into()),
                    hint: Some("b@example.test".into())
                },
                InboxRequest::Disconnect {
                    provider: InboxProvider::Microsoft,
                    mail: Some("b".into()),
                    calendar: None
                },
                InboxRequest::Mail {
                    provider: InboxProvider::Google,
                    reconnect: None,
                    hint: None
                }
            ]
        );
    }
}
