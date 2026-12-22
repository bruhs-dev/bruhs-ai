//! Native phone directory over the companion wire model. This view only
//! requires a catalog and the local pairing's pin set, never a device token.
use bruhs_models::{
    logic::mobile_directory::{Directory, Filter, Status},
    mobile::{MobileThread, MobileThreadSnapshot},
};
use bruhs_ui::tokens::ThemeMode;
use peel::*;
use std::{
    cell::OnceCell,
    collections::{BTreeSet, HashMap},
    sync::Arc,
};
macro_rules! asset {
    ($name:literal) => {
        Raster {
            png: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/",
                $name,
                "@3x.png"
            )),
            scale: std::num::NonZeroU8::new(3).expect("positive scale"),
        }
    };
}

mod approval;
mod catalog;
mod changes;
pub mod commands;
mod conversation;
pub mod creation;
mod directory;
pub mod live;
pub mod media;
pub mod outbox;
pub mod pages;
pub mod paired;
mod phone;
pub mod prompts;
pub mod question;
mod rows;
pub mod tasks;
mod transcript;
pub use transcript::Message;

type Reader =
    Arc<dyn Fn(&str, Option<usize>) -> Result<MobileThreadSnapshot, paired::Failure> + Send + Sync>;

enum History {
    Loading,
    Ready(Box<transcript::Transcript>),
    Unavailable,
}

pub struct Inbox {
    threads: Vec<MobileThread>,
    keys: catalog::Keys,
    catalog: catalog::Poll,
    pinned: BTreeSet<String>,
    filter: Filter,
    project: Option<String>,
    query: String,
    search_open: bool,
    choosing_project: bool,
    projects: Vec<String>,
    groups: HashMap<u64, rows::Group>,
    collapsed: BTreeSet<rows::Group>,
    pages: pages::Pages,
    terminal: Option<pages::terminal::Viewer>,
    changes: Option<changes::Changes>,
    draft_errors: HashMap<String, &'static str>,
    pin_failed: bool,
    commands: commands::Commands,
    outbox: Option<outbox::Outbox>,
    prompts: prompts::Prompts,
    save_link: Option<paired::SaveLink>,
    opening: Option<creation::Opening>,
    creation_access: creation::Access,
    capture: media::Capture,
    media_error: Option<&'static str>,
    foreground: bool,
    connection_key: Arc<()>,
    read_offline: bool,
    reconnecting: Option<std::time::Instant>,
    working_collapsed: bool,
    working: Rows,
    results: Rows,
    sidebar: OnceCell<Rows>,
    combined: OnceCell<Rows>,
    opened: Option<u64>,
    thread_access: bool,
    reader: Option<Reader>,
    live: live::Live,
    history: Option<History>,
    reading: bool,
    pending_page: Option<usize>,
    earlier_failed: bool,
    read_only: bool,
    mode: ThemeMode,
    system_dark: bool,
}

#[derive(Clone)]
pub enum Action {
    Connection(paired::Event),
    Catalog(catalog::Update),
    Page(pages::Event),
    Terminal(pages::terminal::Edit),
    Changes(changes::Change),
    Draft(String),
    Question(question::Edit),
    AnswerFile(question::files::Edit),
    Message(Message),
    Command(commands::Command),
    Outbox(outbox::Event),
    Prompts(prompts::Edit),
    Creation(creation::Event),
    Media(media::Edit),
    CheckConnection(Arc<()>),
    ConnectionChecked(Result<(), paired::Failure>),
    RetryAvailable,
    SearchOpen(bool),
    ChooseProject,
    Project(u64),
    Search(String),
    Filter(Filter),
    ToggleWorking,
    Open(u64),
    SwitchThread(u64),
    Refresh,
    Follow,
    Frame(live::Frame),
    Earlier,
    Read(u64, Option<usize>, Option<Arc<MobileThreadSnapshot>>),
    Back,
    ThreadAccess(u64),
    Pin,
    OnlyProject,
    AllProjects,
}

