//! Computer selection and optional pairing. Credentials stay behind callbacks.
mod linked;
pub(super) use linked::Offer as DraftOffer;
mod management;
pub use linked::{Link, SaveLink};
mod reconnect;
pub(super) use management::{display_name, Page as ManagementPage};
pub mod relay;
mod selection;
pub(super) use selection::task_rows;
mod setup;
pub use management::Edit as Management;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    Forget,
    Revoke,
}

type Remove = Arc<dyn Fn(Removal) -> Result<(), Failure> + Send + Sync>;

#[derive(Clone)]
struct Manage {
    revoke: bool,
    remove: Remove,
}
use super::tasks;
use super::{Action, Inbox, MobileThread, MobileThreadSnapshot, ThemeMode};
use peel::{button, column, heading, label, list_box, App, Context, Item, Rows, Theme, View};
pub use setup::{Issue, Offer, Pending, Route, Setup, Source};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Storage,
    Access,
    Unavailable,
}

impl Failure {
    fn message(self) -> &'static str {
        match self {
            Self::Storage => "Couldn’t read saved connections.",
            Self::Access => "Access changed. Check the pairing on your computer.",
            Self::Unavailable => "Couldn’t reach this computer. Try again.",
        }
    }
}

#[derive(Clone)]
pub struct Computer {
    manage: Option<Manage>,
    task: bool,
    remote: bool,
    origin: Option<String>,
    name: String,
    remember: Option<Arc<dyn Fn() -> Result<(), Failure> + Send + Sync>>,
    connect: Arc<dyn Fn() -> Result<Event, Failure> + Send + Sync>,
}

impl Computer {
    pub fn with_remote_route(mut self, remote: bool) -> Self {
        self.remote = remote;
        self
    }

    pub fn with_origin(mut self, origin: &str) -> Self {
        if self.manage.is_none() {
            self.origin = management::display_origin(origin).map(str::to_owned);
        }
        self
    }

    pub fn with_removal(
        mut self,
        origin: String,
        revoke: bool,
        remove: impl Fn(Removal) -> Result<(), Failure> + Send + Sync + 'static,
    ) -> Self {
        self.origin = management::display_origin(&origin).map(str::to_owned);
        self.manage = Some(Manage {
            revoke: revoke && !self.task && self.origin.is_some(),
            remove: Arc::new(remove),
        });
        self
    }

    pub fn new(
        name: String,
        connect: impl Fn() -> Result<Catalog, Failure> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name,
            remember: None,
            manage: None,
            task: false,
            remote: false,
            origin: None,
            connect: Arc::new(move || connect().map(|catalog| Event::Connected(Arc::new(catalog)))),
        }
    }

    pub fn task_host(
        name: String,
        connect: impl Fn() -> Result<tasks::Connection, Failure> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name,
            remember: None,
            manage: None,
            task: true,
            remote: false,
            origin: None,
            connect: Arc::new(move || {
                connect().map(|connection| Event::TaskHost(Arc::new(connection)))
            }),
        }
    }

    /// Remember an explicitly chosen computer before dispatching the read.
    /// A stale network completion must never change the startup selection.
    pub fn on_select(
        mut self,
        remember: impl Fn() -> Result<(), Failure> + Send + Sync + 'static,
    ) -> Self {
        self.remember = Some(Arc::new(remember));
        self
    }
}

pub enum Launch {
    Setup,
    Choose(Vec<Computer>),
    Resume(Computer),
}

type Restore = Box<dyn FnOnce() -> Result<Launch, Failure> + Send>;

#[derive(Clone)]
pub struct Catalog {
    save_link: Option<SaveLink>,
    management: Option<Box<ManagementPage>>,
    origin: Option<String>,
    outbox: Option<super::outbox::Outbox>,
    threads: Vec<MobileThread>,
    pins: BTreeSet<String>,
    directory: Option<super::catalog::Read>,
    read: super::Reader,
    watch: Option<super::live::Watch>,
    connection: Option<super::pages::Connection>,
}

