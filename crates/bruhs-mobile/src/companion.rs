use bruhs_device::DeviceStore;
use bruhs_mobile_client::{
    client::{pair_desktop, HostClient, TextSource},
    delivery::{self, Recovery},
    host::{origin_of, parse_pairing, Authority, Host, Pairing},
    transport::HttpsTransport,
    vault::{Drafts, QueuedPrompt, ThreadWorkspace, Vault},
    ClientResult, Failure, FailureKind,
};
use bruhs_models::{mobile::*, Uuid};
use bruhs_ui::{
    banner::{banner, BannerTone},
    button::{web_button, ButtonState, WebButtonSize, WebButtonVariant},
    checkbox::{Checkbox, ChoiceKind},
    copy_feedback::CopyFeedback,
    empty_state::EmptyState,
    input::InputEvent,
    page_header::page_title,
    press::Pressable,
    text_field::TextField,
    theme,
};
use gpui::{prelude::*, *};
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::runtime::Runtime;

mod composer;
mod connections;
mod creation;
mod diff;
mod directory;
mod inbox;
mod links;
mod media;
mod models;
mod navigation;
mod offline;
mod pages;
mod question;
mod render;
mod reply;
mod settings;
mod tools;
use question::QuestionForm;
mod tasks;
use bruhs_mobile_client::vault::UncertainTask;
use bruhs_models::ids::ThreadId;
const DEVELOPMENT: bool = cfg!(debug_assertions);

#[derive(Clone)]
enum Source {
    Terminal,
    Diff,
    Message(usize, String),
    QuestionLink(String, MobileQuestion),
}
struct Reader {
    source: Source,
    page: MobileTextPage,
    previous: Vec<usize>,
}

enum ConnectionPage {
    Home,
    Pair,
    ReadingCode,
    Advanced,
    Manual,
    Paste,
    Task,
    Relay,
    Review(Arc<Pairing>),
}