impl Inbox {
    /// Keys are stable across sorting, searching and pinning within a catalog.
    /// Reject duplicate thread IDs instead of pointing at the wrong detail.
    pub fn new(threads: Vec<MobileThread>, pinned: BTreeSet<String>) -> Result<Self, String> {
        let keys = catalog::Keys::default().updated(&threads)?;
        let mut inbox = Self {
            threads,
            keys,
            catalog: Default::default(),
            pinned,
            filter: Filter::Recent,
            project: None,
            query: String::new(),
            projects: Vec::new(),
            search_open: false,
            choosing_project: false,
            groups: HashMap::new(),
            collapsed: BTreeSet::new(),
            pages: pages::Pages::default(),
            terminal: None,
            changes: None,
            draft_errors: HashMap::new(),
            pin_failed: false,
            commands: Default::default(),
            outbox: None,
            prompts: Default::default(),
            save_link: None,
            opening: None,
            creation_access: Default::default(),
            capture: Default::default(),
            media_error: None,
            foreground: true,
            connection_key: Arc::new(()),
            read_offline: false,
            reconnecting: None,
            working_collapsed: false,
            working: Rows::default(),
            results: Rows::default(),
            sidebar: OnceCell::new(),
            combined: OnceCell::new(),
            opened: None,
            thread_access: false,
            reader: None,
            live: Default::default(),
            history: None,
            reading: false,
            pending_page: None,
            earlier_failed: false,
            read_only: false,
            mode: ThemeMode::default(),
            system_dark: ThemeMode::default() == ThemeMode::Dark,
        };
        inbox.refresh();
        Ok(inbox)
    }

    /// Read the current page when opening a thread or refreshing it.
    /// The worker may finish after navigation, so it must have no side effects.
    pub fn with_reader(
        self,
        read: impl Fn(&str) -> Option<MobileThreadSnapshot> + Send + Sync + 'static,
    ) -> Self {
        self.with_paged_reader(move |id, _| read(id))
    }

    /// Read a page ending immediately before the supplied message index.
    pub fn with_paged_reader(
        mut self,
        read: impl Fn(&str, Option<usize>) -> Option<MobileThreadSnapshot> + Send + Sync + 'static,
    ) -> Self {
        self.reader = Some(Arc::new(move |id, before| {
            read(id, before).ok_or(paired::Failure::Unavailable)
        }));
        self
    }

    fn write_draft(&mut self, value: String, sent: bool, cx: &mut Context<Action>) {
        let Some(id) = self.opened().map(|thread| thread.id.clone()) else {
            return;
        };
        let Some(drafts) = self
            .pages
            .connection
            .as_mut()
            .and_then(|c| c.drafts.as_mut())
        else {
            return;
        };
        self.media_error = None;
        match (drafts.save)(&id, &value) {
            Ok(()) => {
                self.draft_errors.remove(&id);
            }
            Err(paired::Failure::Access) => {
                cx.emit(Action::Connection(paired::Event::Failed(
                    paired::Failure::Access,
                )));
                return;
            }
            Err(_) if sent => {
                self.draft_errors
                    .insert(id, "Sent, but couldn’t clear this draft.");
                return;
            }
            Err(_) => {
                self.draft_errors
                    .insert(id.clone(), "Couldn’t save this draft.");
            }
        }
        if value.is_empty() {
            drafts.values.remove(&id);
        } else {
            drafts.values.insert(id, value);
        }
        self.sidebar.take();
        self.combined.take();
    }

    fn close(&mut self, cx: &mut Context<Action>) {
        self.cancel_terminal(cx);
        cx.cancel("history");
        cx.cancel("message-copy");
        cx.cancel("answer-picker");
        self.stop_follow(cx);
        self.live.failed_at = None;
        self.pending_page = None;
        cx.cancel("diff");
        cx.cancel("thread-models");
        self.stop_media(cx);
        self.media_error = None;
        self.commands.close_thread();
        self.prompts = Default::default();
        self.changes = None;
        self.pin_failed = false;
        if self
            .pages
            .connection
            .as_ref()
            .is_some_and(|c| c.drafts.is_some())
        {
            self.refresh();
        }
        self.reading = false;
        self.history = None;
        self.opened = None;
        self.thread_access = false;
    }

    fn load(&mut self, before: Option<usize>, cx: &mut Context<Action>) {
        let (Some(read), Some(key), Some(thread)) =
            (self.reader.clone(), self.opened, self.opened())
        else {
            return;
        };
        let id = thread.id.clone();
        if !matches!(self.history, Some(History::Ready(_))) {
            self.history = Some(History::Loading);
        }
        self.stop_follow(cx);
        if self.commands.loading {
            self.commands.cancel_loading(cx);
        }
        self.reading = true;
        self.pending_page = before;
        self.earlier_failed = false;
        if !self.foreground {
            return;
        }
        cx.latest("history", move || match read(&id, before) {
            Ok(value) => Action::Read(key, before, Some(Arc::new(value))),
            Err(paired::Failure::Unavailable) => Action::Read(key, before, None),
            Err(reason) => Action::Connection(paired::Event::Failed(reason)),
        });
    }

