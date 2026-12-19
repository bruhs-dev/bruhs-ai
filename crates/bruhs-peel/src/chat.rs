//! The live desktop is a separate entry point. An imported workspace can
//! never supply an executable path, project directory or session to a turn.
use super::{Action, App, EpochMs, FoldOpen, Sidebar, SidebarFacts, Thread};
mod composer;
mod dictation;
mod voice;
pub use crate::dock::boards::{BoardSave, BoardStorage, OpenedBoard};
pub use crate::dock::inbox::{CalendarUpdates, InboxData, InboxRequest, InboxService};
pub use crate::dock::keyboard::{KeymapDisk, KeymapFile};
pub use crate::dock::settings::code::{CodeHost, CodePreferences};
pub use crate::dock::settings::diagnostics::{Process, Resources};
pub use crate::dock::settings::providers::{RuntimeCheck, RuntimeHost, RuntimeState};
pub use crate::dock::settings::{About, Component};
pub use crate::dock::tasks::handoff::WorkbenchHost;
pub use crate::titles::{TitleHost, TitleRequest, TitleTurn};
pub(crate) use composer::{limit_hint, Command as ComposerCommand, LIMIT_HINT_HEIGHT};
pub(crate) use dictation::Command as DictationCommand;
pub use dictation::{DesktopServices, Dictation, DictationInput, Recording, Speech};
pub use voice::{
    Cleanup as VoiceCleanup, Destination as VoiceDestination, MicrophoneLevel, ShortcutMode,
    TestRecording, VoiceDevices, VoiceSettings,
};
mod files;
pub(crate) use files::{Attachments, FileEvent};
pub use files::{FileStore, WindowCapture};
mod permission;
pub(crate) const QUESTION_ADVANCE: &str = "advance-answer";
pub(crate) use permission::Command as PermissionCommand;
pub use permission::Permission;
pub(crate) mod languages;
pub(crate) mod mentions;
mod phone_prompt;
mod queued;
mod recovery;
mod setup;
mod working;
#[cfg(test)]
pub(crate) use working::work;
pub(crate) mod slash;
pub(crate) use setup::Event as SetupEvent;
pub use setup::{Account, Operation as AccountOperation, Status as AccountStatus};
#[cfg(test)]
mod tests;
use bruhs_models::{
    agent::AgentProvider,
    logic::{
        attachments::{append_uploaded_files, UploadedFile},
        commands::{classify_command, CommandKind},
        composer_text::{exceeds_message_limit_with, MESSAGE_LIMIT_HINT},
        context_chip::{expand_prompt, extra_limit_chars},
        follow_up::{action_enabled_for, action_label, composer_action, ComposerAction, FollowUp},
        queue::PromptQueue,
        transcript::ToolCall,
    },
    Uuid,
};
use peel::{button, label, Context, View};
pub(crate) use queued::Command as QueueCommand;
use std::{
    cell::RefCell,
    collections::HashMap,
    future::poll_fn,
    rc::Rc,
    task::{self, Poll},
};

pub struct Request {
    /// The model and its explicit options at the time this turn starts.
    pub model: String,
    pub model_options: bruhs_models::delivery::generation::GenerationOptions,
    /// Canonical working directory for a project-aware launcher. Fixed
    /// launchers own their working directory and receive None.
    pub project_path: Option<String>,
    /// General chats have a working directory but no project integrations.
    pub project_scoped: bool,
    /// Ignore any session remembered by the transport after changing folders.
    pub fresh_session: bool,
    pub thread_id: String,
    pub prompt: String,
    pub session: Option<String>,
    pub retry_prompt: Option<String>,
    /// What this thread lets its agent do with the app's other threads.
    pub thread_access: bruhs_models::thread_link::ThreadAccess,
    /// The access mode chosen in the composer when this turn starts.
    pub permission_mode: bruhs_models::agent::PermissionMode,
}

