//! The live desktop is a separate entry point. An imported workspace can
//! never supply an executable path, project directory or session to a turn.
use super::{Action, App, EpochMs, FoldOpen, Sidebar, SidebarFacts, Thread};
pub(crate) mod composer;
pub use composer::hints::{ComposerHints, PullRequest, PullRequests, Skill};
pub(crate) mod context_meter;
mod dictation;
pub(crate) mod export;
mod voice;
pub use crate::dock::boards::{BoardSave, BoardStorage, OpenedBoard};
pub use crate::dock::inbox::{mail, CalendarUpdates, InboxData, InboxRequest, InboxService};
pub use crate::dock::keyboard::{KeymapDisk, KeymapFile};
pub use crate::dock::settings::code::{CodeHost, CodePreferences};
pub use crate::dock::settings::diagnostics::{Process, Resources};
pub use crate::dock::settings::providers::{RuntimeCheck, RuntimeHost, RuntimeState};
pub use crate::dock::settings::{devices, maintenance::MaintenanceHost, About, Component};
pub use crate::dock::tasks::handoff::WorkbenchHost;
pub use crate::model_picker::RuntimeModelHost;
pub use crate::task_threads::TaskThreadHost;
pub use crate::titles::{FirstTitleFailure, TitleHost, TitleRequest, TitleSource, TitleTurn};
pub use crate::trust::WorkspaceTrustHost;
pub(crate) use composer::{limit_hint, Command as ComposerCommand, LIMIT_HINT_HEIGHT};
pub(crate) use dictation::Command as DictationCommand;
pub use dictation::{DesktopServices, Dictation, DictationInput, Recording, Speech};
pub use export::{ExportHost, ExportRequest, ExportWidget, WidgetSource};
pub use voice::{
    Cleanup as VoiceCleanup, Destination as VoiceDestination, MicrophoneLevel, ShortcutMode,
    TestRecording, VoiceDevices, VoiceSettings,
};
mod files;
pub(crate) use files::{Attachments, FileEvent};
pub use files::{FileStore, WindowCapture};
mod notice;
mod permission;
pub(crate) const QUESTION_ADVANCE: &str = "advance-answer";
pub(crate) use permission::Command as PermissionCommand;
pub use permission::{Permission, QuestionFile};
pub(crate) mod languages;
pub(crate) mod mentions;
mod phone_prompt;
pub(crate) mod placement;
pub use placement::{
    cleanup::{Outcome as CleanupOutcome, Request as CleanupRequest},
    CreatedWorktree, GitHost, GitSummary, ScratchHost, WorktreeHost, WorktreeRequest,
};
pub(crate) use placement::{scratch_folder, Place};
mod queued;
mod quota;
pub(crate) use quota::Event as QuotaEvent;
pub use quota::{QuotaHost, QuotaPreferences};
mod recovery;
pub(crate) mod roles;
mod routing;
mod secret;
pub(crate) use secret::Command as SecretCommand;
pub use secret::{Outcome as SecretOutcome, Secret};
mod send_button;
mod setup;
mod steer;
mod thread_calls;
pub mod thread_import;
mod working;
#[cfg(test)]
pub(crate) use working::work;
pub(crate) mod slash;
pub(crate) use setup::{account_model_changed, Event as SetupEvent};
pub use setup::{
    Account, Checked as AccountCheck, Operation as AccountOperation, SetupHost,
    Status as AccountStatus, Target as AccountTarget,
};
#[cfg(test)]
mod tests;
use bruhs_models::{
    agent::AgentProvider,
    logic::{
        attachments::UploadedFile,
        commands::{classify_command, CommandKind},
        composer_text::{exceeds_message_limit_with, MESSAGE_LIMIT_HINT},
        context_chip::{expand_prompt, extra_limit_chars},
        follow_up::{
            action_enabled_for, composer_action, ComposerAction, FollowUp, STEER_UNAVAILABLE,
        },
        queue::PromptQueue,
        transcript::ToolCall,
    },
    Uuid,
};
use peel::{Context, View};
pub(crate) use queued::Command as QueueCommand;
pub(crate) use send_button::disabled_send_button;
use std::{
    cell::RefCell,
    collections::HashMap,
    future::poll_fn,
    rc::Rc,
    task::{self, Poll},
};
pub use thread_calls::ThreadCall;