    fn apply_snapshot(
        &mut self,
        key: u64,
        snapshot: Arc<MobileThreadSnapshot>,
        cx: &mut Context<Action>,
    ) {
        self.read_offline = false;
        self.catalog.offline = false;
        self.commands.revalidate_models(&snapshot, cx);
        let thread = &mut self.threads[self.keys.position(key).expect("valid catalog key")];
        let changed = *thread != snapshot.thread;
        if changed {
            thread.clone_from(&snapshot.thread);
        }
        if let Some(History::Ready(page)) = &mut self.history {
            page.update(snapshot);
        } else {
            self.history = Some(History::Ready(Box::new(transcript::Transcript::new(
                snapshot,
                self.mode,
                cfg!(target_os = "ios"),
                self.can_quote(),
            ))));
        }
        if changed {
            self.refresh();
        }
    }

    pub fn opened(&self) -> Option<&MobileThread> {
        self.threads.get(self.keys.position(self.opened?)?)
    }

    pub fn pins(&self) -> &BTreeSet<String> {
        &self.pinned
    }

    fn refresh(&mut self) {
        self.sidebar.take();
        self.combined.take();
        let directory = Directory {
            filter: self.filter,
            project: self.project.as_deref(),
            pinned: &self.pinned,
            search_open: self.search_open,
            choosing_project: self.choosing_project,
        };
        let working = directory.working(&self.threads);
        self.working = if working.is_empty() {
            Rows::default()
        } else {
            self.snapshot(vec![bruhs_models::logic::mobile_directory::Section {
                order: 1,
                name: "Working",
                rows: working,
            }])
            .rows
        };
        let results = self.snapshot(directory.groups(&self.threads, &self.query).sections);
        self.results = results.rows;
        self.groups = results.groups;
        if self.choosing_project {
            self.projects = self
                .threads
                .iter()
                .map(|t| t.project.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
        }
    }
}

impl App for Inbox {
    type Action = Action;

    fn bottom_safe_area_limit(&self) -> Option<u16> {
        self.opened.is_none().then_some(8)
    }

    fn theme(&self) -> Option<Theme> {
        let mut theme = super::appearance::theme_for(self.mode);
        let palette = super::appearance::prose_for(self.mode).palette;
        theme.selection = super::appearance::overlay(
            theme.window,
            Rgb::from_hex(palette.accent[4]),
            if theme.dark { 24 } else { 18 },
        );
        Some(theme)
    }