impl Catalog {
    pub fn set_directory_reader(
        &mut self,
        read: impl Fn(std::sync::Weak<()>) -> Result<Vec<MobileThread>, Failure> + Send + Sync + 'static,
    ) {
        self.directory = Some(Arc::new(read));
    }

    pub fn set_link_writer(&mut self, writer: SaveLink) {
        self.save_link = Some(writer);
    }

    pub fn set_thread_watch(&mut self, watch: super::live::Watch) {
        self.watch = Some(watch);
    }

    pub fn set_outbox(&mut self, outbox: super::outbox::Outbox) {
        self.outbox = Some(outbox);
    }

    pub fn with_commands(mut self, submit: super::commands::Submit) -> Self {
        if let Some(connection) = &mut self.connection {
            connection.submit = Some(submit);
        }
        self
    }
    pub fn set_answer_files(&mut self, files: super::question::files::Files) {
        if let Some(c) = &mut self.connection {
            c.answer_files = Some(files);
        }
    }
    pub fn set_web_opener(&mut self, open: super::pages::OpenWeb) {
        if let Some(c) = &mut self.connection {
            c.open_web = Some(open);
        }
    }
    pub fn set_device_inputs(&mut self, device: super::media::Device) {
        if let Some(c) = &mut self.connection {
            c.device_inputs = Some(device);
        }
    }
    pub fn set_pin_writer(&mut self, save: super::pages::SavePin) {
        if let Some(c) = &mut self.connection {
            c.save_pin = Some(save);
        }
    }
    pub fn set_prompts(&mut self, saved: super::prompts::Saved) {
        if let Some(c) = &mut self.connection {
            c.saved = Some(saved);
        }
    }
    pub fn set_preferences(
        &mut self,
        model: Option<bruhs_models::runtime_models::ModelChoice>,
        save_model: super::pages::SaveModel,
        appearance: Option<bool>,
        save_appearance: super::pages::SaveAppearance,
        drafts: super::pages::Drafts,
    ) {
        if let Some(c) = &mut self.connection {
            c.model = model;
            c.save_model = Some(save_model);
            c.appearance = appearance;
            c.save_appearance = Some(save_appearance);
            c.drafts = Some(drafts);
        }
    }
    pub fn with_connection(mut self, connection: super::pages::Connection) -> Self {
        self.connection = Some(connection);
        self
    }
    pub fn new(
        threads: Vec<MobileThread>,
        pins: BTreeSet<String>,
        read: impl Fn(&str, Option<usize>) -> Result<MobileThreadSnapshot, Failure>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            threads,
            management: None,
            save_link: None,
            origin: None,
            outbox: None,
            pins,
            directory: None,
            read: Arc::new(read),
            watch: None,
            connection: None,
        }
    }
}

#[derive(Clone)]
pub enum Event {
    Linked(Link),
    OpenRelay,
    Relay(relay::Edit),
    Manage,
    Management(Management),
    Tasks(tasks::Edit),
    TaskHost(Arc<tasks::Connection>),
    Setup(Setup),
    InitialSetup,
    Resume(Computer),
    Reconnect(u64),
    RetryReady(u64),
    List,
    Found(Arc<Vec<Computer>>),
    Choose(u64),
    Connected(Arc<Catalog>),
    Failed(Failure),
    Disconnect,
}

enum Screen {
    Relay(relay::Page),
    Management(management::Page),
    Setup(setup::Page),
    Start,
    Loading,
    Waiting(Box<reconnect::Waiting>),
    Choose(Arc<Vec<Computer>>, Rows),
    Open(Box<Inbox>),
    Tasks(Box<tasks::Board>),
    Error(Failure),
}