#[derive(Default)]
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
    /// The access mode chosen in the composer when this turn starts,
    /// narrowed by the thread's role.
    pub permission_mode: bruhs_models::agent::PermissionMode,
    /// The reasoning effort to send: the role's, the model's, or the
    /// window's default when the model takes it.
    pub effort: Option<String>,
    /// The thread role's instructions, added to every turn.
    pub instructions: Option<String>,
    /// Claude's `--autocompact` token count. Other runtimes get none.
    pub autocompact: Option<String>,
    /// The thread's Kiro agent and effort; empty for other models.
    pub kiro_selection: bruhs_models::agent_extensions::KiroSelection,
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
    /// Tokens billed for one model request and how full the window is.
    Usage(bruhs_models::api::UsageInfo),
    Result {
        answer: String,
        duration_ms: u64,
        /// The turn's billed sum; its window size is usually unknown.
        usage: Option<bruhs_models::api::UsageInfo>,
    },
    /// Stored paths for media the answer names, keyed by the named path.
    Media(std::collections::BTreeMap<String, String>),
    /// Files the user sent with a question answer in this turn.
    Files(Vec<UploadedFile>),
    /// The provider refused the turn at its usage limit. Carries the reset
    /// time in Unix milliseconds when the provider reported one.
    Limited(Option<i64>),
    /// The agent needs a credential or a connected account.
    Secret(Secret),
    /// A credential request was answered, possibly on another surface.
    SecretResolved(String),
    Failed(String),
    /// Stop the turn and require explicit user action to release its queue.
    Blocked(String),
    /// The agent asked about the app's other threads.
    Threads(ThreadCall),
    Done,
}