#[derive(Clone)]
pub enum Event {
    Permission(Permission),
    PermissionCancelled(String),
    Session(Option<String>),
    Text(String),
    Thinking(String),
    Tool(ToolCall),
    Output {
        id: String,
        text: String,
        error: bool,
    },
    Result {
        answer: String,
        duration_ms: u64,
    },
    Failed(String),
    /// Stop the turn and require explicit user action to release its queue.
    Blocked(String),
    /// The agent asked about the app's other threads.
    Threads(ThreadCall),
    Done,
}

type ThreadAnswer = std::sync::Arc<dyn Fn(bruhs_models::thread_link::ThreadReply) + Send + Sync>;

/// One `bruhs_threads` call from a running turn, answered once.
#[derive(Clone)]
pub struct ThreadCall {
    pub(crate) operation: bruhs_models::thread_link::ThreadOperation,
    pub(crate) answer: ThreadAnswer,
}

impl ThreadCall {
    /// `answer` delivers the reply to the waiting tool call.
    pub fn new(
        operation: bruhs_models::thread_link::ThreadOperation,
        answer: impl Fn(bruhs_models::thread_link::ThreadReply) + Send + Sync + 'static,
    ) -> Self {
        Self {
            operation,
            answer: std::sync::Arc::new(answer),
        }
    }
}

/// Each handle owns one running turn. Dropping it must cancel the producer.
/// Pending polls register a wakeup, so idle conversations need no timer.
pub trait Turn {
    fn poll_event(&mut self, cx: &mut task::Context<'_>) -> Poll<Event>;
}

type Running = Rc<RefCell<Box<dyn Turn>>>;
type Launch = Box<dyn FnMut(Request) -> Box<dyn Turn>>;

#[derive(Default)]
struct Conversation {
    running: Option<Running>,
    reviews: std::collections::VecDeque<permission::Review>,
    generation: u64,
    session: Option<String>,
    import_history: bool,
    desktop_history: bool,
    inherited: Option<std::sync::Arc<str>>,
    missing_retry_file: bool,
    queue: PromptQueue,
    panel: queued::Panel,
    held: bool,
}

type ResourceSampler = std::sync::Arc<dyn Fn(&str, Option<&str>) -> String + Send + Sync>;

pub(super) struct Live {
    pub(super) sampler: Option<ResourceSampler>,
    pub(crate) store: Option<FileStore>,
    upload_busy: bool,
    pub(crate) capturing: bool,
    pub(crate) dictation: Option<Dictation>,
    recovery: Option<recovery::Recovery>,
    unavailable: std::collections::HashSet<String>,
    pub(crate) account: Option<Account>,
    launch: Launch,
    switchable: bool,
    pub(super) general_home: Option<String>,
    conversations: HashMap<u64, Conversation>,
    last_queue_key: u64,
    recall: Option<(u64, bruhs_models::logic::recall::RecallCursor)>,
    pub(crate) access: crate::model_picker::Access,
    clock: EpochMs,
}

pub(crate) fn disabled_send_button(height: u16) -> View<Action> {
    use crate::{appearance, icons};
    use peel::{ControlStyle, Rgb, TextStyle};
    let theme = appearance::theme();
    let fill = Rgb::from_hex(appearance::prose().palette.accent[4]);
    button("send", action_label(ComposerAction::Send), Action::Submit)
        .enabled(false)
        .width(height)
        .height(height)
        .background(appearance::overlay(theme.surface, fill, 30))
        .corner_radius(height / 2)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(appearance::overlay(theme.surface, theme.window, 30)),
                ..appearance::small_action()
            },
            icon_only: true,
            svg: Some(appearance::icon(icons::ARROW_UP, "").bytes),
            svg_size: Some(16),
            accessibility_label: Some("Send message".into()),
            ..Default::default()
        })
}