pub struct Paired {
    next_host: u64,
    next_retry: u64,
    recover_saved: bool,
    link: Option<Box<linked::Review>>,
    link_error: Option<bruhs_models::logic::app_link::PromptLinkError>,
    relay: Option<relay::Read>,
    foreground: bool,
    list: Arc<dyn Fn() -> Result<Vec<Computer>, Failure> + Send + Sync>,
    screen: Screen,
    present: Option<setup::Present>,
    task_input: Option<setup::TaskInput>,
    review_link: Option<setup::ReviewLink>,
    incoming: Option<setup::Page>,
    restore: Option<Restore>,
    mode: ThemeMode,
}

impl Inbox {
    fn set_foreground(&mut self, active: bool, cx: &mut Context<Action>) {
        if self.foreground == active {
            return;
        }
        self.foreground = active;
        self.creation_foreground(active, cx);
        if let Some(queue) = &mut self.outbox {
            queue.activate(active);
        }
        if active {
            self.deliver_next(cx);
            if self.changes.is_some() {
                self.changes(super::changes::Change::Resume, cx);
            } else if self.reading {
                self.load(self.pending_page, cx);
            } else if matches!(self.history, Some(super::History::Ready(_)))
                && (self.read_offline
                    || self
                        .outbox
                        .as_ref()
                        .is_some_and(|queue| queue.needs_foreground_read()))
            {
                cx.emit(Action::Follow);
            } else {
                self.follow(cx);
            }
        } else {
            self.pages.close_review();
            self.commands.cancel_loading(cx);
            self.cancel_terminal(cx);
            if let Some(changes) = &mut self.changes {
                changes.suspend(cx);
            }
            cx.cancel("history");
            cx.cancel("outbox");
            self.cancel_reconnect(cx);
            self.stop_follow(cx);
            self.live.failed_at = None;
            if !matches!(self.capture, super::media::Capture::Picking) {
                self.stop_media(cx);
            }
        }
        self.sync_catalog(active, cx);
    }
}

impl Paired {
    pub fn new(list: impl Fn() -> Result<Vec<Computer>, Failure> + Send + Sync + 'static) -> Self {
        Self {
            list: Arc::new(list),
            foreground: true,
            next_host: 0,
            next_retry: 0,
            recover_saved: cfg!(target_os = "ios"),
            link: None,
            link_error: None,
            screen: Screen::Start,
            relay: None,
            present: None,
            task_input: None,
            review_link: None,
            incoming: None,
            restore: None,
            mode: ThemeMode::default(),
        }
    }

    pub fn with_relay(mut self, read: relay::Read) -> Self {
        self.relay = Some(read);
        self
    }

    pub fn with_restore(
        mut self,
        restore: impl FnOnce() -> Result<Launch, Failure> + Send + 'static,
    ) -> Self {
        self.recover_saved = true;
        self.restore = Some(Box::new(restore));
        self
    }

    fn select(&mut self, host: &Computer, cx: &mut Context<Action>) {
        if let Some(remember) = &host.remember {
            if let Err(reason) = remember() {
                self.clear_link(cx);
                self.screen = Screen::Error(reason);
                return;
            }
        }
        self.connect(host, false, cx);
    }

    fn connect(&mut self, host: &Computer, retry: bool, cx: &mut Context<Action>) {
        if self.recover_saved && !host.task {
            self.next_retry = self.next_retry.wrapping_add(1);
            self.screen = Screen::Waiting(Box::new(reconnect::Waiting::new(
                host,
                self.next_retry,
                retry,
                self.foreground,
            )));
            if !self.foreground {
                return;
            }
        } else {
            self.screen = Screen::Loading;
        }
        let connect = host.connect.clone();
        let origin = host.origin.clone();
        let management = if cfg!(any(test, target_os = "ios")) {
            ManagementPage::current(host)
        } else {
            None
        };
        cx.latest("computers", move || {
            let mut event = connect().unwrap_or_else(Event::Failed);
            if let Event::Connected(catalog) = &mut event {
                let catalog = Arc::make_mut(catalog);
                catalog.origin = origin;
                catalog.management = management;
            }
            Action::Connection(event)
        });
    }