/// Each handle owns one running turn. Dropping it must cancel the producer.
/// Pending polls register a wakeup, so idle conversations need no timer.
pub trait Turn {
    fn poll_event(&mut self, cx: &mut task::Context<'_>) -> Poll<Event>;
    /// Write a follow-up into this running turn. Returns the delivery to
    /// run off the UI thread, or None when this runtime cannot steer.
    fn steer(&mut self, _prompt: String) -> Option<SteerDelivery> {
        None
    }
}

/// Delivers a steered prompt to a running turn and reports a failure.
pub type SteerDelivery = Box<dyn FnOnce() -> Result<(), String> + Send>;

type Running = Rc<RefCell<Box<dyn Turn>>>;
type Launch = Box<dyn FnMut(Request) -> Box<dyn Turn>>;

#[derive(Default)]
struct Conversation {
    running: Option<Running>,
    reviews: std::collections::VecDeque<permission::Review>,
    generation: u64,
    session: Option<String>,
    session_provider: Option<AgentProvider>,
    turn_provider: Option<AgentProvider>,
    import_history: bool,
    desktop_history: bool,
    inherited: Option<std::sync::Arc<str>>,
    import_key: Option<std::sync::Arc<str>>,
    missing_retry_file: bool,
    queue: PromptQueue,
    panel: queued::Panel,
    held: bool,
    secret: secret::Slot,
    quota: quota::Limit,
    role: roles::Assigned,
    steer: steer::Pending,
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
    quota: quota::Service,
    pub(crate) places: placement::Service,
    pub(crate) roles: roles::Settings,
    feedback: notice::Feedback,
    pub(crate) formatting: composer::Formatting,
    pub(crate) send_shortcut: bruhs_ui::input::SendShortcut,
    pub(crate) follow_up_steer: bool,
    pub(crate) context: context_meter::Menu,
    pub(crate) export: export::Panel,
    pub(crate) kiro: crate::model_picker::kiro::Agents,
    pub(crate) hints: composer::hints::State,
    pub(crate) pasted_text: std::collections::HashSet<String>,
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
    live.quota.host = services.quota;
    live.places.host = services.worktrees;
    if data_dir.is_some() && services.live_store.is_some() {
        live.places.scratch = services.scratch;
    }
    live.places.git.host = services.git;
    live.hints.host = services.hints;
    if let Some(account) = live.account.as_mut() {
        account.host = services.setup;
    }
    live.context.api_key = services.claude_api_key;
    live.export.host = services.export;
    live.kiro.host.clone_from(&services.runtime_models);
    sidebar
        .panel
        .apply_diff_preferences(services.diff_preferences.as_ref());
    if let Some(dir) = data_dir {
        sidebar = match &services.live_store {
            Some(path) => recovery::open_store(sidebar, dir, path)?,
            None => recovery::open_with_history(sidebar, dir, services.desktop_history.as_deref())?,
        };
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
    sidebar.panel.manual_panels = services.manual_panels;
    sidebar.panel.external_pulls = services.external_pulls;
    sidebar.panel.service = services.panel;
    sidebar.dock.usage.load = services.usage;
    sidebar.apply_launch_appearance(services.appearance, services.themes);
    sidebar.dock.boards.storage = services.boards;
    sidebar.dock.about = services.about;
    sidebar.dock.keymap = services.keymap;
    sidebar.dock.diagnostics.read = services.diagnostics;
    sidebar.dock.runtimes.host = services.runtimes;
    sidebar.models.runtimes = services.runtime_models;
    sidebar.dock.board.handoff.host = services.workbench;
    sidebar.dock.code.host = services.code;
    sidebar.dock.code.import(services.code_preferences);
    if let Some(projects) = services.project_auto_pull {
        sidebar.dock.code.project_auto_pull = projects;
    }
    sidebar.task_threads.host = services.task_threads;
    if services.titles.is_some() {
        sidebar.titles.host = services.titles;
        sidebar.refresh();
    }
    sidebar.dock.trusted.host = services.workspace_trust.clone();
    sidebar.dock.automations.host = services.automations;
    sidebar.trust.host = services.workspace_trust;
    sidebar.dock.inbox.service = services.inbox;
    sidebar.install_imports(services.imports, services.move_in);
    sidebar.layout.pictures.host = services.media;
    sidebar.layout.widgets.host = services.widgets;
    if let Some(prefs) = services
        .thread_notifications
        .filter(|_| !sidebar.alerts.saved)
    {
        sidebar.alerts.prefs = prefs;
    }
    let dock = &mut sidebar.dock;
    dock.voice.attach(services.voice, services.voice_devices);
    dock.install_system_settings(services.maintenance, services.devices, services.backup);
    dock.install_recording(services.meeting_audio, services.meeting_recorder);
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
    let switchable = root.is_some();
    let general_home = if project.is_empty() {
        root.clone()
    } else {
        None
    };
    let mut history = crate::snapshot::History::default();
    history.set_project_path(root);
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
            history,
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
        quota: Default::default(),
        places: Default::default(),
        roles: Default::default(),
        feedback: Default::default(),
        formatting: Default::default(),
        send_shortcut: Default::default(),
        follow_up_steer: false,
        context: Default::default(),
        export: Default::default(),
        kiro: Default::default(),
        hints: Default::default(),
        pasted_text: Default::default(),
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

fn action(
    conversation: Option<&Conversation>,
    thread: &Thread,
    follow_up: FollowUp,
    opposite: bool,
) -> (ComposerAction, bool) {
    let running = conversation.is_some_and(|c| c.running.is_some());
    let empty = thread.draft.trim().is_empty() && (running || !thread.files.ready());
    let command = composer_action(
        running,
        empty,
        opposite,
        conversation.is_some_and(|c| c.held),
        conversation.is_some_and(|c| !c.queue.is_empty()),
        follow_up,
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
    if !matches!(
        classify_command(
            thread.draft.trim(),
            AgentProvider::for_model(&thread.model.id),
        ),
        CommandKind::Send | CommandKind::Role(_)
    ) {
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
                .is_none_or(|account| account.ready_for(thread))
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
            && !self.places.placing(key)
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
            && !self.places.placing(key)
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
            state.session_provider = None;
            state.import_history = true;
            state.role.session_stamp = None;
        }
    }

    pub fn working(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_some_and(|c| c.running.is_some())
    }

    pub(super) fn missing_project(&self, thread: &Thread) -> bool {
        thread.reply.place().unverified_scratch.is_some()
            || self.unavailable.contains(thread.reply.project_path())
    }

    pub(super) fn can_send(&self, thread: &Thread) -> bool {
        !self.missing_project(thread)
            && !self.places.placing(thread.key)
            && self
                .account
                .as_ref()
                .is_none_or(|account| account.can_send(thread))
    }

    fn launch(
        &mut self,
        id: &str,
        thread: &mut Thread,
        visible: String,
        files: Vec<UploadedFile>,
        cx: &mut Context<Action>,
    ) {
        let prompt = composer::turn_prompt(&visible, &files, &self.pasted_text);
        for file in &files {
            self.pasted_text.remove(&file.path);
        }
        self.context.sent(thread.key);
        let permission_mode = self.turn_access(thread);
        let role = self.turn_role(thread);
        let conversation = self.conversations.entry(thread.key).or_default();
        let route = conversation.role_route(&thread.model.id, role.instructions.as_deref());
        let retry_prompt = route
            .session
            .as_ref()
            .and_then(|_| thread.reply.retry_prompt(&thread.title, &prompt));
        let forked = route.session.is_none() && thread.reply.fork().is_some();
        let history = (conversation.import_history || route.carry || forked)
            .then(|| thread.reply.conversation_context(&thread.title))
            .flatten();
        let sent = match history.as_deref().or(conversation.inherited.as_deref()) {
            Some(context) => bruhs_models::logic::portable::with_import_context(context, &prompt),
            None => prompt,
        };
        let request = Request {
            model: thread.model.id.clone(),
            model_options: role.options,
            effort: role.effort,
            instructions: role.instructions,
            autocompact: role.autocompact,
            kiro_selection: role.kiro,
            fresh_session: route.fresh,
            project_scoped: thread.project.is_some(),
            project_path: self
                .switchable
                .then(|| thread.reply.project_path().to_owned()),
            thread_id: id.to_owned(),
            session: route.session,
            prompt: sent,
            retry_prompt,
            thread_access: thread.access,
            permission_mode,
        };
        conversation.desktop_history = false;
        conversation.missing_retry_file = false;
        conversation.turn_provider = Some(route.provider);
        thread.updated_at_ms = EpochMs::now().as_millis();
        if let Some(branch) = self.places.git.current(thread) {
            thread.reply.record_branch(branch);
        }
        thread.shelf.sent_turn(thread.key, cx);
        thread.begin_turn(visible, files, cx);
        thread.reply.answering_with(&thread.model.id);
        conversation.generation += 1;
        conversation.running = Some(Rc::new(RefCell::new((self.launch)(request))));
        listen(thread.key, conversation, cx);
        self.tick(thread.reply.live_turn().and_then(|(at, _)| at), cx);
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
        live.place_and_launch(
            &self.current,
            thread,
            prompt,
            files,
            &self.dock.code.worktrees,
            cx,
        );
        self.retry_diff(cx);
        self.refresh_shelves();
        cx.focus("draft");
    }

    pub(super) fn submit(&mut self, cx: &mut Context<Action>) {
        if !self.accept_mention(cx) {
            self.send_draft(false, cx);
        }
    }

    pub(super) fn send_draft(&mut self, opposite: bool, cx: &mut Context<Action>) {
        if self.submit_local(cx) || self.submit_role(cx) {
            return;
        }
        let Some(live) = &mut self.live else { return };
        let id = &self.current;
        let thread = self.threads.get_mut(id).expect("active thread");
        let ready = live.can_send(thread);
        let state = live.conversations.entry(thread.key).or_default();
        if state.editing() {
            if !opposite && invalid(thread).is_none() {
                state.save_edit(id, thread);
                cx.focus("draft");
            }
            return;
        }
        let mut stopped = None;
        let follow_up = steer::follow_up(live.follow_up_steer, thread);
        let state = live.conversations.entry(thread.key).or_default();
        state.steer.error = None;
        let (command, available) = action(Some(state), thread, follow_up, opposite);
        if command == ComposerAction::SteerUnavailable && opposite {
            state.steer.error = Some(STEER_UNAVAILABLE.into());
            return;
        }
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
            ComposerAction::Send
                if live
                    .context
                    .summarizes_first(thread, state.running.is_some()) =>
            {
                live.summarize_then_send(id, thread, cx);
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
                live.place_and_launch(id, thread, prompt, files, &self.dock.code.worktrees, cx);
            }
            ComposerAction::Steer => {
                if !state.steer(thread, (live.store.as_ref(), &live.pasted_text), cx) {
                    return;
                }
            }
            ComposerAction::SteerUnavailable => return,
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
        let review = matches!(
            event,
            Event::Permission(_)
                | Event::PermissionCancelled(_)
                | Event::Secret(_)
                | Event::SecretResolved(_)
        );
        let mut attention = None;
        match event {
            Event::Permission(request) => {
                attention = state.attention(&request);
                state.request(key, request, cx);
            }
            Event::PermissionCancelled(id) => state.withdraw(key, &id, cx),
            Event::Session(session) => state.record_session(session),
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
                thread.updated_at_ms = EpochMs::now().as_millis();
                if id != self.current {
                    self.unread.insert(id.clone());
                }
                live.drain_unless_limited(&id, thread, cx);
                live.stop_clock_when_idle(cx);
                self.settle_thread_waits(key, generation, ended);
                self.refresh_shelves();
                self.thread_attention(&id, reason, cx);
                if id == self.current && reason == crate::alerts::Reason::Completed {
                    self.review_completed_turn(cx);
                }
                return;
            }
            Event::Threads(call) => {
                listen(key, state, cx);
                return self.answer_thread_call(key, call, cx);
            }
            Event::Secret(request) => attention = Some(state.secret_request(request)),
            Event::SecretResolved(id) => state.secret_resolved(&id),
            Event::Limited(reset) => state.limited(reset),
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