/// Create a fresh, in-memory desktop project. The launcher is bound to the
/// selected project. Each turn carries its own model and options.
pub fn desktop(
    project: String,
    model: String,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> impl App {
    build(project, None, model, Box::new(launch))
}

/// Start a window in an explicitly chosen local directory. Unlike a fixed
/// launcher, this callback must use each request's project_path for the turn.
pub fn desktop_in(
    root: &std::path::Path,
    model: String,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> std::io::Result<impl App> {
    let project = super::projects::Project::from_directory(root)?;
    Ok(build(
        project.name,
        Some(project.path),
        model,
        Box::new(launch),
    ))
}

/// Query the launcher's provider only when the user opens a model picker.
/// The callback runs off the UI thread and receives this thread's directory.
pub fn desktop_with_catalog(
    root: &std::path::Path,
    model: String,
    list: impl Fn(
            &std::path::Path,
        ) -> std::io::Result<bruhs_models::delivery::writer_catalog::WriterCatalog>
        + Send
        + Sync
        + 'static,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> std::io::Result<impl App> {
    desktop_with_setup(root, model, list, None, launch)
}

/// Attach the live provider's window-scoped account service. The launcher
/// owns the executable and the checks. No workspace data can set either.
pub fn desktop_with_setup(
    root: &std::path::Path,
    model: String,
    list: impl Fn(
            &std::path::Path,
        ) -> std::io::Result<bruhs_models::delivery::writer_catalog::WriterCatalog>
        + Send
        + Sync
        + 'static,
    account: Option<Account>,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> std::io::Result<impl App> {
    with_setup(Some(root), model, list, account, launch)
}

/// The launcher supplies a trusted private app-data directory. No snapshot
/// path from an import or project is accepted as a live workspace.
pub fn desktop_with_recovery(
    data_dir: &std::path::Path,
    root: &std::path::Path,
    model: String,
    list: impl Fn(
            &std::path::Path,
        ) -> std::io::Result<bruhs_models::delivery::writer_catalog::WriterCatalog>
        + Send
        + Sync
        + 'static,
    account: Option<Account>,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> std::io::Result<impl App> {
    recovery::open(
        with_setup(Some(root), model, list, account, launch)?,
        data_dir,
    )
}

/// Enable local file selection only when a private upload store is supplied.
/// Passing no project explicitly enables general chat in the user's home.
/// The launcher must honor both the working directory and project_scoped.
pub fn desktop_with_files(
    data_dir: Option<&std::path::Path>,
    root: Option<&std::path::Path>,
    model: String,
    list: impl Fn(
            &std::path::Path,
        ) -> std::io::Result<bruhs_models::delivery::writer_catalog::WriterCatalog>
        + Send
        + Sync
        + 'static,
    account: Option<Account>,
    services: impl Into<DesktopServices>,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> std::io::Result<impl App> {
    let services = services.into();
    let _appearance = services.appearance.enter();
    let mut sidebar = with_setup(root, model, list, account, launch)?;
    let live = sidebar.live.as_mut().expect("live chat");
    live.store = Some(services.files);
    live.sampler = services.sampler;
    live.dictation = services.dictation;
    if let Some(dir) = data_dir {
        sidebar = recovery::open_with_history(sidebar, dir, services.desktop_history.as_deref())?;
    }
    if let Some(build) = services.phone {
        if let Some(directory) = sidebar
            .live
            .as_ref()
            .and_then(|l| l.recovery.as_ref())
            .and_then(recovery::Recovery::phone_directory)
        {
            sidebar.dock.host = Some(Rc::new(RefCell::new(build(directory))));
            sidebar.dock.phone.available = true;
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(path) = &services.desktop_history {
        sidebar.panel.browser_source(path.clone());
    }
    sidebar.dock.library.source = services.desktop_history;
    sidebar.dock.library.writable = services.edit_library;
    sidebar.dock.library.storage = services.knowledge_storage;
    sidebar.terminal.launch = services.terminal;
    sidebar.panel.service = services.panel;
    sidebar.dock.usage.load = services.usage;
    sidebar.appearance = services.appearance;
    sidebar.dock.boards.storage = services.boards;
    sidebar.dock.about = services.about;
    sidebar.dock.keymap = services.keymap;
    sidebar.dock.diagnostics.read = services.diagnostics;
    sidebar.dock.runtimes.host = services.runtimes;
    sidebar.dock.board.handoff.host = services.workbench;
    sidebar.dock.code.host = services.code;
    sidebar.dock.code.import(services.code_preferences);
    if let Some(projects) = services.project_auto_pull {
        sidebar.dock.code.project_auto_pull = projects;
    }
    if services.titles.is_some() {
        sidebar.titles.host = services.titles;
        sidebar.refresh();
    }
    sidebar.dock.inbox.service = services.inbox;
    if let Some(prefs) = services
        .thread_notifications
        .filter(|_| !sidebar.alerts.saved)
    {
        sidebar.alerts.prefs = prefs;
    }
    sidebar
        .dock
        .voice
        .attach(services.voice, services.voice_devices);
    if let Some(rules) = services
        .shortcuts
        .filter(|_| sidebar.keybindings.saved().is_none())
    {
        sidebar.keybindings = crate::dock::keyboard::Shortcuts::new(rules);
    }
    Ok(sidebar)
}

fn with_setup(
    root: Option<&std::path::Path>,
    model: String,
    list: impl Fn(
            &std::path::Path,
        ) -> std::io::Result<bruhs_models::delivery::writer_catalog::WriterCatalog>
        + Send
        + Sync
        + 'static,
    account: Option<Account>,
    launch: impl FnMut(Request) -> Box<dyn Turn> + 'static,
) -> std::io::Result<Sidebar> {
    let (name, path) = if let Some(root) = root {
        let project = super::projects::Project::from_directory(root)?;
        (project.name, project.path)
    } else {
        let home = bruhs_os::home_dir()
            .filter(|path| path.is_absolute())
            .ok_or_else(|| std::io::Error::other("No home directory for general chat"))?;
        (
            String::new(),
            super::projects::Project::from_directory(&home)?.path,
        )
    };
    let mut sidebar = build(name, Some(path), model, Box::new(launch));
    sidebar.live.as_mut().expect("live chat").account = account;
    sidebar.models.load = Some(std::sync::Arc::new(list));
    Ok(sidebar)
}

pub(crate) fn build(
    project: String,
    root: Option<String>,
    model: String,
    launch: Launch,
) -> Sidebar {
    let now = EpochMs::now();
    let id = Uuid::new_v4().to_string();
    let mut sidebar = Sidebar::new(
        [(
            SidebarFacts {
                id: &id,
                active: true,
                updated_at_ms: now.as_millis(),
                idle_settle_after_ms: None,
                pinned: false,
                settled: false,
                pin_rank: None,
                active_rank: None,
                snoozed_until_ms: None,
                working: false,
                needs_you: false,
                unread: false,
            },
            project,
            "New thread".into(),
            Default::default(),
        )],
        Vec::new(),
        now,
        true,
        FoldOpen {
            working: false,
            snoozed: false,
            settled: false,
        },
    );
    let switchable = root.is_some();
    let mut general_home = None;
    if let Some(root) = root {
        if let Some(index) = sidebar.threads[&id].project {
            sidebar.projects[index].path.clone_from(&root);
        } else {
            general_home = Some(root.clone());
        }
        sidebar
            .threads
            .get_mut(&id)
            .expect("initial thread")
            .reply
            .set_project_path(Some(root));
    }
    sidebar.models.initial = super::model_picker::Selection::new(model);
    sidebar.threads.get_mut(&id).expect("initial thread").model = sidebar.models.initial.clone();
    sidebar.live = Some(Live {
        sampler: None,
        store: None,
        upload_busy: false,
        capturing: false,
        dictation: None,
        recovery: None,
        unavailable: Default::default(),
        account: None,
        launch,
        switchable,
        general_home,
        conversations: HashMap::new(),
        last_queue_key: 0,
        recall: None,
        access: Default::default(),
        clock: now,
    });
    sidebar.compact_detail = true;
    sidebar
}

const STREAM: &str = "provider-turn";

fn listen(key: u64, conversation: &Conversation, cx: &mut Context<Action>) {
    let Some(turn) = conversation.running.clone() else {
        return;
    };
    let generation = conversation.generation;
    cx.local_for(
        STREAM,
        key,
        poll_fn(move |waker| {
            turn.borrow_mut()
                .poll_event(waker)
                .map(|event| Action::Received {
                    key,
                    generation,
                    event: Box::new(event),
                })
        }),
    );
}

fn action(conversation: Option<&Conversation>, thread: &Thread) -> (ComposerAction, bool) {
    let running = conversation.is_some_and(|c| c.running.is_some());
    let empty = thread.draft.trim().is_empty() && (running || !thread.files.ready());
    let command = composer_action(
        running,
        empty,
        false,
        conversation.is_some_and(|c| c.held),
        conversation.is_some_and(|c| !c.queue.is_empty()),
        FollowUp::default(),
    );
    (
        command,
        action_enabled_for(command, empty)
            && (command != ComposerAction::Send || !thread.files.blocked()),
    )
}

fn invalid(thread: &Thread) -> Option<&'static str> {
    if exceeds_message_limit_with(&thread.draft, extra_limit_chars(&thread.chips)) {
        return Some(MESSAGE_LIMIT_HINT);
    }
    if classify_command(
        thread.draft.trim(),
        AgentProvider::for_model(&thread.model.id),
    ) != CommandKind::Send
    {
        return Some("This command is unavailable in Peel");
    }
    None
}

impl Live {
    pub(crate) fn phone_model_idle(&self, key: u64) -> bool {
        self.can_archive(key)
            && !self.needs_answer(key)
            && !self.conversations.get(&key).is_some_and(|c| c.held)
    }

    pub(crate) fn phone_ready(&self, thread: &Thread) -> bool {
        !self.missing_project(thread)
            && self
                .account
                .as_ref()
                .is_none_or(|account| account.ready_for(thread.reply.project_path()))
    }

    pub(crate) fn phone_state(&self, key: u64) -> (bool, usize) {
        self.conversations
            .get(&key)
            .map_or((false, 0), |c| (c.desktop_history, c.queue.len()))
    }

    pub(super) fn can_archive(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_none_or(|c| c.running.is_none() && c.queue.is_empty() && !c.editing())
            && !self.waiting(key)
    }

    pub(super) fn forget_chat(&mut self, key: u64) {
        self.conversations.remove(&key);
    }

    pub(super) fn forget_parent(&mut self, key: u64) {
        if let Some(state) = self.conversations.get_mut(&key) {
            state.inherited = None;
        }
    }

    pub(super) fn can_change_project(&self, key: u64) -> bool {
        self.switchable
            && self
                .conversations
                .get(&key)
                .is_none_or(|c| c.running.is_none() && c.queue.is_empty() && !c.editing())
    }

    pub(super) fn inherit_context(&mut self, parent: &Thread, child: u64) {
        let inherited = parent
            .reply
            .conversation_context(&parent.title)
            .map(Into::into)
            .or_else(|| self.conversations.get(&parent.key)?.inherited.clone());
        self.conversations.entry(child).or_default().inherited = inherited;
    }

    pub(super) fn change_project(&mut self, key: u64) {
        if let Some(state) = self.conversations.get_mut(&key) {
            state.session = None;
            state.import_history = true;
        }
    }

    pub fn working(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_some_and(|c| c.running.is_some())
    }

    pub fn alert(&self, thread: &Thread) -> bool {
        self.failed_save()
            || self.missing_project(thread)
            || self.command_notice(thread).is_some()
            || invalid(thread).is_some()
            || self
                .conversations
                .get(&thread.key)
                .is_some_and(|c| c.missing_retry_file)
    }

    pub fn notice(&self, thread: &Thread) -> View<Action> {
        if self.failed_save() {
            return button("retry-save", "Chat save failed, retry", Action::RetrySave);
        }
        if self.missing_project(thread) {
            let running = self
                .conversations
                .get(&thread.key)
                .is_some_and(|c| c.running.is_some());
            return label(
                "notice",
                if self.can_change_project(thread.key) {
                    "Folder unavailable. Choose a project folder to continue."
                } else if !self.switchable {
                    "Folder unavailable. Restore the folder to continue."
                } else if running {
                    "Folder unavailable. Interrupt the reply to change folders."
                } else {
                    "Folder unavailable. Remove queued messages to change folders."
                },
            );
        }
        if let Some(message) = self.command_notice(thread).or_else(|| invalid(thread)) {
            return label("notice", message);
        }
        let state = self.conversations.get(&thread.key);
        if state.is_some_and(|c| c.missing_retry_file) {
            return label(
                "notice",
                "Copy unavailable. Attach the file again and resend.",
            );
        }
        let queued = state.map_or(0, |c| c.queue.len());
        let status = if self.needs_answer(thread.key) {
            "Needs an answer"
        } else if self.waiting(thread.key) {
            "Needs approval"
        } else if self.working(thread.key) {
            "Working"
        } else if queued > 0 {
            "Queue paused"
        } else if state.is_some_and(|c| c.desktop_history) {
            "Imported history. Replies start a new session"
        } else {
            self.storage_status()
        };
        let suffix = if queued > 0 {
            format!(", {queued} queued")
        } else {
            String::new()
        };
        let mode = self
            .access
            .notice(AgentProvider::for_model(&thread.model.id));
        label(
            "notice",
            format!("{}, {mode}, {status}{suffix}", thread.model.label()),
        )
    }

    pub(super) fn missing_project(&self, thread: &Thread) -> bool {
        self.unavailable.contains(thread.reply.project_path())
    }

    pub(super) fn can_send(&self, thread: &Thread) -> bool {
        !self.missing_project(thread) && self.account.as_ref().is_none_or(Account::can_send)
    }

    pub fn button(&self, thread: &Thread, height: u16, tight: bool) -> (View<Action>, u16) {
        let text_width = if !tight {
            105
        } else if cfg!(target_os = "macos") {
            72
        } else {
            86
        };
        let state = self.conversations.get(&thread.key);
        if state.is_some_and(Conversation::editing) {
            let enabled = !thread.draft.trim().is_empty() && invalid(thread).is_none();
            return (
                button("send", "Save", Action::Submit)
                    .enabled(enabled)
                    .width(text_width)
                    .height(height),
                text_width,
            );
        }
        let (command, available) = action(state, thread);
        let enabled = available
            && invalid(thread).is_none()
            && (command == ComposerAction::Interrupt || self.can_send(thread));
        let control = button("send", action_label(command), Action::Submit)
            .enabled(enabled)
            .height(height);
        if !cfg!(target_os = "macos") {
            return (control.width(text_width), text_width);
        }
        use crate::{appearance, icons};
        use peel::{ControlStyle, Rgb, TextStyle};
        let theme = appearance::theme();
        let interrupt = command == ComposerAction::Interrupt;
        let send = command == ComposerAction::Send;
        let (icon, width) = match command {
            ComposerAction::Send => (Some(icons::ARROW_UP), height),
            ComposerAction::Interrupt => (Some(icons::SQUARE), if tight { height } else { 114 }),
            ComposerAction::Resume => (None, 72),
            _ => (None, 65),
        };
        let (fill, ink) = if interrupt {
            (Rgb::from_hex(0xdf3f37), Rgb::from_hex(0xfef2f2))
        } else {
            (
                Rgb::from_hex(appearance::prose().palette.accent[4]),
                theme.window,
            )
        };
        let (background, ink) = if enabled {
            (fill, ink)
        } else {
            (
                appearance::overlay(theme.surface, fill, 30),
                appearance::overlay(theme.surface, ink, 30),
            )
        };
        let name = if send {
            "Send message"
        } else {
            bruhs_models::logic::follow_up::action_title(command)
        };
        let control = control
            .width(width)
            .background(background)
            .corner_radius(height / 2)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(ink),
                    ..appearance::small_action()
                },
                icon_only: send || (interrupt && tight),
                svg: icon.map(|path| appearance::icon(path, "").bytes),
                svg_size: Some(if interrupt { 12 } else { 16 }),
                accessibility_label: Some(name.into()),
                ..Default::default()
            });
        (control, width)
    }

    fn launch(
        &mut self,
        id: &str,
        thread: &mut Thread,
        visible: String,
        files: Vec<UploadedFile>,
        cx: &mut Context<Action>,
    ) {
        let prompt = append_uploaded_files(&visible, &files);
        let conversation = self.conversations.entry(thread.key).or_default();
        let retry_prompt = conversation
            .session
            .as_ref()
            .and_then(|_| thread.reply.retry_prompt(&thread.title, &prompt));
        let history = conversation
            .import_history
            .then(|| thread.reply.conversation_context(&thread.title))
            .flatten();
        let sent = match history.as_deref().or(conversation.inherited.as_deref()) {
            Some(context) => bruhs_models::logic::portable::with_import_context(context, &prompt),
            None => prompt,
        };
        let request = Request {
            model: thread.model.id.clone(),
            model_options: thread.model.options.clone(),
            fresh_session: conversation.import_history || conversation.desktop_history,
            project_scoped: thread.project.is_some(),
            project_path: self
                .switchable
                .then(|| thread.reply.project_path().to_owned()),
            thread_id: id.to_owned(),
            session: conversation.session.clone(),
            prompt: sent,
            retry_prompt,
            thread_access: thread.access,
            permission_mode: self.access.mode(),
        };
        conversation.desktop_history = false;
        conversation.missing_retry_file = false;
        thread.reply.begin(visible, files);
        thread.reply.answering_with(&thread.model.id);
        conversation.generation += 1;
        conversation.running = Some(Rc::new(RefCell::new((self.launch)(request))));
        listen(thread.key, conversation, cx);
        self.tick(thread.reply.live_turn().and_then(|(at, _)| at), cx);
    }

    pub(crate) fn queued(&self, key: u64) -> usize {
        self.conversations.get(&key).map_or(0, |c| c.queue.len())
    }

    pub(crate) fn idle(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_none_or(|c| c.running.is_none() && !c.held && c.queue.is_empty())
    }

    pub(crate) fn generation(&self, key: u64) -> u64 {
        self.conversations.get(&key).map_or(0, |c| c.generation)
    }

    pub(crate) fn deliver_or_queue(
        &mut self,
        id: &str,
        thread: &mut Thread,
        prompt: String,
        cx: &mut Context<Action>,
    ) -> bool {
        if self.idle(thread.key) && self.can_send(thread) {
            self.launch(id, thread, prompt, Vec::new(), cx);
            return true;
        }
        let state = self.conversations.entry(thread.key).or_default();
        if let Some(queued) = state
            .queue
            .push_with_chips(id, &prompt, &[], EpochMs::now().as_f64())
        {
            self.last_queue_key += 1;
            state.add_row(id, queued, self.last_queue_key);
        }
        false
    }

    fn drain(&mut self, id: &str, thread: &mut Thread, cx: &mut Context<Action>) {
        let Some(conversation) = self.conversations.get_mut(&thread.key) else {
            return;
        };
        if !conversation.held {
            if let Some(next) = conversation.queue.next_for(id) {
                conversation.row_left(id, thread, &next.id);
                self.launch(
                    id,
                    thread,
                    expand_prompt(&next.text, &next.chips),
                    Vec::new(),
                    cx,
                );
            }
        }
    }
}

impl Sidebar {
    pub(super) fn working_tick(&mut self, cx: &mut Context<Action>) {
        let started = self.threads[&self.current]
            .reply
            .live_turn()
            .and_then(|(at, _)| at);
        if let Some(live) = &mut self.live {
            live.tick(started, cx);
        }
    }

    pub(super) fn retry_turn(&mut self, key: u64, cx: &mut Context<Action>) {
        let Some(live) = &mut self.live else { return };
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        if key != thread.key || live.working(key) || !live.can_send(thread) {
            return;
        }
        let Some((prompt, files)) = thread.reply.take_failed_prompt(|file| {
            live.store.as_ref().is_some_and(|store| store.accepts(file))
        }) else {
            if thread.reply.can_retry() {
                live.conversations
                    .entry(key)
                    .or_default()
                    .missing_retry_file = true;
            }
            return;
        };
        live.launch(&self.current, thread, prompt, files, cx);
        self.retry_diff(cx);
        self.refresh_shelves();
        cx.focus("draft");
    }

    pub(super) fn submit(&mut self, cx: &mut Context<Action>) {
        if self.accept_mention(cx) || self.submit_local(cx) {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let id = &self.current;
        let thread = self.threads.get_mut(id).expect("active thread");
        let ready = live.can_send(thread);
        let state = live.conversations.entry(thread.key).or_default();
        if state.editing() {
            if invalid(thread).is_none() {
                state.save_edit(id, thread);
                cx.focus("draft");
            }
            return;
        }
        let mut stopped = None;
        let (command, available) = action(Some(state), thread);
        if (!ready && command != ComposerAction::Interrupt)
            || !available
            || invalid(thread).is_some()
        {
            return;
        }
        match command {
            ComposerAction::Queue => {
                let Some(queued) = state.queue.push_with_chips(
                    id,
                    &thread.draft,
                    &thread.chips,
                    EpochMs::now().as_f64(),
                ) else {
                    return;
                };
                live.last_queue_key += 1;
                state.add_row(id, queued, live.last_queue_key);
                thread.draft.clear();
                thread.chips.clear();
            }
            ComposerAction::Interrupt => {
                stopped = Some((thread.key, state.generation));
                state.interrupt(thread, cx);
                live.stop_clock_when_idle(cx);
            }
            ComposerAction::Resume => {
                state.held = false;
                live.drain(id, thread, cx);
            }
            ComposerAction::Send => {
                let prompt = expand_prompt(&thread.draft, &thread.chips)
                    .trim()
                    .to_owned();
                let (prompt, files) = thread.files.take(&prompt);
                if prompt.is_empty() {
                    return;
                }
                state.held = false;
                thread.draft.clear();
                thread.chips.clear();
                live.launch(id, thread, prompt, files, cx);
            }
            ComposerAction::Steer | ComposerAction::SteerUnavailable => return,
        }
        if let Some((key, generation)) = stopped {
            self.settle_thread_waits(key, generation, crate::messaging::Ended::Stopped);
        }
        self.prompts.close();
        self.refresh_shelves();
        cx.focus("draft");
    }

    pub(super) fn receive(
        &mut self,
        key: u64,
        generation: u64,
        event: Event,
        cx: &mut Context<Action>,
    ) {
        let id = self.id(key).to_owned();
        let Some(live) = &mut self.live else { return };
        let Some(state) = live.conversations.get_mut(&key) else {
            return;
        };
        if state.generation != generation || state.running.is_none() {
            return;
        }
        let thread = self.threads.get_mut(&id).expect("running thread");
        let mut changed = None;
        let review = matches!(event, Event::Permission(_) | Event::PermissionCancelled(_));
        let mut attention = None;
        match event {
            Event::Permission(request) => {
                attention = state.attention(&request);
                state.request(key, request, cx);
            }
            Event::PermissionCancelled(id) => state.withdraw(key, &id, cx),
            Event::Session(session) => {
                if session.is_some() {
                    state.import_history = false;
                    state.inherited = None;
                }
                state.session = session;
            }
            Event::Done | Event::Failed(_) | Event::Blocked(_) => {
                state.running.take();
                state.clear_reviews(key, cx);
                state.held = matches!(event, Event::Blocked(_)) && !state.queue.is_empty();
                let error = if let Event::Failed(message) | Event::Blocked(message) = event {
                    Some(message)
                } else {
                    None
                };
                let reason = if error.is_some() {
                    crate::alerts::Reason::Failed
                } else {
                    crate::alerts::Reason::Completed
                };
                let ended = match &error {
                    Some(message) => crate::messaging::Ended::Failed(message.clone()),
                    None => crate::messaging::Ended::Replied(thread.reply.last_answer()),
                };
                thread.reply.finish(false, error);
                live.drain(&id, thread, cx);
                live.stop_clock_when_idle(cx);
                self.settle_thread_waits(key, generation, ended);
                self.refresh_shelves();
                self.thread_attention(&id, reason, cx);
                return;
            }
            Event::Threads(call) => {
                listen(key, state, cx);
                return self.answer_thread_call(key, call, cx);
            }
            other => changed = thread.reply.apply(other),
        }
        listen(key, state, cx);
        if let Some(message) = changed {
            self.refresh_diff(key, message, cx);
        }
        if review {
            self.refresh_shelves();
        }
        if let Some(reason) = attention {
            self.thread_attention(&id, reason, cx);
        }
    }
}