    fn reload_hosts(&mut self, cx: &mut Context<Action>) {
        let list = self.list.clone();
        self.screen = Screen::Loading;
        cx.latest("computers", move || {
            Action::Connection(match list() {
                Ok(hosts) => Event::Found(Arc::new(hosts)),
                Err(error) => Event::Failed(error),
            })
        });
    }

    fn reset(&mut self, cx: &mut Context<Action>) {
        self.clear_link(cx);
        cx.cancel("outbox");
        if let Screen::Open(inbox) = &mut self.screen {
            inbox.cancel_terminal(cx);
            if let Some(queue) = &mut inbox.outbox {
                queue.activate(false);
            }
        }
        cx.cancel("computers");
        cx.cancel("directory-reconnect");
        cx.cancel("directory-refresh");
        cx.cancel("retry-delay");
        cx.cancel("tasks");
        cx.cancel("history");
        cx.cancel("message-copy");
        cx.cancel("follow");
        cx.cancel("opening");
        cx.cancel("media");
        cx.cancel("recognition-timeout");
        cx.cancel("page");
        cx.cancel("diff");
        cx.cancel("thread-models");
        cx.cancel("pairing-input");
        self.screen = if self.present.is_some() {
            Screen::Setup(setup::Page::Intro)
        } else {
            Screen::Start
        };
    }
}

#[cfg(test)]
mod tests;

impl App for Paired {
    type Action = Action;

    fn start(&mut self, cx: &mut Context<Action>) {
        if let Some(restore) = self.restore.take() {
            self.screen = Screen::Loading;
            cx.latest("computers", move || {
                Action::Connection(match restore() {
                    Ok(Launch::Setup) => Event::InitialSetup,
                    Ok(Launch::Choose(hosts)) => Event::Found(Arc::new(hosts)),
                    Ok(Launch::Resume(host)) => Event::Resume(host),
                    Err(error) => Event::Failed(error),
                })
            });
        }
    }

    fn open_url(&self, url: &str) -> Option<Action> {
        if self.link.is_some() {
            return None;
        }
        if !url.starts_with("bruhs://pair") {
            return self.prompt_link(url);
        }
        if !matches!(
            url.split('?').next(),
            Some("bruhs://pair" | "bruhs://pair/")
        ) || !self.can_review_link()
        {
            return None;
        }
        let review = self.review_link.as_ref()?;
        let offer = review(url).map(Arc::new);
        Some(Action::Connection(Event::Setup(Setup::Incoming(offer))))
    }

    fn activation_changed(&mut self, active: bool, cx: &mut Context<Action>) {
        #[cfg(all(target_os = "ios", debug_assertions))]
        if active {
            if let Ok(nonce) = std::env::var("BRUHS_SMOKE_ID") {
                if !nonce.is_empty() && nonce.bytes().all(|b| b.is_ascii_digit()) {
                    let _ = std::fs::write(
                        std::env::temp_dir().join(format!("bruhs-frame-{nonce}")),
                        [],
                    );
                }
            }
        }
        self.foreground = active;
        if !active {
            self.pause_link(cx);
            self.pause_connect(cx);
        }
        let active = active && self.incoming.is_none() && self.link.is_none();
        if let Screen::Relay(page) = &mut self.screen {
            if !active {
                page.deactivate(cx);
            }
        }
        if let Screen::Tasks(board) = &mut self.screen {
            board.activate(active, cx);
        }
        if let Screen::Open(inbox) = &mut self.screen {
            inbox.set_foreground(active, cx);
        }
    }

    fn suspended_document(&self) -> Option<peel::DocumentId> {
        if !self.foreground || self.incoming.is_some() || self.link.is_some() {
            return None;
        }
        let Screen::Open(inbox) = &self.screen else {
            return None;
        };
        if !inbox.foreground || inbox.opening.is_some() {
            return None;
        }
        if inbox.changes.is_none() && !inbox.reviewing_thread_access() {
            return None;
        }
        match inbox.history.as_ref()? {
            super::History::Ready(transcript) => Some(transcript.document.clone()),
            _ => None,
        }
    }

