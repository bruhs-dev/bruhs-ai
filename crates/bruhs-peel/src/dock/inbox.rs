use super::*;
use bruhs_models::{
    calendar::sync::{delete_google_event, google_account_of_calendar, merge_google_calendars},
    connections::ServiceConnection,
    inbox_accounts::*,
    time::{format_relative_ms, RelativeTimeStyle},
    Calendar, CalendarEvent, CalendarSyncEvent, EpochMs, GoogleCalendarSyncState,
};
use std::sync::Arc;

mod access;
mod browse;
pub(super) mod local;
pub mod mail;
mod service;
pub use service::{CalendarUpdates, InboxData, InboxRequest, InboxService};
mod overview;

const JOB: Key = "inbox-account-request";

#[derive(Clone)]
pub(crate) enum Edit {
    Compose(mail::Event),
    Browse(browse::Change),
    Local(local::Command),
    MailFinished(Arc<InboxData>),
    Open(Key),
    Add,
    SignIn(InboxProvider),
    Pick(u64),
    Overview(u64, Option<bool>),
    Access(u64),
    Grant(u64, Option<bool>),
    Calendar,
    Reconnect(u64),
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
    browse: browse::Browse,
    local: Option<local::Local>,
    composer: Option<mail::Composer>,
    compose_serial: u64,
    retained: mail::Retained,
    listening: bool,
    missed_updates: bool,
    reload: bool,
    error: Option<String>,
    mail: Vec<ServiceConnection>,
    pub(super) google: Vec<GoogleCalendarSyncState>,
    pub(super) calendars: Vec<Calendar>,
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
        agenda: &mut super::agenda::Agenda,
    ) -> (bool, bool) {
        let mut changed = false;
        let mut accounts = false;
        let mut status_changed = false;
        for event in batch {
            match event {
                CalendarSyncEvent::Disconnected { account } => {
                    self.forget(account.as_deref(), &mut agenda.google_events);
                    agenda.remove_orphaned_conflicts();
                    accounts = true;
                    changed = true;
                    self.reload |= self.work != Work::Idle;
                }
                CalendarSyncEvent::EventUpserted { event } => {
                    agenda.receive_invitation(
                        &self.calendars,
                        &self.google,
                        event.as_ref().clone(),
                    );
                    changed = true;
                }
                CalendarSyncEvent::EventDeleted {
                    calendar_id,
                    google_event_id,
                } => {
                    delete_google_event(
                        Arc::make_mut(&mut agenda.google_events),
                        &self.calendars,
                        google_event_id,
                        calendar_id.as_deref(),
                    );
                    agenda.remove_orphaned_conflicts();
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
        self.rail_rows = Rows::new(self.calendars.iter().enumerate().map(|(i, c)| {
            overview::calendar_item(self.row_id(i), c).check_label(format!("Show {}", c.name))
        }))
        .expect("unique calendars")
        .with_selection_keys(self.calendars.iter().map(|calendar| {
            let owner = bruhs_models::google_account(calendar.account.as_deref());
            format!("{}:{owner}{}", owner.len(), calendar.id)
        }));
        if cfg!(target_os = "macos") {
            self.rail_rows = self
                .rail_rows
                .clone()
                .with_cells(overview::RAIL_ROW - 2, overview::rail_cell)
                .with_plain_checks();
        }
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
            .height(u16::try_from(self.calendars.len().min(4)).unwrap_or(4) * overview::RAIL_ROW)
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
                        edit(Edit::Reconnect(self.row_id(self.selected))),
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
            Edit::Local(event) => self.local_event(event, cx),
            Edit::Compose(event) => inbox.compose(
                event,
                self.dock.page == Page::Inbox && inbox.local.is_none(),
                cx,
            ),
            Edit::MailFinished(data) => inbox.mail_finished(&data, cx),
            Edit::Browse(event) if self.dock.page == Page::Inbox && inbox.local.is_none() => {
                inbox.browse_event(event, cx)
            }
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
                    self.dock.agenda.remove_orphaned_conflicts();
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
                let (changed, accounts) = inbox.apply_batch(&batch.events, &mut self.dock.agenda);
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
                    Target::Mail => {
                        let id = inbox.row_id(index);
                        self.edit_inbox(Edit::Reconnect(id), cx);
                    }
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
                    Edit::Reconnect(id)
                        if inbox.index(id) == Some(inbox.selected)
                            && (inbox.overview.details || mail.is_none())
                            && inbox.confirming.is_none()
                            && !inbox.adding =>
                    {
                        InboxRequest::Mail {
                            provider: account.provider,
                            reconnect: mail,
                            hint,
                        }
                    }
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
mod tests;