    fn system_appearance_changed(&mut self, dark: bool) {
        self.system_dark = dark;
        self.mode = if self.pages.appearance.unwrap_or(dark) {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if let Some(History::Ready(page)) = &mut self.history {
            page.set_mode(self.mode);
        }
    }

    fn view(&self) -> View<Action> {
        self.view_for(Rect {
            width: 390.,
            height: 844.,
            ..Default::default()
        })
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        if let Some(view) = self.terminal_view(bounds) {
            return view;
        }
        if let Some(view) = self.queue_view(bounds) {
            return view;
        }
        if let Some(view) = self.creation_access.view() {
            return view;
        }
        if let Some(opening) = &self.opening {
            return opening.view(bounds, self.mode);
        }
        if let Some(view) = self.pages.creation_picker() {
            #[cfg(target_os = "ios")]
            if self.phone_layout() {
                return self.with_navigation(vec![view]);
            }
            return view;
        }
        if !self.phone_layout() {
            if let Some(view) = self
                .model_picker(bounds)
                .or_else(|| self.prompts_view(bounds))
            {
                return view;
            }
        }
        if let Some(changes) = &self.changes {
            return changes.view(self.mode, bounds);
        }
        if let (Some(thread), Some(key)) = (self.opened(), self.opened) {
            if self.thread_access && self.has_read_only_footer() {
                return self.thread_access_view();
            }
            let wide = if self.phone_layout() {
                bounds.width >= 720. * phone::text_scale().max(1.)
                    && !phone::inline_composer(bounds)
            } else {
                bounds.width >= 720.
            };
            let sidebar = rows::sidebar_width(bounds.width);
            let mut bounds = bounds;
            if wide {
                bounds.width -= f64::from(sidebar);
                bounds.x += f64::from(sidebar);
            }
            let mut detail = self.thread_header(thread, bounds);
            if self.pin_failed {
                detail.push(conversation::pin_notice(
                    self.phone_layout(),
                    self.mode,
                    bounds,
                ));
            }
            let history_index = detail.len();
            if let Some(history) = &self.history {
                let earlier = matches!(history, History::Ready(page) if page.cursor().is_some())
                    .then(|| {
                        let name = if self.earlier_failed {
                            "Retry earlier messages"
                        } else {
                            "Earlier messages"
                        };
                        let theme = crate::appearance::theme_for(self.mode);
                        let mut style = crate::appearance::outline(&theme, theme.window);
                        if phone::text_scale() > 1. {
                            let room = bounds.width - 60.;
                            style.text.size = (style.text.size..=phone::scaled(style.text.size))
                                .rev()
                                .find(|&size| {
                                    TextStyle { size, ..style.text }.wrapped_lines(name, room, 2)
                                        == Some(1)
                                })
                                .unwrap_or(style.text.size);
                        }
                        button("earlier", name, Action::Earlier)
                            .height(44)
                            .control_style(style)
                            .enabled(!self.reading && !self.commands.busy())
                    });
                detail.push(match history {
                    History::Loading => label("loading", "Loading messages…"),
                    History::Unavailable => label("unavailable", "Messages unavailable."),
                    History::Ready(page)
                        if self.pages.connection.is_some()
                            && page.source().messages.is_empty()
                            && earlier.is_none()
                            && thread.state == bruhs_models::mobile::MobileThreadState::Idle =>
                    {
                        self.empty_thread(page)
                    }
                    History::Ready(text) => {
                        let online = self.outbox.as_ref().is_none_or(|q| !q.offline);
                        let mut history = text.interactive(online);
                        if let Some(earlier) = earlier {
                            let button = row([spacer().width(5), earlier, spacer().width(5)])
                                .gap(0)
                                .height(44);
                            let header = column([spacer().height(16), button]).gap(0);
                            history = history.scroll_header(header, 60);
                        }
                        if self.phone_layout() {
                            row([spacer().width(11), history, spacer().width(11)]).gap(0)
                        } else {
                            history
                        }
                    }
                });
            }
            if let Some(History::Ready(page)) = &self.history {
                if self.pages.allowed(bruhs_models::mobile::MobileScope::Read) {
                    detail.extend(page.full_links());
                }
                if let Some(actions) = page.streaming_actions() {
                    detail.push(actions);
                }
                if let Some(form) = self.question(page, bounds) {
                    detail.push(form);
                }
                if let Some(approval) = self.approval(page, bounds) {
                    detail.push(approval);
                }
            }
            let review_end = detail.len();
            detail.extend(self.thread_outbox(bounds));
            let composer_start = detail.len();
            self.composer(thread, &mut detail, bounds);
            if self.phone_layout() {
                if let Some(panel) = self
                    .model_picker(bounds)
                    .or_else(|| self.prompts_view(bounds))
                {
                    use bruhs_models::num::ToIntSaturating;
                    let room =
                        bounds.height - detail.iter().map(View::natural_height).sum::<f64>() - 52.;
                    if room < 100. {
                        return panel;
                    }
                    let height = panel.natural_height().min(room).to_u16_saturating();
                    detail.insert(composer_start, panel.height(height));
                }
            }
            let review = match &self.history {
                Some(History::Ready(page)) if page.form.is_some() || page.review.is_some() => {
                    Some(page)
                }
                _ => None,
            };
            let conversation = if let Some(page) = review {
                self.review_layout(page, detail, history_index..review_end, bounds)
            } else if self.phone_layout() {
                detail.push(spacer().height(8));
                row([spacer(), column(detail).gap(0).width(760), spacer()]).gap(0)
            } else {
                column(detail).padding(16)
            };
            return if wide {
                row([self.thread_sidebar(key, sidebar), conversation]).gap(0)
            } else {
                conversation
            };
        }
        self.directory(bounds)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Catalog(event) => return self.catalog_update(event, cx),
            Action::Terminal(event) => return self.terminal_event(event, cx),
            Action::ThreadAccess(key) => {
                if self.opened == Some(key) && self.has_read_only_footer() {
                    self.thread_access = true;
                    cx.focus("back");
                }
                return;
            }
            Action::Back if self.thread_access => {
                self.thread_access = false;
                cx.focus("reply-access");
                return;
            }
            Action::Back if self.terminal.is_some() => {
                self.cancel_terminal(cx);
                self.follow(cx);
                cx.focus(if self.terminal_in_options() {
                    "thread-options"
                } else {
                    "view-terminal"
                });
                return;
            }
            Action::Frame(frame) => return self.frame(frame, cx),
            Action::Follow
                if !self.foreground || self.terminal.is_some() || self.changes.is_some() =>
            {
                return
            }
            Action::Connection(_) => return,
            Action::Outbox(event) => {
                self.queue_action(event, cx);
                return;
            }
            Action::AnswerFile(edit) => {
                self.answer_file(edit, cx);
                return;
            }
            Action::Question(edit) => {
                self.edit_question(edit, cx);
                return;
            }
            Action::Message(event) => {
                self.message_action(event, cx);
                return;
            }
            Action::Media(event) => {
                self.media(event, cx);
                if self.pages.creating() {
                    self.pages.draft.error = self.media_error.take();
                }
                return;
            }
            Action::Creation(event) => {
                self.create(event, cx);
                return;
            }
            Action::Prompts(edit) => {
                self.prompts_edit(edit, cx);
                return;
            }
            Action::Command(cmd) => {
                self.command(cmd, cx);
                return;
            }
            Action::Changes(event) => {
                self.changes(event, cx);
                return;
            }
            Action::Draft(value) => {
                if self
                    .pages
                    .allowed(bruhs_models::mobile::MobileScope::Prompt)
                    && matches!(self.history, Some(History::Ready(_)))
                {
                    self.write_draft(value, false, cx);
                }
                return;
            }
            Action::Page(_) if self.creation_access != creation::Access::Ready => return,
            Action::Page(event) => {
                if self.pages.tab == pages::Tab::Create {
                    if matches!(event, pages::Event::Switch(_)) {
                        self.stop_media(cx);
                        self.media_error = None;
                    } else if self.capture.active()
                        && !matches!(event, pages::Event::Create(_) | pages::Event::Loaded(_))
                    {
                        return;
                    }
                }
                if matches!(event, pages::Event::Switch(_)) {
                    self.cancel_reconnect(cx);
                }
                if self.pages.update(event, self.project.as_deref(), cx) {
                    self.query.clear();
                    self.search_open = false;
                    self.choosing_project = false;
                    self.filter = Filter::Recent;
                } else {
                    self.system_appearance_changed(self.system_dark);
                    return;
                }
            }
            Action::CheckConnection(key) => return self.check_connection(&key, cx),
            Action::ConnectionChecked(result) => return self.connection_checked(result, cx),
            Action::RetryAvailable => {
                self.reconnecting = None;
                return;
            }
            Action::SearchOpen(open) => {
                self.search_open = open;
                self.choosing_project = false;
                if open {
                    cx.focus("search");
                } else {
                    self.query.clear();
                }
            }
            Action::ChooseProject => {
                self.choosing_project = !self.choosing_project;
                if self.search_open && self.choosing_project {
                    cx.focus("filter");
                }
            }
            Action::Project(key) => {
                let Some(name) = usize::try_from(key).ok().and_then(|i| self.projects.get(i))
                else {
                    return;
                };
                self.project = Some(name.clone());
                self.choosing_project = false;
            }
            Action::Search(value) => {
                self.query = value;
                cx.focus("search");
            }
            Action::Filter(Filter::Usage) => return,
            Action::Filter(filter) => {
                self.filter = filter;
                self.choosing_project = false;
            }
            Action::ToggleWorking => {
                if self.working.items().is_empty() {
                    return;
                }
                self.combined.take();
                self.working_collapsed = !self.working_collapsed;
                cx.announce(if self.working_collapsed {
                    "Working, Collapsed"
                } else {
                    "Working, Expanded"
                });
                return;
            }
            Action::Open(key) if self.groups.contains_key(&key) => {
                if !self.query.trim().is_empty() {
                    return;
                }
                let group = &self.groups[&key];
                let status = if self.collapsed.remove(group) {
                    "Expanded"
                } else {
                    self.collapsed.insert(group.clone());
                    "Collapsed"
                };
                cx.announce(&format!("{}, {status}", group.1));
            }
            Action::SwitchThread(key) => {
                let Some(current) = self.opened else { return };
                if current == key || self.commands.busy() || self.keys.position(key).is_none() {
                    cx.select("thread-sidebar", current);
                    return;
                }
                self.close(cx);
                self.opened = Some(key);
                cx.focus("back");
                self.load(None, cx);
                return;
            }
            Action::Open(key) => {
                if self.results.position(key).is_some()
                    || (!self.working_collapsed && self.working.position(key).is_some())
                {
                    self.cancel_reconnect(cx);
                    self.opened = Some(key);
                    cx.focus("back");
                    self.history = None;
                    self.load(None, cx);
                }
                return;
            }
            Action::Follow => {
                if !self.commands.busy() {
                    self.load(None, cx);
                    self.reading = false;
                } else {
                    self.follow(cx);
                }
                return;
            }
            Action::Refresh => {
                self.commands.cancel_loading(cx);
                self.prompts = Default::default();
                self.load(None, cx);
                return;
            }
            Action::Earlier => {
                if let Some(History::Ready(page)) = &self.history {
                    if let Some(before) = page.cursor() {
                        self.load(Some(before), cx);
                    }
                }
                return;
            }
            Action::Read(key, before, result) => {
                if self.opened != Some(key) {
                    return;
                }
                let background = !self.reading;
                self.reading = false;
                self.pending_page = None;
                let unavailable = result.is_none();
                let result = result.filter(|s| self.opened().is_some_and(|t| t.id == s.thread.id));
                if let Some(cursor) = before {
                    if let Some(History::Ready(page)) = &mut self.history {
                        if page.cursor() == Some(cursor) {
                            page.read_failed = unavailable;
                            self.earlier_failed = !result.is_some_and(|older| page.prepend(older));
                        }
                    }
                    self.follow(cx);
                    return;
                }
                let Some(snapshot) = result else {
                    if unavailable {
                        if let Some(queue) = &mut self.outbox {
                            queue.set_offline(true);
                        } else if let Some(c) =
                            self.pages.connection.as_ref().filter(|_| self.read_only)
                        {
                            if c.device.revoked
                                || c.device.expires_at_ms
                                    <= bruhs_models::EpochMs::now().as_millis()
                                || !self.pages.allowed(bruhs_models::mobile::MobileScope::Read)
                            {
                                cx.emit(Action::Connection(paired::Event::Failed(
                                    paired::Failure::Access,
                                )));
                                return;
                            }
                            self.read_offline = true;
                        }
                    }
                    self.commands.cancel_loading(cx);
                    if let Some(History::Ready(page)) =
                        self.history.as_mut().filter(|_| unavailable)
                    {
                        if self.outbox.is_some() {
                            self.commands
                                .notice
                                .get_or_insert("Computer offline. You can queue a reply.");
                        } else {
                            page.read_failed = true;
                        }
                        if self.outbox.is_some() || self.read_offline {
                            self.retry_follow(cx);
                            return;
                        }
                    }
                    if background {
                        if unavailable {
                            self.retry_follow(cx);
                        }
                        return;
                    }
                    self.stop_media(cx);
                    self.history = Some(History::Unavailable);
                    return;
                };
                if let Some(queue) = self.outbox.as_mut() {
                    if queue.offline {
                        queue.set_offline(false);
                        self.commands.notice = None;
                    }
                    self.deliver_next(cx);
                }
                self.apply_snapshot(key, snapshot, cx);
                self.follow(cx);
                return;
            }
            Action::Pin => {
                let Some(id) = self.opened().map(|t| t.id.clone()) else {
                    return;
                };
                if self.read_only {
                    let Some(save) = self
                        .pages
                        .connection
                        .as_ref()
                        .and_then(|c| c.save_pin.as_ref())
                    else {
                        return;
                    };
                    match save(&id, !self.pinned.contains(&id)) {
                        Ok(()) => self.pin_failed = false,
                        Err(paired::Failure::Access) => {
                            cx.emit(Action::Connection(paired::Event::Failed(
                                paired::Failure::Access,
                            )));
                            return;
                        }
                        Err(_) => {
                            self.pin_failed = true;
                            cx.announce(conversation::PIN_FAILURE);
                            return;
                        }
                    }
                }
                if !self.pinned.remove(&id) {
                    self.pinned.insert(id);
                }
            }
            Action::OnlyProject => {
                let Some(thread) = self.opened() else { return };
                self.project = Some(thread.project.clone());
                self.close(cx);
                self.query.clear();
                self.search_open = false;
            }
            Action::AllProjects => {
                self.project = None;
                self.choosing_project = false;
            }
            Action::Back => {
                if let Some(key) = self.opened {
                    self.close(cx);
                    let list = if !self.inline_working() && self.working.position(key).is_some() {
                        "working"
                    } else {
                        "results"
                    };
                    cx.select(list, key);
                    cx.focus(list);
                }
                return;
            }
        }
        self.refresh();
    }
}