    fn bottom_safe_area_limit(&self) -> Option<u16> {
        if self.incoming.is_some() || self.link.is_some() {
            return None;
        }
        if let Screen::Open(inbox) = &self.screen {
            inbox.bottom_safe_area_limit()
        } else {
            None
        }
    }

    fn theme(&self) -> Option<Theme> {
        if let Screen::Open(inbox) = &self.screen {
            return inbox.theme();
        }
        Some(crate::appearance::theme_for(self.mode))
    }

    fn system_appearance_changed(&mut self, dark: bool) {
        self.mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if let Screen::Open(inbox) = &mut self.screen {
            inbox.system_appearance_changed(dark);
        }
    }

    fn view(&self) -> View<Action> {
        self.view_for(peel::Rect {
            width: 390.,
            height: 844.,
            ..Default::default()
        })
    }

    fn view_for(&self, bounds: peel::Rect) -> View<Action> {
        if let Some(error) = self.link_error {
            if self.incoming.is_none()
                && matches!(&self.screen, Screen::Open(_) | Screen::Choose(_, _))
            {
                return self.link_notice(error, bounds);
            }
        }
        self.page(bounds)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        if let Screen::Open(inbox) = &self.screen {
            if inbox
                .opening
                .as_ref()
                .is_some_and(|opening| opening.external.is_some())
            {
                match action {
                    Action::Creation(_) | Action::Connection(Event::Failed(_)) => {}
                    Action::Connection(Event::Disconnect)
                        if inbox.creation_access == super::creation::Access::Retry => {}
                    _ => return,
                }
            }
            if let Some(review) = &self.link {
                match action {
                    Action::Connection(Event::Linked(_) | Event::Failed(_)) => {}
                    Action::Connection(Event::Disconnect | Event::List) if !review.saving() => {}
                    _ => return,
                }
            }
        }
        let Action::Connection(event) = action else {
            if let Screen::Open(inbox) = &mut self.screen {
                inbox.update(action, cx);
                inbox.sync_catalog(false, cx);
                if self.incoming.is_some() {
                    inbox.stop_follow(cx);
                    cx.cancel("outbox");
                }
            }
            return;
        };
        if self.incoming.is_some() {
            match event {
                Event::Setup(event) => self.incoming_action(event, cx),
                Event::Failed(reason) => {
                    self.reset(cx);
                    self.screen = Screen::Error(reason);
                }
                _ => {}
            }
            return;
        }
        if matches!(&self.screen, Screen::Open(inbox) if inbox.commands.terminal.is_some())
            && !matches!(event, Event::Failed(_))
        {
            return;
        }
        if matches!(&self.screen, Screen::Relay(_)) && !matches!(event, Event::Relay(_)) {
            return;
        }
        if matches!(&self.screen, Screen::Management(page) if page.busy())
            && !matches!(event, Event::Management(_))
        {
            return;
        }
        if matches!(&self.screen, Screen::Tasks(board) if board.busy())
            && !matches!(event, Event::Tasks(_) | Event::Failed(_))
        {
            return;
        }
        if matches!(self.screen, Screen::Setup(setup::Page::Pairing))
            && !matches!(event, Event::Setup(Setup::Finished(_)))
        {
            return;
        }
        match event {
            Event::Linked(event) => self.link_action(event, cx),
            Event::OpenRelay => {
                if self.foreground && matches!(self.screen, Screen::Setup(setup::Page::Advanced)) {
                    if let Some(read) = &self.relay {
                        self.screen = Screen::Relay(relay::Page::new(read.clone(), cx));
                    }
                }
            }
            Event::Relay(edit) => {
                if let Screen::Relay(page) = &mut self.screen {
                    if page.update(edit, self.foreground, cx) {
                        self.screen = Screen::Setup(setup::Page::Advanced);
                        cx.focus("private-relay");
                    }
                }
            }
            Event::Manage if self.link.is_some() => {}
            Event::Manage => {
                if let Screen::Choose(hosts, _) = &self.screen {
                    if hosts.iter().any(|h| h.manage.is_some()) {
                        self.link_error = None;
                        self.screen = Screen::Management(management::Page::new(hosts));
                        cx.focus("managed-hosts");
                    }
                }
            }
            Event::Management(edit) => match &mut self.screen {
                Screen::Management(page) => page.update(edit, self.foreground, cx),
                Screen::Open(inbox) if self.foreground => {
                    if let Some(page) = ManagementPage::edit_current(inbox, edit, cx) {
                        self.reset(cx);
                        self.screen = Screen::Management(*page);
                    }
                }
                _ => {}
            },
            Event::Tasks(edit) => {
                if let Screen::Tasks(board) = &mut self.screen {
                    board.update(edit, cx);
                }
            }
            Event::TaskHost(connection) => {
                if matches!(self.screen, Screen::Loading) {
                    let mut board = tasks::Board::new(Arc::unwrap_or_clone(connection));
                    board.start(self.foreground, cx);
                    self.screen = Screen::Tasks(Box::new(board));
                }
            }
            Event::Setup(Setup::Incoming(offer)) => self.show_link(offer, cx),
            Event::Setup(event) => self.setup_action(event, cx),
            Event::Disconnect => self.reset(cx),
            Event::InitialSetup => {
                if matches!(self.screen, Screen::Loading) {
                    if self.present.is_some()
                        && self.link.as_ref().is_some_and(|review| review.can_pair())
                    {
                        self.screen = Screen::Setup(setup::Page::Intro);
                    } else {
                        self.reset(cx);
                    }
                }
            }
            Event::Resume(host) => {
                if matches!(self.screen, Screen::Loading) {
                    if host.task {
                        self.clear_link(cx);
                    }
                    self.connect(&host, false, cx);
                }
            }
            Event::Reconnect(key) => {
                if let Screen::Waiting(page) = &self.screen {
                    if self.foreground && page.can_retry(key) {
                        self.connect(&page.host.clone(), true, cx);
                    }
                }
            }
            Event::RetryReady(key) => {
                if let Screen::Waiting(page) = &mut self.screen {
                    page.ready(key);
                }
            }
            Event::List => {
                self.reset(cx);
                self.reload_hosts(cx);
            }
            Event::Found(hosts) => {
                if matches!(self.screen, Screen::Loading) {
                    self.show_hosts(hosts);
                }
            }
            Event::Choose(key) => {
                let Screen::Choose(hosts, rows) = &self.screen else {
                    return;
                };
                if !self.foreground {
                    return;
                }
                let Some(index) = rows.position(key) else {
                    return;
                };
                let Some(host) = selection::eligible_hosts(hosts, self.link.is_some())
                    .nth(index)
                    .cloned()
                else {
                    return;
                };
                self.link_error = None;
                self.select(&host, cx);
            }
            Event::Connected(catalog) => {
                if matches!(self.screen, Screen::Choose(..) | Screen::Setup(_))
                    || self.link.is_some() && matches!(self.screen, Screen::Loading)
                {
                    return;
                }
                let Catalog {
                    save_link,
                    management,
                    origin,
                    threads,
                    outbox,
                    pins,
                    directory,
                    read,
                    watch,
                    connection,
                } = Arc::unwrap_or_clone(catalog);
                if let Ok(mut inbox) = Inbox::new(threads, pins) {
                    inbox.pages.appearance = connection.as_ref().and_then(|c| c.appearance);
                    inbox.system_appearance_changed(self.mode == ThemeMode::Dark);
                    inbox.reader = Some(read);
                    inbox.live.watch = watch;
                    inbox.pages.management = management;
                    inbox.pages.origin = origin;
                    inbox.pages.connection = connection;
                    inbox.outbox = outbox;
                    inbox.save_link = save_link;
                    self.attach_link(&inbox);
                    inbox.foreground = self.foreground && self.link.is_none();
                    if let Some(queue) = &mut inbox.outbox {
                        queue.activate(inbox.foreground);
                        inbox.deliver_next(cx);
                    }
                    inbox.refresh();
                    if self.recover_saved {
                        inbox.catalog.read = directory;
                        inbox.sync_catalog(false, cx);
                    }
                    inbox.read_only = true;
                    self.screen = Screen::Open(Box::new(inbox));
                } else {
                    self.clear_link(cx);
                    self.screen = Screen::Error(Failure::Unavailable);
                }
            }
            Event::Failed(reason) => {
                self.clear_link(cx);
                if let Screen::Waiting(page) = &mut self.screen {
                    if reason == Failure::Unavailable {
                        page.failed(cx);
                        return;
                    }
                }
                self.reset(cx);
                self.screen = Screen::Error(reason);
            }
        }
    }
}