pub struct Companion {
    runtime: Runtime,
    speech: media::Speech,
    transport: ClientResult<HttpsTransport>,
    relay_origin: Option<String>,
    vault: Vault<DeviceStore>,
    hosts: Vec<Host>,
    selected: Option<Host>,
    linked: Option<links::Linked>,
    access: bool,
    removal: Option<links::Removal>,
    transcript: ScrollHandle,
    directory_scroll: ScrollHandle,
    connection_page: ConnectionPage,
    pairing_art: Option<Arc<RenderImage>>,
    brand_mark: Option<Arc<RenderImage>>,
    offline_art: Option<Arc<RenderImage>>,
    address: TextField,
    token: TextField,
    terminal_text: TextField,
    draft: TextField,
    drafts: Drafts,
    session: Option<MobileSessionInfo>,
    threads: Vec<MobileThread>,
    search: TextField,
    repository: TextField,
    project_search: TextField,
    pages: pages::Pages,
    source: creation::SourceChoice,
    creating: bool,
    new_model: Option<bruhs_models::runtime_models::ModelChoice>,
    collapsed: std::collections::BTreeSet<(u8, String)>,
    message_actions: Option<usize>,
    copied: CopyFeedback,
    thread_limit: usize,
    filter: directory::Filter,
    inbox: inbox::Inbox,
    tray: Option<tools::Tray>,
    catalog_at: Option<std::time::Instant>,
    workspace: ThreadWorkspace,
    prompt_access_until: Option<i64>,
    thread: Option<MobileThreadSnapshot>,
    text: Option<Reader>,
    question: Option<QuestionForm>,
    tasks: Option<bruhs_mobile_client::tasks::TaskSnapshot>,
    task_id: Option<ThreadId>,
    task_form: Option<tasks::TaskForm>,
    task_pending: Option<UncertainTask>,
    task_checked: bool,
    pending: Option<MobileCommand>,
    online: bool,
    expired: bool,
    status: Option<(BannerTone, String)>,
    operation: Option<tokio::task::AbortHandle>,
    generation: u64,
    foreground: bool,
    feed: Option<Task<()>>,
    retry_feed: Option<std::time::Instant>,
    session_at: Option<std::time::Instant>,
    _subscriptions: Vec<Subscription>,
}
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(i64::MAX)
}
impl Companion {
    pub fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let mut vault = Vault::new(DeviceStore, DEVELOPMENT);
        if let Ok(choice) = vault.appearance() {
            cx.set_global(crate::AppearanceChoice(choice));
            crate::sync_appearance(window, cx);
        }
        let launch = vault.cleanup_removed().and_then(|()| vault.launch_hosts());
        Self::from_launch(vault, launch, window, cx)
    }

    fn from_launch(
        vault: Vault<DeviceStore>,
        launch: ClientResult<(Vec<Host>, Option<Uuid>)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let (hosts, last_host, status) = match launch {
            Ok((hosts, last)) => (hosts, last, None),
            Err(e) => (Vec::new(), None, Some((BannerTone::Error, e.to_string()))),
        };
        let address = TextField::new(false, window, cx);
        address.set_placeholder("Paste pairing link", window, cx);
        let address_changed = address.subscribe(cx, |_: &mut Self, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let search = TextField::new(false, window, cx);
        search.set_placeholder("Search threads", window, cx);
        let search_changed = search.subscribe(cx, |this: &mut Self, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.thread_limit = PAGE_SIZE;
                this.directory_scroll.set_offset(Point::default());
                cx.notify();
            }
        });
        let project_search = TextField::new(false, window, cx);
        project_search.set_placeholder("Search projects", window, cx);
        let project_changed = project_search.subscribe(cx, |_: &mut Self, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let repository = TextField::new(false, window, cx);
        repository.set_placeholder("owner/repository", window, cx);
        let repository_changed = repository.subscribe(cx, |_: &mut Self, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let terminal_text = TextField::new(false, window, cx);
        terminal_text.set_placeholder("Type text, then send", window, cx);
        let token = TextField::new(false, window, cx);
        token.set_placeholder("Task host token", window, cx);
        if let TextField::Line(field) = &token {
            field.update(cx, |state, cx| state.set_masked(true, window, cx));
        }
        let draft = TextField::Area(
            cx.new(|cx| bruhs_ui::input::TextareaState::new(window, cx).auto_grow(1, 5)),
        );
        draft.set_placeholder("Message Bruhs", window, cx);
        let changed = draft.subscribe(cx, |this: &mut Self, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.save_draft(cx);
                cx.notify();
            } else if this.creating && matches!(event, InputEvent::Focus | InputEvent::Blur) {
                cx.notify();
            }
        });
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.foreground = window.is_window_active();
            this.speech.foreground(this.foreground);
            if !this.foreground {
                this.cancel();
                this.online = false;
            } else {
                this.refresh(window, cx);
            }
            cx.notify();
        });
        cx.spawn(async move |view, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(REFRESH_MS))
                .await;
            if view
                .update_in(cx, |this, window, cx| {
                    if this.feed.is_none()
                        || this.pending.is_some()
                        || !this.online
                        || this
                            .session_at
                            .is_none_or(|at| at.elapsed() >= Duration::from_secs(8))
                    {
                        this.refresh(window, cx);
                    }
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        let pairing_art = connections::pairing_art(window, cx);
        let resume = hosts
            .iter()
            .find(|host| Some(host.id) == last_host)
            .cloned();
        let mut relay_origin = None;
        let transport = vault.relay().and_then(|profile| match profile {
            Some(p) => {
                relay_origin = Some(p.origin().to_owned());
                HttpsTransport::with_relay(&p)
            }
            None => HttpsTransport::new(),
        });
        let mut companion = Self {
            speech: media::Speech::new(),
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("mobile I/O runtime"),
            transport,
            relay_origin,
            vault,
            hosts,
            selected: None,
            linked: None,
            access: false,
            removal: None,
            transcript: ScrollHandle::new(),
            directory_scroll: ScrollHandle::new(),
            connection_page: ConnectionPage::Home,
            pairing_art,
            brand_mark: creation::brand_mark(window, cx),
            offline_art: offline::art(window, cx),
            address,
            token,
            terminal_text,
            draft,
            drafts: Drafts::new(),
            session: None,
            threads: vec![],
            search,
            repository,
            project_search,
            pages: Default::default(),
            source: Default::default(),
            creating: false,
            new_model: None,
            collapsed: Default::default(),
            message_actions: None,
            copied: CopyFeedback::default(),
            thread_limit: PAGE_SIZE,
            filter: directory::Filter::Recent,
            inbox: Default::default(),
            tray: None,
            catalog_at: None,
            workspace: ThreadWorkspace::default(),
            prompt_access_until: None,
            thread: None,
            text: None,
            question: None,
            tasks: None,
            task_id: None,
            task_form: None,
            task_pending: None,
            task_checked: false,
            pending: None,
            online: false,
            expired: false,
            status,
            operation: None,
            generation: 0,
            foreground: true,
            feed: None,
            retry_feed: None,
            session_at: None,
            _subscriptions: vec![
                changed,
                address_changed,
                search_changed,
                project_changed,
                repository_changed,
                activation,
            ],
        };
        if resume.is_some() {
            companion.select(resume, window, cx);
        }
        companion
    }
    pub fn open_link(&mut self, url: &str, w: &mut Window, cx: &mut Context<'_, Self>) {
        if url.starts_with("bruhs://pair") {
            match parse_pairing(url, DEVELOPMENT) {
                Ok(pairing) => {
                    self.select(None, w, cx);
                    self.connection_page = ConnectionPage::Review(Arc::new(pairing));
                }
                Err(error) => self.status = Some((BannerTone::Error, error.message)),
            }
        } else {
            match bruhs_models::logic::app_link::parse_prompt_link(url) {
                Ok(Some(link)) => {
                    self.cancel();
                    self.speech.cancel();
                    self.thread = None;
                    self.text = None;
                    self.linked = Some(links::Linked::new(link));
                    self.status = None;
                }
                Err(error) => self.status = Some((BannerTone::Error, error.to_string())),
                Ok(None) => {}
            }
        }
        cx.notify();
    }
    fn cancel(&mut self) {
        self.generation += 1;
        self.feed = None;
        self.retry_feed = None;
        if let Some(task) = self.operation.take() {
            task.abort();
        }
    }
    fn run<R: Send + 'static>(
        &mut self,
        cx: &mut Context<'_, Self>,
        work: impl Future<Output = ClientResult<R>> + Send + 'static,
        done: impl FnOnce(&mut Self, R, &mut Window, &mut Context<'_, Self>) + 'static,
    ) {
        if self.operation.is_some() || !self.foreground {
            return;
        }
        let generation = self.generation;
        let job = self.runtime.spawn(work);
        self.operation = Some(job.abort_handle());
        cx.spawn(async move |this, cx| {
            let result = job.await.unwrap_or_else(|_| {
                Err(Failure::new(
                    FailureKind::Network,
                    "The request was interrupted.",
                ))
            });
            let _ = this.update_in(cx, |this, w, cx| {
                if generation != this.generation {
                    return;
                }
                this.operation = None;
                match result {
                    Ok(v) => done(this, v, w, cx),
                    Err(e) => {
                        this.request_failed(e, w, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn request_failed(&mut self, error: Failure, w: &mut Window, cx: &mut Context<'_, Self>) {
        self.online = false;
        self.session = None;
        // A failed background read is connection state. Never replace a
        // command's delivery warning or a pairing failure with a retry.
        self.inbox.waiting_for_retry = false;
        self.inbox.disconnected = error.kind == FailureKind::Network
            && error.delivery.is_none()
            && self.pending.is_none()
            && self.has_dock()
            && !self.creating;
        if self.inbox.disconnected {
            return;
        }
        if error.kind == FailureKind::Unauthorized {
            if let Some(host) = self.selected.clone() {
                let cleared = self
                    .vault
                    .save_drafts(&host, &Drafts::new())
                    .and_then(|()| {
                        if host.authority == Authority::Desktop {
                            self.vault
                                .save_workspace(&host, &ThreadWorkspace::default())?;
                            self.vault.save_pending(&host, None)?;
                        }
                        Ok(())
                    });
                self.select(None, w, cx);
                self.selected = Some(host);
                self.expired = true;
                self.access = true;
                if let Err(storage) = cleared {
                    self.status = Some((
                        BannerTone::Error,
                        format!("{} {}", error.message, storage.message),
                    ));
                    return;
                }
            }
        }
        self.status = Some((BannerTone::Error, error.message));
    }
    fn client(&mut self) -> Option<HostClient<HttpsTransport>> {
        let transport = match &self.transport {
            Ok(t) => t.clone(),
            Err(e) => {
                self.status = Some((BannerTone::Error, e.to_string()));
                return None;
            }
        };
        HostClient::new(self.selected.clone()?, transport, DEVELOPMENT).ok()
    }
    fn review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match parse_pairing(&self.address.value(cx), DEVELOPMENT) {
            Ok(p) => {
                self.connection_page = ConnectionPage::Review(Arc::new(p));
                window.blur(cx);
                self.status = None;
                self.address.set_value("", window, cx);
            }
            Err(e) => self.status = Some((BannerTone::Error, e.message)),
        }
        cx.notify();
    }
    fn pair(&mut self, cx: &mut Context<'_, Self>) {
        let Ok(transport) = &self.transport else {
            self.status = Some((
                BannerTone::Error,
                "Device trust settings are unavailable.".into(),
            ));
            return;
        };
        let transport = transport.clone();
        let ConnectionPage::Review(p) = &self.connection_page else {
            return;
        };
        let p = Arc::clone(p);
        self.status = None;
        self.run(
            cx,
            async move {
                let r = pair_desktop(&transport, &p, "Bruhs mobile", DEVELOPMENT).await?;
                Ok(Host {
                    id: r.device.id,
                    name: p.origin.clone(),
                    origin: p.origin.clone(),
                    authority: Authority::Desktop,
                    token: r.token,
                    expires_at_ms: Some(r.device.expires_at_ms),
                    pin: p.pin.map(|pin| pin.to_string()),
                    addresses: p.addresses.clone(),
                    peer: p.paired_peer(r.relay_token)?,
                })
            },
            Self::save_host,
        );
    }
    fn add_tasks(&mut self, cx: &mut Context<'_, Self>) {
        let outcome = origin_of(&self.address.value(cx), DEVELOPMENT).and_then(|origin| {
            let h = Host {
                id: Uuid::new_v4(),
                name: origin.clone(),
                origin,
                authority: Authority::Tasks,
                token: self.token.value(cx).to_string(),
                expires_at_ms: None,
                pin: None,
                addresses: Vec::new(),
                peer: None,
            };
            let t = self
                .transport
                .as_ref()
                .map_err(|e| Failure::new(e.kind, &e.message))?
                .clone();
            Ok((HostClient::new(h.clone(), t, DEVELOPMENT)?, h))
        });
        match outcome {
            Ok((client, h)) => self.run(
                cx,
                async move {
                    client.tasks().await?;
                    Ok(h)
                },
                Self::save_host,
            ),
            Err(e) => {
                self.status = Some((BannerTone::Error, e.message));
                cx.notify();
            }
        }
    }
    fn save_host(&mut self, h: Host, w: &mut Window, cx: &mut Context<'_, Self>) {
        match self.vault.save_host(&h) {
            Ok(()) => {
                self.hosts.retain(|v| v.id != h.id);
                self.hosts.push(h.clone());
                self.address.set_value("", w, cx);
                self.token.set_value("", w, cx);
                w.blur(cx);
                self.select(Some(h), w, cx);
                if self.selected.is_some() && self.status.is_none() {
                    bruhs_device::pairing_feedback();
                }
            }
            Err(e) => self.status = Some((BannerTone::Error, e.message)),
        }
    }
    fn select(&mut self, h: Option<Host>, w: &mut Window, cx: &mut Context<'_, Self>) {
        self.cancel();
        self.speech.cancel();
        self.selected = None;
        self.expired = false;
        self.access = false;
        self.removal = None;
        self.directory_scroll = ScrollHandle::new();
        if let Some(link) = &mut self.linked {
            link.reset_host();
        }
        self.thread = None;
        self.question = None;
        self.text = None;
        self.session = None;
        self.pending = None;
        self.tasks = None;
        self.task_id = None;
        self.task_form = None;
        self.task_pending = None;
        self.task_checked = false;
        self.threads.clear();
        self.filter = directory::Filter::Recent;
        self.inbox = Default::default();
        self.pages = Default::default();
        self.source = Default::default();
        self.project_search.set_value("", w, cx);
        self.tray = None;
        self.search.set_value("", w, cx);
        self.repository.set_value("", w, cx);
        self.creating = false;
        self.new_model = None;
        self.collapsed.clear();
        self.message_actions = None;
        self.thread_limit = PAGE_SIZE;
        self.catalog_at = None;
        self.workspace = ThreadWorkspace::default();
        self.prompt_access_until = None;
        self.drafts.clear();
        self.online = false;
        self.status = None;
        self.connection_page = ConnectionPage::Home;
        self.draft.set_value("", w, cx);
        self.token.set_value("", w, cx);
        self.address.set_value("", w, cx);
        self.address.set_placeholder("Paste pairing link", w, cx);
        if let Some(h) = h {
            let records = self.vault.drafts(&h).and_then(|drafts| {
                let pending = if h.authority == Authority::Desktop {
                    self.vault.pending(&h)?
                } else {
                    None
                };
                let marker = if h.authority == Authority::Tasks {
                    self.vault.task_pending(&h)?
                } else {
                    None
                };
                let workspace = if h.authority == Authority::Desktop {
                    self.vault.workspace(&h)?
                } else {
                    ThreadWorkspace::default()
                };
                Ok((drafts, pending, marker, workspace))
            });
            match records {
                Ok((d, p, marker, workspace)) => {
                    self.workspace = workspace;
                    if let Err(error) = self.vault.remember_host(&h) {
                        self.status = Some((BannerTone::Error, error.message));
                    }
                    self.task_pending = marker;
                    self.selected = Some(h);
                    self.drafts = d;
                    self.pending = p;
                    self.refresh(w, cx);
                }
                Err(e) => self.status = Some((BannerTone::Error, e.message)),
            }
        }
        cx.notify();
    }
    fn refresh(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        if self.operation.is_some() || !self.foreground || self.expired {
            return;
        }
        let Some(client) = self.client() else { return };
        if client.host().authority == Authority::Tasks {
            self.run(cx, async move { client.tasks().await }, |this, t, _, _| {
                this.tasks = Some(t);
                this.task_checked = this.task_pending.is_some();
                this.online = true;
            });
            return;
        }
        let thread = self.thread.as_ref().map(|s| s.thread.id.clone());
        let reading = self.text.is_some() || self.feed.is_some();
        let read_catalog = self
            .catalog_at
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(8));
        let linked = self.linked.as_ref().and_then(links::Linked::poll_id);
        self.run(
            cx,
            async move {
                let session = client.session().await?;
                if session.device.revoked || session.device.expires_at_ms <= now_ms() {
                    return Err(Failure::new(
                        FailureKind::Unauthorized,
                        "This pairing has expired or been revoked. Pair again.",
                    ));
                }
                let (page, snapshot) = if reading {
                    (None, None)
                } else if let Some(id) = thread {
                    (None, Some(client.thread(&id, None).await?))
                } else if read_catalog {
                    (Some(client.thread_catalog().await?), None)
                } else {
                    (None, None)
                };
                let link = if let Some(id) = linked {
                    Some(client.linked_draft(id).await?)
                } else {
                    None
                };
                Ok((session, page, snapshot, link))
            },
            |this, (session, page, snapshot, link), w, cx| {
                if !this.online && this.pending.is_none() {
                    this.status = None;
                }
                if let (Some(_), Recovery::Receipt(r)) = (
                    &this.pending,
                    delivery::recover_delivery(this.pending.as_ref(), &session),
                ) {
                    let receipt = r.clone();
                    this.receipt(receipt, w, cx);
                }
                let created = this.linked.as_mut().zip(link).and_then(|(view, link)| {
                    view.state = Some(link.state);
                    view.new_thread_ready()
                });
                if this
                    .text
                    .as_ref()
                    .is_some_and(|r| matches!(r.source, Source::Diff | Source::QuestionLink(..)))
                    && !session.device.scopes.contains(&MobileScope::Diff)
                {
                    this.text = None;
                    this.status = Some((
                        BannerTone::Warning,
                        "Project preview access ended on the computer.".into(),
                    ));
                }
                this.prompt_access_until = session
                    .device
                    .scopes
                    .contains(&MobileScope::Prompt)
                    .then_some(session.device.expires_at_ms);
                this.session = Some(session);
                this.session_at = Some(std::time::Instant::now());
                if matches!(
                    this.text.as_ref().map(|t| &t.source),
                    Some(Source::Terminal)
                ) && this.feed.is_none()
                    && this
                        .retry_feed
                        .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
                {
                    this.watch_terminal(w, cx);
                }
                this.load_page(cx);
                this.online = true;
                this.inbox.disconnected = false;
                this.inbox.retry_at = None;
                this.inbox.waiting_for_retry = false;
                if let Some(page) = page {
                    this.threads = page;
                    this.catalog_at = Some(std::time::Instant::now());
                }
                if let Some(snapshot) = snapshot {
                    this.follow(&snapshot, cx);
                    this.merge_snapshot(snapshot);
                }
                if let Some(id) = created {
                    this.open_thread(id, w, cx);
                } else {
                    this.deliver_queued(cx);
                }
            },
        );
    }
    fn merge_snapshot(&mut self, mut snapshot: MobileThreadSnapshot) {
        if let Some(old) = &self.thread {
            let first = snapshot.messages.first().map(|m| m.index);
            if let Some(first) = first {
                let mut earlier: Vec<_> = old
                    .messages
                    .iter()
                    .filter(|m| m.index < first)
                    .cloned()
                    .collect();
                if !earlier.is_empty() {
                    earlier.append(&mut snapshot.messages);
                    snapshot.messages = earlier;
                    snapshot.next_before = old.next_before;
                }
            }
        }
        self.thread = Some(snapshot);
    }
    fn follow(&mut self, snapshot: &MobileThreadSnapshot, cx: &mut Context<'_, Self>) {
        if self.feed.is_some()
            || self
                .retry_feed
                .is_some_and(|at| at.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        let Some(client) = self.client() else { return };
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let generation = self.generation;
        let initial = snapshot.clone();
        let id = initial.thread.id.clone();
        self.runtime.spawn(async move {
            client.follow_thread(initial, tx).await;
        });
        self.feed = Some(cx.spawn(async move |this, cx| loop {
            let update = rx.recv().await;
            let keep = this.update_in(cx, |this, w, cx| {
                if generation != this.generation
                    || this.thread.as_ref().is_none_or(|t| t.thread.id != id)
                {
                    return false;
                }
                if let Some(Ok(snapshot)) = update {
                    this.merge_snapshot(snapshot);
                    cx.notify();
                    return true;
                }
                this.feed = None;
                this.retry_feed = Some(std::time::Instant::now());
                if matches!(
                    update,
                    Some(Err(bruhs_mobile_client::client::FeedError::Revoked))
                ) {
                    this.request_failed(
                        Failure::new(
                            FailureKind::Unauthorized,
                            "The computer ended this pairing. Pair again.",
                        ),
                        w,
                        cx,
                    );
                    cx.notify();
                }
                false
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        }));
    }
    fn open_thread(&mut self, id: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.blur(cx);
        self.cancel();
        let Some(c) = self.client() else { return };
        self.run(
            cx,
            async move { c.thread(&id, None).await },
            Self::show_thread,
        );
    }

    fn show_thread(
        &mut self,
        snapshot: MobileThreadSnapshot,
        w: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A sidebar switch can replace the composer without going through Back.
        self.speech.cancel();
        self.draft.set_placeholder("Message Bruhs", w, cx);
        let first = self
            .linked
            .as_ref()
            .and_then(|link| link.initial_prompt(&snapshot.thread.id))
            .map(|(text, send)| (text.to_owned(), send));
        let id = snapshot.thread.id.clone();
        let empty = snapshot.messages.is_empty() && snapshot.next_before.is_none();
        self.draft.set_value(
            self.drafts
                .get(&snapshot.thread.id)
                .cloned()
                .unwrap_or_default(),
            w,
            cx,
        );
        self.message_actions = None;
        self.tray = None;
        self.transcript = ScrollHandle::new();
        self.transcript.scroll_to_bottom();
        self.follow(&snapshot, cx);
        self.thread = Some(snapshot);
        self.linked = None;
        self.status = None;
        if let Some((text, send)) = first {
            let occupied = !self.draft.value(cx).is_empty();
            self.append_to_draft("\n", &text, w, cx);
            if send && !occupied && empty && self.status.is_none() && self.can_send_now() {
                self.send(
                    MobileAction::Prompt {
                        thread_id: id,
                        text,
                    },
                    cx,
                );
            } else if self.status.is_none() {
                self.status = Some((BannerTone::Info, "Review your draft before sending.".into()));
            }
        }
    }

    fn save_draft(&mut self, cx: &App) {
        let key = self
            .thread
            .as_ref()
            .map(|s| s.thread.id.as_str())
            .or_else(|| self.task_id.as_ref().map(ThreadId::as_str));
        if let (Some(key), Some(h)) = (key, &self.selected) {
            let text = self.draft.value(cx);
            if text.is_empty() {
                self.drafts.remove(key);
            } else {
                self.drafts.insert(key.into(), text.to_string());
            }
            if let Err(e) = self.vault.save_drafts(h, &self.drafts) {
                self.status = Some((BannerTone::Error, e.message));
            }
        }
    }
    fn allowed(&self, scope: MobileScope) -> bool {
        self.foreground
            && self.selected.as_ref().is_some_and(|h| {
                delivery::can_mutate(
                    h,
                    self.online,
                    self.pending.as_ref(),
                    self.session.as_ref(),
                    scope,
                    now_ms(),
                )
            })
    }
    fn send(&mut self, action: MobileAction, cx: &mut Context<'_, Self>) {
        self.send_with_id(Uuid::new_v4(), action, cx);
    }
    fn send_with_id(&mut self, id: Uuid, action: MobileAction, cx: &mut Context<'_, Self>) {
        if !self.allowed(action.scope()) {
            return;
        }
        self.cancel();
        let (Some(h), Some(session)) = (&self.selected, &self.session) else {
            return;
        };
        let cmd = MobileCommand {
            id,
            sequence: session.next_sequence,
            action,
        };
        match self.vault.save_pending(h, Some(&cmd)) {
            Ok(()) => {
                self.pending = Some(cmd.clone());
                self.post(cmd, cx);
            }
            Err(e) => {
                self.status = Some((BannerTone::Error, e.message));
                cx.notify();
            }
        }
    }
    fn post(&mut self, cmd: MobileCommand, cx: &mut Context<'_, Self>) {
        let Some(c) = self.client() else { return };
        // Only offer recovery after checking the sequence with the computer.
        self.session = None;
        self.run(
            cx,
            async move { c.command(&cmd).await },
            |this, receipt, w, cx| {
                this.receipt(receipt, w, cx);
                this.refresh(w, cx);
            },
        );
    }
    fn receipt(&mut self, r: MobileCommandReceipt, w: &mut Window, cx: &mut Context<'_, Self>) {
        let (Some(h), Some(cmd)) = (&self.selected, &self.pending) else {
            return;
        };
        if cmd.id != r.id || cmd.sequence != r.sequence {
            return;
        }
        self.status = delivery::delivery_status(&r).map(|message| {
            let tone = match &r.outcome {
                MobileCommandOutcome::Pending => BannerTone::Info,
                MobileCommandOutcome::Unconfirmed => BannerTone::Warning,
                _ => BannerTone::Error,
            };
            (tone, message.to_owned())
        });
        if matches!(r.outcome, MobileCommandOutcome::Pending) {
            return;
        }
        if let Some(link) = &mut self.linked {
            link.receipt(cmd, &r);
        }
        if let MobileAction::SetModel {
            thread_id, model, ..
        } = &cmd.action
        {
            if matches!(r.outcome, MobileCommandOutcome::Accepted { .. }) {
                if let Some(t) = self.thread.as_mut().filter(|t| t.thread.id == *thread_id) {
                    t.model.clone_from(model);
                    t.thread.model.clone_from(model);
                }
                if let Some(t) = self.threads.iter_mut().find(|t| t.id == *thread_id) {
                    t.model.clone_from(model);
                }
            }
        }
        if let MobileAction::Prompt { thread_id, text } = &cmd.action {
            if matches!(r.outcome, MobileCommandOutcome::Accepted { .. })
                && self
                    .thread
                    .as_ref()
                    .is_some_and(|s| &s.thread.id == thread_id)
            {
                self.message_actions = None;
                self.transcript.scroll_to_bottom();
            }
            if matches!(r.outcome, MobileCommandOutcome::Accepted { .. })
                && self
                    .drafts
                    .get(thread_id)
                    .is_some_and(|current| current.trim() == text)
            {
                let mut drafts = self.drafts.clone();
                drafts.remove(thread_id);
                if let Err(e) = self.vault.save_drafts(h, &drafts) {
                    self.status = Some((BannerTone::Error, e.message));
                    return;
                }
                self.drafts = drafts;
                if self
                    .thread
                    .as_ref()
                    .is_some_and(|s| &s.thread.id == thread_id)
                {
                    self.draft.set_value("", w, cx);
                }
            }
        }
        if self.workspace.outbox.iter().any(|q| q.id == cmd.id) {
            let mut workspace = self.workspace.clone();
            if matches!(r.outcome, MobileCommandOutcome::Accepted { .. }) {
                workspace.outbox.retain(|q| q.id != cmd.id);
            } else if let Some(q) = workspace.outbox.iter_mut().find(|q| q.id == cmd.id) {
                q.issue = delivery::delivery_status(&r).map(str::to_owned);
            }
            if let Err(e) = self.vault.save_workspace(h, &workspace) {
                self.status = Some((BannerTone::Error, e.message));
                return;
            }
            self.workspace = workspace;
        }
        if let Err(e) = self.vault.save_pending(h, None) {
            self.status = Some((BannerTone::Error, e.message));
            return;
        }
        self.pending = None;
        if let Some(s) = &mut self.session {
            s.next_sequence = s.next_sequence.max(r.sequence.saturating_add(1));
            s.last_command = Some(r);
        }
    }
}