impl Paired {
    fn page(&self, bounds: peel::Rect) -> View<Action> {
        if let Screen::Open(inbox) = &self.screen {
            if let Some(review) = &self.link {
                return review.view(inbox, self.foreground, self.mode, bounds);
            }
            if let Some(offer) = inbox.opening.as_ref().and_then(|o| o.external.as_ref()) {
                if let Some(view) = inbox.creation_access.view() {
                    return view;
                }
                return linked::Review::new(offer.clone()).view(
                    inbox,
                    self.foreground,
                    self.mode,
                    bounds,
                );
            }
        }
        if let Some(page) = &self.incoming {
            return self.setup_view(page, bounds);
        }
        let leave =
            |title| button("disconnect", title, Action::Connection(Event::Disconnect)).height(44);
        let list = |title| button("computers", title, Action::Connection(Event::List)).height(44);
        let mut views = vec![heading("connections", "Paired computers")];
        match &self.screen {
            Screen::Setup(page) => return self.setup_view(page, bounds),
            Screen::Start => {
                views.push(label("mode", "Choose a computer to view conversations."));
                views.push(list("Show saved computers"));
            }
            Screen::Waiting(page) => return page.view(self.foreground, self.mode, bounds),
            Screen::Loading => {
                views.push(label("loading", "Loading…"));
                views.push(leave("Cancel"));
            }
            Screen::Error(error) => return self.connection_error(*error, bounds),
            Screen::Relay(page) => return page.view(self.mode, bounds),
            Screen::Management(page) => return page.view(self.mode, bounds),
            Screen::Choose(hosts, rows)
                if (cfg!(target_os = "ios") || self.link.is_some()) && !hosts.is_empty() =>
            {
                return self.chooser(hosts, rows, bounds)
            }
            Screen::Choose(hosts, rows) => {
                if rows.items().is_empty() {
                    views.push(label("empty", "No paired computers on this device."));
                    views.push(list("Refresh"));
                } else {
                    views.push(list_box("hosts", "Computers", rows.clone(), |key| {
                        Action::Connection(Event::Choose(key))
                    }));
                    if hosts.iter().any(|host| host.manage.is_some()) {
                        views.push(
                            button(
                                "manage-connections",
                                "Manage connections",
                                Action::Connection(Event::Manage),
                            )
                            .height(44),
                        );
                    }
                }
                views.push(leave("Back"));
            }
            Screen::Open(inbox) if inbox.opened().is_some() && !inbox.phone_layout() => {
                return column([
                    leave("Disconnect").enabled(!inbox.commands.busy()),
                    inbox.view_for(bounds),
                ])
                .gap(0)
            }
            Screen::Open(inbox) => return inbox.view_for(bounds),
            Screen::Tasks(board) => return board.view_for_mode(bounds, self.mode),
        }
        column(views).padding(16)
    }
}
