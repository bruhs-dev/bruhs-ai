use super::{Action, Conversation, Live, Sidebar};
use crate::{
    model_picker::Selection,
    projects::Project,
    prompts::Prompts,
    snapshot::{History, StoredMessage},
    EpochMs, FoldOpen, SidebarFacts,
};
use bruhs_models::{
    agent::{AgentProvider, ModelId},
    delivery::{generation::GenerationOptions, writer_catalog::WriterCliModel},
    logic::{
        context_chip::ContextChip,
        queue::{PromptQueue, QueuedPrompt},
        saved_prompt::StashEntry,
    },
    Uuid,
};
use bruhs_os::state_file::{self, DiskVersion, StateLock};
use peel::Context;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const SAVE: &str = "save-live-chat";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Workspace {
    peel_chat_version: u32,
    launch_project: String,
    provider: AgentProvider,
    current_model: String,
    active_thread_id: String,
    threads: Vec<Chat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    peel_archive: Vec<crate::archive::Entry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    thread_origins: BTreeMap<String, Origin>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    hidden_inline_thread_details: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    task_linked: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    right_panel_width: Option<f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    diff_viewed: Arc<bruhs_models::logic::review::ViewedBook>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    diff_collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    editor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat_width: Option<crate::details::ChatWidth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thread_notifications: Option<crate::alerts::Preferences>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peel_shortcuts: Option<Arc<Vec<bruhs_models::logic::keybindings::Keybinding>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peel_voice: Option<super::VoiceSettings>,
    #[serde(
        default,
        skip_serializing_if = "crate::model_picker::Access::is_default"
    )]
    peel_access: crate::model_picker::Access,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peel_code: Option<super::CodePreferences>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task_view_mode: Option<bruhs_models::TaskViewMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    health_interval: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    calendar_rail_hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scheduling_preferences: Option<Arc<bruhs_models::SchedulingPreferences>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    day_plan_undo: Option<Arc<crate::dock::DayPlanReceipt>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    projects: Arc<Vec<crate::dock::TaskProject>>,
    #[serde(default)]
    project_list: Arc<crate::dock::CheckoutList>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    work_items: Arc<Vec<Arc<crate::dock::Task>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    calendar_events: Arc<Vec<bruhs_ui::calendar::PersistedCalendarEvent>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    google_events: Arc<Vec<bruhs_models::CalendarEvent>>,
    #[serde(
        default,
        skip_serializing_if = "crate::dock::inbox::CalendarSources::is_empty"
    )]
    calendar_sources: Arc<crate::dock::inbox::CalendarSources>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    meeting_notes: Arc<Vec<bruhs_models::MeetingNote>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    meeting_folders: Arc<Vec<bruhs_models::MeetingFolder>>,
    saved_prompts: Vec<StashEntry>,
    favorite_models: BTreeSet<String>,
    recent_projects: Vec<Project>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Origin {
    SideChat(String),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chat {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    desktop_history: bool,
    id: String,
    #[serde(skip_serializing)]
    side_chat_parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    import_context: Option<Arc<str>>,
    title: String,
    updated_at_ms: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    settled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    settled_at_ms: Option<EpochMs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snoozed_until_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    idle_settle_resumed_at: Option<EpochMs>,
    project_name: String,
    project_path: String,
    model_id: String,
    model_options: GenerationOptions,
    peel_model: Option<Arc<WriterCliModel>>,
    messages: Vec<Arc<StoredMessage>>,
    session_id: Option<String>,
    session_provider: Option<AgentProvider>,
    fresh_session: bool,
    prompt_queue: Vec<QueuedPrompt>,
    peel_draft: String,
    peel_chips: Vec<ContextChip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    peel_files: Vec<super::files::Saved>,
    peel_edit: Option<super::queued::SavedEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thread_access: Option<bruhs_models::thread_link::ThreadAccess>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid Peel chat recovery file. The original has not been changed.",
    )
}

impl Workspace {
    fn capture(sidebar: &Sidebar, live: &Live, disk: &Recovery) -> Self {
        let provider = disk.provider;
        let mut thread_origins = BTreeMap::new();
        let threads = sidebar
            .ids
            .iter()
            .filter(|id| !id.is_empty())
            .map(|id| {
                let t = sidebar
                    .threads
                    .get(id)
                    .unwrap_or_else(|| &sidebar.archive.threads[id]);
                let state = live.conversations.get(&t.key);
                let session_id = state.and_then(|c| c.session.clone());
                if let Some(parent) = &t.parent {
                    thread_origins.insert(id.clone(), Origin::SideChat(parent.clone()));
                }
                Chat {
                    id: id.clone(),
                    desktop_history: state.is_some_and(|c| c.desktop_history),
                    side_chat_parent: None,
                    import_context: state.and_then(|c| c.inherited.clone()),
                    title: t.title.clone(),
                    updated_at_ms: t.updated_at_ms,
                    pinned: t.shelf.pinned,
                    settled: t.shelf.settled,
                    settled_at_ms: t.shelf.settled_at_ms,
                    snoozed_until_ms: t.shelf.snoozed_until_ms,
                    idle_settle_resumed_at: t.shelf.idle_settle_resumed_at,
                    project_name: sidebar.project_name(t).to_owned(),
                    project_path: t.reply.project_path().to_owned(),
                    model_id: t.model.id.clone(),
                    model_options: t.model.options.clone(),
                    peel_model: t.model.metadata.clone(),
                    messages: t.reply.checkpoint(),
                    session_provider: session_id.as_ref().map(|_| provider),
                    session_id,
                    fresh_session: state.is_some_and(|c| c.import_history),
                    prompt_queue: state.map(|c| c.queue.for_thread(id)).unwrap_or_default(),
                    peel_draft: t.draft.clone(),
                    peel_chips: t.chips.clone(),
                    peel_files: t.files.save(),
                    peel_edit: state.and_then(Conversation::saved_edit),
                    thread_access: (t.access != bruhs_models::thread_link::ThreadAccess::Off)
                        .then_some(t.access),
                }
            })
            .collect();
        Self {
            peel_chat_version: VERSION,
            launch_project: disk.root.clone(),
            provider,
            current_model: sidebar.models.initial.id.clone(),
            active_thread_id: sidebar.current.clone(),
            peel_archive: sidebar.archive.order.clone(),
            threads,
            thread_origins,
            hidden_inline_thread_details: sidebar.layout.hidden.clone(),
            task_linked: sidebar.task_linked.clone(),
            right_panel_width: sidebar.panel.preferred_width,
            diff_viewed: sidebar.panel.viewed.clone(),
            diff_collapsed: sidebar.panel.collapsed,
            editor_id: sidebar.panel.editor_id.clone(),
            peel_shortcuts: sidebar.keybindings.saved(),
            peel_voice: sidebar.dock.voice.saved(),
            peel_code: sidebar.dock.code.saved_preferences(),
            peel_access: live.access,
            chat_width: (sidebar.layout.width != crate::details::ChatWidth::default())
                .then_some(sidebar.layout.width),
            thread_notifications: sidebar.alerts.saved.then_some(sidebar.alerts.prefs),
            task_view_mode: (sidebar.dock.board.mode() == bruhs_models::TaskViewMode::Board)
                .then_some(bruhs_models::TaskViewMode::Board),
            calendar_rail_hidden: sidebar.dock.agenda.rail_hidden,
            health_interval: (sidebar.dock.runtimes.interval
                != crate::dock::settings::providers::DEFAULT_INTERVAL)
                .then_some(sidebar.dock.runtimes.interval),
            projects: sidebar.dock.board.saved_projects(),
            project_list: sidebar.dock.board.checkouts(),
            work_items: sidebar.dock.board.items.clone(),
            calendar_events: sidebar.dock.agenda.events.clone(),
            google_events: sidebar.dock.agenda.google_events.clone(),
            calendar_sources: sidebar.dock.inbox.sources.clone(),
            day_plan_undo: sidebar.dock.agenda.day_plan_undo.clone(),
            scheduling_preferences: (sidebar.dock.agenda.preferences.updated_at_ms != 0)
                .then(|| sidebar.dock.agenda.preferences.clone()),
            meeting_notes: sidebar.dock.agenda.notes.clone(),
            meeting_folders: sidebar.dock.agenda.meeting_folders.clone(),
            saved_prompts: sidebar
                .prompts
                .snapshot()
                .into_iter()
                .map(|p| (*p).clone())
                .collect(),
            favorite_models: sidebar.models.favorites.clone(),
            recent_projects: sidebar.projects.clone(),
        }
    }
}

fn valid_chips(text: &str, chips: &[ContextChip]) -> bool {
    let mut end = 0;
    chips.iter().all(|chip| {
        let valid =
            end <= chip.start && chip.start < chip.end && text.get(chip.start..chip.end).is_some();
        end = chip.end;
        valid
    })
}

impl Workspace {
    fn restore(mut self, live: &mut Live, disk: &Recovery) -> io::Result<Sidebar> {
        if self.peel_chat_version != VERSION
            || self.launch_project != disk.root
            || self.provider != disk.provider
        {
            return Err(invalid());
        }
        let home = bruhs_os::home_dir().and_then(|p| p.canonicalize().ok());
        let mut paths = HashSet::new();
        for project in &self.recent_projects {
            let path = Path::new(&project.path);
            if project.path != disk.root && !home.as_ref().is_some_and(|h| path.starts_with(h)) {
                return Err(invalid());
            }
            if !paths.insert(&project.path) || !path.is_absolute() || project.name.is_empty() {
                return Err(invalid());
            }
            if !Project::from_directory(path).is_ok_and(|p| p.path == project.path) {
                live.unavailable.insert(project.path.clone());
            }
        }
        let mut ids = HashSet::new();
        for t in &mut self.threads {
            if let Some(Origin::SideChat(parent)) = self.thread_origins.remove(&t.id) {
                if t.side_chat_parent.replace(parent).is_some() {
                    return Err(invalid());
                }
            }
            let valid_location = if t.project_name.is_empty() {
                live.general_home.as_ref() == Some(&t.project_path)
            } else {
                paths.contains(&t.project_path)
            };
            if !ids.insert(&t.id)
                || Uuid::parse_str(&t.id).is_err()
                || !valid_location
                || t.side_chat_parent
                    .as_ref()
                    .is_some_and(|parent| parent == &t.id || !ids.contains(parent))
                || (t.import_context.is_some()
                    && (t.side_chat_parent.is_none() || t.session_id.is_some()))
                || !t
                    .model_id
                    .parse::<ModelId>()
                    .is_ok_and(|m| m.provider() == self.provider)
                || t.session_provider != t.session_id.as_ref().map(|_| self.provider)
                || (t.fresh_session && t.session_id.is_some())
                || t.peel_files.len() > bruhs_models::logic::attachments::MAX_FILES_PER_MESSAGE
                || !valid_chips(&t.peel_draft, &t.peel_chips)
            {
                return Err(invalid());
            }
            let mut queued = HashSet::new();
            for q in &t.prompt_queue {
                if q.thread_id != t.id
                    || !queued.insert(&q.id)
                    || q.id.is_empty()
                    || !valid_chips(&q.text, &q.chips)
                {
                    return Err(invalid());
                }
            }
            if let Some(edit) = &t.peel_edit {
                if !queued.contains(&edit.id) || !valid_chips(&edit.prior_draft, &edit.prior_chips)
                {
                    return Err(invalid());
                }
            }
        }
        if !self.thread_origins.is_empty()
            || !ids.contains(&self.active_thread_id)
            || !self
                .hidden_inline_thread_details
                .iter()
                .all(|id| ids.contains(id))
        {
            return Err(invalid());
        }
        let entries = self.threads.iter_mut().map(|t| {
            let facts = SidebarFacts {
                id: &t.id,
                active: t.id == self.active_thread_id,
                updated_at_ms: t.updated_at_ms,
                idle_settle_after_ms: None,
                pinned: t.pinned,
                settled: t.settled,
                pin_rank: None,
                active_rank: None,
                snoozed_until_ms: t.snoozed_until_ms,
                working: false,
                needs_you: false,
                unread: false,
            };
            let history = History::recovered(
                std::mem::take(&mut t.messages),
                std::mem::take(&mut t.project_path),
            );
            (
                facts,
                std::mem::take(&mut t.project_name),
                std::mem::take(&mut t.title),
                history,
            )
        });
        let mut sidebar = Sidebar::collect_threads(
            entries,
            self.recent_projects,
            EpochMs::now(),
            true,
            FoldOpen {
                working: false,
                snoozed: false,
                settled: false,
            },
        );
        sidebar.panel.viewed = self.diff_viewed;
        sidebar.panel.collapsed = self.diff_collapsed;
        sidebar.layout.width = self.chat_width.unwrap_or_default();
        if let Some(prefs) = self.thread_notifications {
            sidebar.set_alert_preferences(prefs);
        }
        if let Some(saved) = self.peel_shortcuts {
            let rules =
                bruhs_models::logic::keybindings::rules_from_saved(Arc::unwrap_or_clone(saved), 1);
            sidebar.keybindings = crate::dock::keyboard::Shortcuts::custom(rules);
        }
        sidebar.dock.voice.restore(self.peel_voice);
        sidebar.dock.code.restore(self.peel_code);
        live.access = self.peel_access.sanitized();
        sidebar.dock.board.load(
            self.project_list,
            self.projects,
            self.work_items,
            self.task_view_mode
                .unwrap_or(bruhs_models::TaskViewMode::List),
        )?;
        sidebar.dock.agenda.rail_hidden = self.calendar_rail_hidden;
        if let Some(seconds) = self.health_interval {
            sidebar.dock.runtimes.set_interval(seconds);
        }
        sidebar.dock.agenda.events = self.calendar_events;
        sidebar.dock.agenda.google_events = self.google_events;
        sidebar
            .dock
            .inbox
            .restore(self.calendar_sources, &mut sidebar.dock.agenda);
        sidebar.dock.agenda.day_plan_undo = self.day_plan_undo;
        sidebar.dock.agenda.preferences = self.scheduling_preferences.unwrap_or_default();
        sidebar.dock.agenda.notes = self.meeting_notes;
        sidebar.dock.agenda.load_folders(self.meeting_folders)?;
        sidebar.panel.editor_id = self.editor_id;
        sidebar.panel.preferred_width = self.right_panel_width.filter(|width| {
            width.is_finite() && *width >= bruhs_models::logic::layout::RIGHT_PANEL_MIN_WIDTH
        });
        sidebar.prompts = Prompts::load(self.saved_prompts)?;
        sidebar.models.favorites = self.favorite_models;
        sidebar.compact_detail = true;
        sidebar.layout.hidden = self.hidden_inline_thread_details;
        sidebar.task_linked = self.task_linked;
        for t in self.threads {
            let thread = sidebar.threads.get_mut(&t.id).expect("validated thread");
            thread.shelf.settled_at_ms = t.settled_at_ms;
            thread.shelf.idle_settle_resumed_at = t.idle_settle_resumed_at;
            sidebar.layout.link(thread, t.side_chat_parent);
            thread.draft = t.peel_draft;
            thread.chips = t.peel_chips;
            thread.access = t
                .thread_access
                .unwrap_or(bruhs_models::thread_link::ThreadAccess::Off);
            thread.files = super::Attachments::restore(t.peel_files, live.store.as_ref());
            thread.model = Selection::new(t.model_id);
            thread.model.options = t.model_options;
            thread.model.metadata = t.peel_model;
            let mut state = Conversation {
                session: t.session_id,
                import_history: t.fresh_session,
                desktop_history: t.desktop_history,
                inherited: t.import_context,
                held: !t.prompt_queue.is_empty(),
                queue: PromptQueue::from_items(t.prompt_queue),
                ..Default::default()
            };
            state.restore_rows(&t.id, t.peel_edit, &mut live.last_queue_key);
            live.conversations.insert(thread.key, state);
        }
        sidebar.load_archive(self.peel_archive)?;
        Ok(sidebar)
    }
}

pub(super) struct Recovery {
    root: String,
    provider: AgentProvider,
    disk: Arc<Mutex<File>>,
    dirty: bool,
    phase: Phase,
    generation: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Scheduled,
    Streaming,
    Writing,
    Failed,
}

struct File {
    path: PathBuf,
    version: DiskVersion,
    written: u64,
    _lease: StateLock,
}

impl File {
    fn write(&mut self, generation: u64, state: Workspace) -> io::Result<()> {
        if generation <= self.written {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&state)?;
        state_file::guarded_write(&self.path, &mut self.version, &bytes, |bytes| {
            crate::workspace_copy::install(&self.path, bytes, false)
        })
        .map_err(io::Error::other)?;
        self.written = generation;
        Ok(())
    }
}

mod history;

pub(super) fn open(initial: Sidebar, data_dir: &Path) -> io::Result<Sidebar> {
    open_with_history(initial, data_dir, None)
}

pub(super) fn open_with_history(
    mut initial: Sidebar,
    data_dir: &Path,
    source: Option<&Path>,
) -> io::Result<Sidebar> {
    let thread = &initial.threads[&initial.current];
    let path = thread.reply.project_path();
    let root = if thread.project.is_some() {
        path.to_owned()
    } else {
        format!("general:{path}")
    };
    let provider = AgentProvider::for_model(&initial.models.initial.id);
    let directory = data_dir.join("peel");
    let digest = Sha256::digest(root.as_bytes());
    let path = directory.join(format!("{}-{digest:x}.json", provider.as_str()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&directory)?;
    if !fs::symlink_metadata(&directory)?.is_dir() {
        return Err(invalid());
    }
    let lease =
        state_file::acquire_lock(&path.with_extension("window")).map_err(io::Error::other)?;
    state_file::reject_non_file(&path)?;
    let (saved, version) = match fs::read(&path) {
        Ok(bytes) => (
            Some(serde_json::from_slice::<Workspace>(&bytes).map_err(|_| invalid())?),
            DiskVersion::of_bytes(&bytes),
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (None, DiskVersion::Missing),
        Err(e) => return Err(e),
    };
    let mut recovery = Recovery {
        root,
        provider,
        disk: Arc::new(Mutex::new(File {
            path,
            version,
            written: 0,
            _lease: lease,
        })),
        dirty: false,
        phase: Phase::Idle,
        generation: 0,
    };
    let saved = match (saved, source, thread.project) {
        (None, Some(source), None) => {
            let imported = history::read(&initial, &recovery, source)?;
            recovery.dirty = imported.is_some();
            imported
        }
        (saved, _, _) => saved,
    };
    if let Some(saved) = saved {
        let mut live = initial.live.take().expect("live");
        let mut restored = saved.restore(&mut live, &recovery)?;
        restored.models.initial = initial.models.initial.clone();
        restored.models.load = initial.models.load.take();
        restored.live = Some(live);
        restored.refresh_shelves();
        initial = restored;
    }
    initial.live.as_mut().expect("live").recovery = Some(recovery);
    Ok(initial)
}

impl Recovery {
    pub(super) fn phone_directory(&self) -> Option<PathBuf> {
        Some(self.disk.lock().ok()?.path.with_extension("connect"))
    }

    fn schedule(&mut self, cx: &mut Context<Action>, stream: bool) {
        if self.phase != Phase::Idle && !(self.phase == Phase::Streaming && !stream) {
            return;
        }
        self.phase = if stream {
            Phase::Streaming
        } else {
            Phase::Scheduled
        };
        cx.after(
            SAVE,
            Duration::from_millis(if stream { 3000 } else { 150 }),
            Action::Checkpoint,
        );
    }
}

impl Sidebar {
    pub(crate) fn record_change(&mut self, action: &Action, cx: &mut Context<Action>) {
        let stream = match action {
            Action::Received { event, .. } => matches!(
                event.as_ref(),
                super::Event::Thinking(_) | super::Event::Text(_)
            ),
            Action::Mention(
                super::mentions::Event::Move(_)
                | super::mentions::Event::Dismiss
                | super::mentions::Event::Search
                | super::mentions::Event::Matches(_),
            )
            | Action::Language(_)
            | Action::Slash(
                super::slash::Event::Step(_)
                | super::slash::Event::Dismiss
                | super::slash::Event::Close,
            )
            | Action::Checkpoint
            | Action::Phone(_)
            | Action::Archive(_)
            | Action::Dock(_)
            | Action::Files(
                super::FileEvent::Pick
                | super::FileEvent::Step(_)
                | super::FileEvent::Capture
                | super::FileEvent::Captured(_, Ok(None)),
            )
            | Action::CheckSaved(_)
            | Action::RetrySave
            | Action::Setup(_)
            | Action::Dictate(_)
            | Action::StartRename(_)
            | Action::EditTitle(_)
            | Action::CommitTitle { .. }
            | Action::CancelRename
            | Action::Search(_)
            | Action::Clear
            | Action::FilterProjects(_)
            | Action::Snooze(_)
            | Action::ExpireShelf
            | Action::Details(
                crate::details::Event::Open
                | crate::details::Event::Close
                | crate::details::Event::Activity
                | crate::details::Event::Measure(_)
                | crate::details::Event::Measured(_),
            )
            | Action::Terminal(_)
            | Action::Panel(_)
            | Action::ToggleActivity
            | Action::WorkingTick
            | Action::ToggleSidebar
            | Action::Back => return,
            _ => false,
        };
        self.schedule_checkpoint(cx, stream);
    }

    pub(crate) fn schedule_checkpoint(&mut self, cx: &mut Context<Action>, stream: bool) {
        if let Some(recovery) = self.live.as_mut().and_then(|l| l.recovery.as_mut()) {
            recovery.dirty = true;
            recovery.schedule(cx, stream);
        }
    }

    pub(crate) fn checkpoint(&mut self, cx: &mut Context<Action>) {
        let Some(live) = &self.live else { return };
        let Some(store) = &live.recovery else { return };
        let state = Workspace::capture(self, live, store);
        let store = self
            .live
            .as_mut()
            .and_then(|live| live.recovery.as_mut())
            .expect("captured live checkpoint");
        store.dirty = false;
        store.phase = Phase::Writing;
        store.generation += 1;
        let generation = store.generation;
        let disk = Arc::downgrade(&store.disk);
        let accepted = cx.submit(SAVE, move || {
            let Some(disk) = disk.upgrade() else {
                return Action::CheckSaved(Ok(()));
            };
            let result = disk.lock().expect("chat writer").write(generation, state);
            Action::CheckSaved(result.map_err(|error| error.to_string()))
        });
        assert!(accepted, "one pending chat checkpoint");
    }

    pub(crate) fn saved_chat(&mut self, result: Result<(), String>, cx: &mut Context<Action>) {
        let Some(store) = self.live.as_mut().and_then(|l| l.recovery.as_mut()) else {
            return;
        };
        if !matches!(store.phase, Phase::Writing | Phase::Failed) {
            return;
        }
        store.phase = Phase::Idle;
        if let Err(e) = result {
            eprintln!("Could not save chat: {e}");
            store.phase = Phase::Failed;
            store.dirty = true;
        }
        if store.dirty {
            store.schedule(cx, false)
        }
    }
}

impl Live {
    pub(crate) fn saving(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|store| store.phase == Phase::Writing || store.dirty)
    }
    pub(super) fn storage_status(&self) -> &'static str {
        match &self.recovery {
            Some(store) if store.phase == Phase::Writing || store.dirty => "Saving…",
            Some(_) => "Saved locally",
            None => "In memory",
        }
    }
    pub(crate) fn saved(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|s| !s.dirty && !matches!(s.phase, Phase::Writing | Phase::Failed))
    }
    pub(crate) fn failed_save(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|s| s.phase == Phase::Failed)
    }
}

impl Drop for Sidebar {
    fn drop(&mut self) {
        let Some(live) = &self.live else { return };
        let Some(store) = &live.recovery else { return };
        if !store.dirty && store.phase != Phase::Writing {
            return;
        }
        let state = Workspace::capture(self, live, store);
        let generation = store.generation + u64::from(store.dirty);
        if let Err(error) = store
            .disk
            .lock()
            .expect("chat writer")
            .write(generation, state)
        {
            eprintln!("Could not save chat before closing: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Control, Input, Session};

    fn window(root: &Path) -> io::Result<Session<Sidebar>> {
        let initial = super::super::with_setup(
            Some(root),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("no submission expected"),
        )?;
        let mut sidebar = open(initial, root)?;
        sidebar.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
        Ok(Session::new(sidebar, 1280., 740.))
    }

    pub(super) fn saved_file(dir: &Path) -> PathBuf {
        fs::read_dir(dir.join("peel"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|x| x == "json"))
            .unwrap()
    }

    fn only_request(ui: &mut Session<Sidebar>) -> peel::Request<Action> {
        let mut jobs = ui.take_requests();
        assert_eq!(jobs.len(), 1);
        jobs.pop().unwrap()
    }

    fn step(ui: &mut Session<Sidebar>) {
        let ready = only_request(ui).run().unwrap();
        assert!(ui.complete(ready));
    }

    #[test]
    fn agenda_ask_agent_restores_the_unsent_draft_after_immediate_close() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("ask-agent-about-schedule", Input::Activate));
        let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
            panic!("expected composer")
        };
        let prompt = value.clone();
        assert!(prompt.ends_with("My request: "));
        drop(ui);
        let reopened = window(dir.path()).unwrap();
        assert!(matches!(
            &reopened.node("draft").unwrap().control,
            Control::Editor { value, .. } if value == &prompt
        ));
    }

    #[test]
    fn panel_resize_only_saves_a_finished_drag_and_restores_it_after_close() {
        use peel::DividerEvent::*;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let left = |ui: &Session<_>| ui.node("panel-resize").unwrap().bounds.x + 4.;
        let drag =
            |ui: &mut Session<_>, event| assert!(ui.input("panel-resize", Input::Divider(event)));
        assert!(ui.input("panel-toggle", Input::Activate));
        for event in [
            Hover(true),
            Press(742),
            Release,
            Press(742),
            Move(602),
            Cancel,
        ] {
            drag(&mut ui, event);
        }
        assert_eq!(left(&ui), 740.);
        assert!(ui.take_requests().is_empty());
        drag(&mut ui, Press(742));
        drag(&mut ui, Move(-100));
        assert_eq!(left(&ui), 608.);
        drag(&mut ui, Move(642));
        assert_eq!(left(&ui), 640.);
        assert!(ui.take_requests().is_empty());
        drag(&mut ui, Release);
        step(&mut ui);
        step(&mut ui);
        assert!(ui.take_requests().is_empty());
        drag(&mut ui, Press(640));
        drag(&mut ui, Move(1278));
        assert_eq!(left(&ui), 920.);
        ui.resize(630., 740.);
        assert!(!ui.input("panel-resize", Input::Divider(Release)));
        ui.resize(1280., 740.);
        assert_eq!(left(&ui), 640.);
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("panel-toggle", Input::Activate));
        assert_eq!(left(&ui), 640.);
    }

    #[test]
    fn terminal_output_never_schedules_a_chat_checkpoint() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.take_requests().is_empty());
        ui.dispatch(Action::Terminal(crate::terminal::Event::Update(
            4,
            Ok(crate::terminal::Status::Live),
        )));
        assert!(
            ui.take_requests().is_empty(),
            "terminal wake scheduled a workspace write"
        );
        ui.dispatch(Action::Panel(crate::panel::Event::Close));
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("draft", Input::Edit("save this".into())));
        assert_eq!(ui.take_requests().len(), 1);
    }

    #[test]
    fn agenda_day_plan_checkpoint_restores_undo_and_saves_its_removal() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path();
        let mut ui = window(root).unwrap();
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit("Brief".into())));
        assert!(ui.input("task-create", Input::Activate));
        drop(ui);
        let initial = super::super::with_setup(
            Some(root),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("no send"),
        )
        .unwrap();
        let mut model = open(initial, root).unwrap();
        let morning = bruhs_ui::calendar::DateTime::new(2026, 11, 13, 8, 0, 0).unwrap();
        model.dock.agenda.test_now = Some(
            bruhs_models::EpochMs::new(bruhs_ui::calendar::instant_from_wall_clock(
                morning,
                bruhs_ui::calendar::local_offset_minutes_east,
            ))
            .unwrap(),
        );
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.shortcut(peel::Shortcut::character('y', true, false), Some("draft")));
        assert!(ui.input("day-plan-apply", Input::Activate));
        assert!(ui.node("day-plan-undo").is_none());
        step(&mut ui);
        step(&mut ui);
        assert!(ui.node("day-plan-undo").is_some());
        drop(ui);
        let mut ui = window(root).unwrap();
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        let dock = &ui.model().dock;
        assert_eq!(dock.agenda.events.len(), 1);
        assert_eq!(
            dock.board.items[0].planning.time_block_event_ids,
            std::slice::from_ref(&dock.agenda.events[0].id)
        );
        assert!(ui.input("day-plan-undo", Input::Activate));
        drop(ui);
        let ui = window(root).unwrap();
        let dock = &ui.model().dock;
        assert!(dock.agenda.events.is_empty());
        assert!(dock.agenda.day_plan_undo.is_none());
        assert!(dock.board.items[0].planning.time_block_event_ids.is_empty());
    }

    #[test]
    fn agenda_inbox_stream_persists_only_remaining_invitations_after_close() {
        use crate::dock::{inbox::Edit, Event};
        use bruhs_models::CalendarSyncEvent;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let change = |events| {
            Action::Dock(Event::Inbox(Edit::Events(Some(Arc::new(
                crate::chat::CalendarUpdates {
                    events,
                    unreadable: false,
                },
            )))))
        };
        let invite = |id: &str, title: &str| CalendarSyncEvent::EventUpserted {
            event: Box::new(
                serde_json::from_value(serde_json::json!({
                    "id":id,"title":title,"calendar_id":format!("primary:{id}"),
                    "google_event_id":"shared","start_at_ms":100000,"end_at_ms":200000,
                    "all_day":false,"created_at":0,"updated_at":0
                }))
                .unwrap(),
            ),
        };
        ui.dispatch(change(vec![
            invite("a", "A"),
            invite("b", "B"),
            invite("b", "Revised"),
        ]));
        assert_eq!(ui.model().dock.agenda.google_events.len(), 2);
        ui.dispatch(change(vec![CalendarSyncEvent::Disconnected {
            account: Some("a".into()),
        }]));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        let saved = &ui.model().dock.agenda.google_events;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].title, "Revised");
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(
            ui.node("calendar-cached").is_some(),
            "lost cached invitations on offline restart"
        );
        let mut b =
            bruhs_models::GoogleCalendarSyncState::connected(Some("secret@example.test".into()))
                .with_account("b");
        b.paused = true;
        ui.dispatch(Action::Dock(Event::Inbox(Edit::Received(Arc::new(
            crate::chat::InboxData {
                google: Some((vec![b], vec![])),
                ..Default::default()
            },
        )))));
        assert!(ui.node("calendar-cached").is_none());
        drop(ui);
        assert!(!std::fs::read_to_string(saved_file(dir.path()))
            .unwrap()
            .contains("secret@example.test"));
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(
            ui.node("calendar-cached").is_none(),
            "paused invitation exposed on offline restart"
        );
        assert_eq!(ui.model().dock.agenda.google_events.len(), 1);
        ui.dispatch(change(vec![CalendarSyncEvent::EventDeleted {
            google_event_id: "shared".into(),
            calendar_id: Some("primary:b".into()),
        }]));
        drop(ui);
        assert!(window(dir.path())
            .unwrap()
            .model()
            .dock
            .agenda
            .google_events
            .is_empty());
    }

    #[test]
    fn agenda_private_checkpoint_reopens_without_a_send() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        for (tab, title) in [
            ("agenda-calendar", "Planning"),
            ("agenda-meetings", "Notes"),
        ] {
            assert!(ui.input(tab, Input::Activate));
            if tab == "agenda-meetings" {
                ui.resize(1280., 900.);
                assert!(ui.input("meeting-folder-new", Input::Activate));
                assert!(ui.input("meeting-folder-name", Input::Edit("Research".into())));
                assert!(ui.input("meeting-folder-save", Input::Activate));
            }
            assert!(ui.input("agenda-new", Input::Activate));
            assert!(ui.input("agenda-title", Input::Edit(title.into())));
            assert!(ui.input("agenda-body", Input::Edit("🍊".into())));
            assert!(ui.input("agenda-save", Input::Activate));
        }
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        let agenda = &ui.model().dock.agenda;
        assert_eq!(agenda.events[0].title, "Planning");
        assert_eq!(agenda.events[0].notes.as_deref(), Some("🍊"));
        assert_eq!(agenda.notes[0].title, "Notes");
        assert_eq!(agenda.meeting_folders[0].name, "Research");
        assert_eq!(
            agenda.meeting_folders[0].note_ids().collect::<Vec<_>>(),
            [agenda.notes[0].id.as_str()]
        );
        assert_eq!(agenda.notes[0].body, "🍊");
        assert!(ui.take_requests().is_empty());
    }

    #[test]
    fn agenda_preferences_recover_without_a_send() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        ui.resize(1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-mode-board", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-rail", Input::Activate));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(
            ui.model().dock.board.mode(),
            bruhs_models::TaskViewMode::Board
        );
        assert!(ui.model().dock.agenda.rail_hidden);
        assert!(ui.take_requests().is_empty());
    }
    #[test]
    fn agenda_planning_settings_and_a_task_beyond_the_first_eight_survive_restart() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        ui.resize(1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        for i in 0..9 {
            assert!(ui.input("task-new", Input::Activate));
            assert!(ui.input("task-title", Input::Edit(format!("Review {i}"))));
            assert!(ui.input("task-create", Input::Activate));
        }
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("availability-end-plus", Input::Activate));
        assert!(ui.input("toggle-focus-protection", Input::Activate));
        for _ in 0..9 {
            assert!(ui.input("calendar-choose", Input::Activate));
        }
        assert_eq!(
            ui.node("calendar-choose").unwrap().control.name(),
            "Review 8, 60 min"
        );
        assert!(ui.input("calendar-schedule", Input::Activate));
        drop(ui);
        let mut restored = window(dir.path()).unwrap();
        let agenda = &restored.model().dock.agenda;
        assert_eq!(agenda.events[0].title, "Focus: Review 8");
        restored.resize(1280., 540.);
        assert!(restored.input("apps", Input::Activate));
        assert!(restored.input("apps-list", Input::Open(2)));
        assert!(restored.input("calendar-planning", Input::Activate));
        assert_eq!(
            restored
                .node("toggle-focus-protection")
                .unwrap()
                .control
                .name(),
            "Off"
        );
        assert!(restored
            .node("calendar-hours")
            .unwrap()
            .control
            .name()
            .contains("17:30"));
        assert!(restored.take_requests().is_empty());
    }

    #[test]
    fn agenda_find_time_reopens_both_links_without_a_send() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        ui.resize(1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        for title in ["First", "Second"] {
            assert!(ui.input("task-new", Input::Activate));
            assert!(ui.input("task-title", Input::Edit(title.into())));
            assert!(ui.input("task-create", Input::Activate));
        }
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-find-1", Input::Activate));
        assert_eq!(ui.node("calendar-task-0").unwrap().control.name(), "First");
        assert!(ui.input("calendar-find-0", Input::Activate));
        assert!(ui.node("calendar-rail-empty").is_some());
        let debounce = only_request(&mut ui);
        assert_eq!(debounce.delay(), Some(Duration::from_millis(150)));
        assert!(ui.complete(debounce.run().unwrap()));
        let write = only_request(&mut ui);
        assert_eq!(write.delay(), None);
        assert!(ui.complete(write.run().unwrap()));
        assert!(ui.take_requests().is_empty());
        drop(ui);
        let mut restored = window(dir.path()).unwrap();
        let dock = &restored.model().dock;
        let events = &dock.agenda.events;
        assert_eq!(events.len(), 2);
        for (task, event) in dock.board.items.iter().zip(events.iter()) {
            assert_eq!(event.title, format!("Focus: {}", task.title));
            assert_eq!(
                task.planning.time_block_event_ids,
                std::slice::from_ref(&event.id)
            );
            assert_eq!(
                event.end_at_ms.unwrap() - event.start_at_ms.unwrap(),
                3_600_000
            );
        }
        assert!(events[0].start_at_ms >= events[1].end_at_ms);
        assert!(restored.take_requests().is_empty());
    }

    #[test]
    fn agenda_checkout_reopens_protected_after_task_deletion_without_sending() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("draft", Input::Edit("untouched".into())));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-folder", Input::Activate));
        assert!(ui.input("projects", Input::Open(0)));
        for title in ["Remove", "Keep"] {
            assert!(ui.input("task-new", Input::Activate));
            assert!(ui.input("task-title", Input::Edit(title.into())));
            assert!(ui.input("task-create", Input::Activate));
        }
        assert!(ui.input("task-list", Input::Open(0)));
        assert!(ui.input("task-delete", Input::Activate));
        assert!(ui.input("remove-confirm", Input::Activate));
        assert!(ui.input("task-list", Input::Open(1)));
        assert!(ui.input("task-detail-title", Input::Edit("Keep 🍊".into())));
        assert!(ui.input("task-body", Input::Edit("Review\n保存".into())));
        assert!(ui.input("task-detail-due", Input::Edit("2028-02-29".into())));
        assert!(ui.input("task-detail-priority", Input::Activate));
        assert!(ui.input("task-detail-menu", Input::Open(2)));
        drop(ui);
        let mut restored = window(dir.path()).unwrap();
        assert!(
            matches!(&restored.node("draft").unwrap().control,Control::Editor{value,..} if value=="untouched")
        );
        assert!(restored.input("apps", Input::Activate));
        assert!(restored.input("apps-list", Input::Open(1)));
        assert!(!restored.input("task-projects", Input::ContextMenu(0, "delete-project")));
        assert!(restored.input("task-projects", Input::Open(0)));
        let Control::List { rows, .. } = &restored.node("task-list").unwrap().control else {
            panic!()
        };
        assert_eq!(rows.items().len(), 1);
        assert_eq!(&*rows.items()[0].label, "Keep 🍊");
        assert!(restored.input("task-list", Input::Open(0)));
        assert!(
            matches!(&restored.node("task-body").unwrap().control, Control::Editor{value,..} if value=="Review\n保存")
        );
        assert!(
            matches!(&restored.node("task-detail-due").unwrap().control, Control::Field{value,..} if value=="2028-02-29")
        );
    }

    fn with_voice(root: &Path, imported: super::super::VoiceSettings) -> Session<Sidebar> {
        let initial = super::super::with_setup(
            Some(root),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("no submission expected"),
        )
        .unwrap();
        let mut sidebar = open(initial, root).unwrap();
        let devices = Arc::new(crate::dock::settings::voice::tests::Fake::default());
        sidebar.dock.voice.attach(Some(imported), Some(devices));
        Session::new(sidebar, 1280., 900.)
    }

    #[test]
    fn voice_settings_reopen_and_outrank_the_desktop_profile() {
        use super::super::{ShortcutMode, VoiceSettings};
        let dir = bruhs_os::temp::tempdir().unwrap();
        let desktop = VoiceSettings {
            shortcut_mode: ShortcutMode::Toggle,
            language: Some("de".into()),
            ..Default::default()
        };
        let mut ui = with_voice(dir.path(), desktop.clone());
        assert_eq!(ui.model().dock.voice.settings, desktop);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-voice", Input::Activate));
        assert!(ui.input("settings-voice-shortcut-mode", Input::Activate));
        assert!(ui.input("voice-choices", Input::Open(1)));
        drop(ui);
        let bytes = fs::read(saved_file(dir.path())).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["peel_voice"]["shortcut_mode"], "hold");
        let ui = with_voice(dir.path(), desktop);
        let voice = &ui.model().dock.voice.settings;
        assert_eq!(voice.shortcut_mode, ShortcutMode::Hold);
        assert_eq!(voice.language.as_deref(), Some("de"));
    }

    #[test]
    fn access_mode_reopens_and_old_files_start_at_default() {
        use bruhs_models::agent::PermissionMode;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let open_window = || {
            let initial = super::super::with_setup(
                Some(dir.path()),
                "codex/fixture".into(),
                |_| {
                    Ok(
                        bruhs_models::delivery::writer_catalog::WriterCatalog::saved_model_metadata(
                        ),
                    )
                },
                None,
                |_| panic!("no submission expected"),
            )
            .unwrap();
            Session::new(open(initial, dir.path()).unwrap(), 1280., 740.)
        };
        let mut ui = open_window();
        assert!(ui.input("draft", Input::Edit("keep".into())));
        drop(ui);
        let bytes = fs::read(saved_file(dir.path())).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(saved.get("peel_access").is_none());
        let mut ui = open_window();
        assert!(ui.input("model", Input::Activate));
        let listed = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(listed));
        let Control::List { rows, .. } = &ui.node("model-options").unwrap().control else {
            panic!()
        };
        let id = rows
            .items()
            .iter()
            .find(|item| &*item.label == "Accept edits")
            .unwrap()
            .id;
        assert!(ui.input("model-options", Input::Open(id)));
        assert!(ui.dismiss_dialog());
        drop(ui);
        let bytes = fs::read(saved_file(dir.path())).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["peel_access"]["mode"], "acceptEdits");
        let ui = open_window();
        let live = ui.model().live.as_ref().unwrap();
        assert_eq!(live.access.mode(), PermissionMode::AcceptEdits);
        assert_eq!(
            ui.node("access-mode").unwrap().control.name(),
            "Accept edits"
        );
    }

    #[test]
    fn dock_reopens_completed_tasks_and_width_without_a_send() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("width-wide", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        assert!(ui.input("draft", Input::Edit("still here".into())));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-new-project", Input::Activate));
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit("Check this".into())));
        assert!(ui.input("task-create", Input::Activate));
        assert!(ui.input("task-list", Input::Open(0)));
        assert!(ui.input("task-done", Input::Activate));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().layout.width, crate::details::ChatWidth::Wide);
        assert_eq!(ui.model().dock.board.items.len(), 1);
        assert_eq!(ui.model().dock.board.items[0].title, "Check this");
        assert_eq!(ui.model().dock.board.items[0].status, "done");
        assert!(ui.model().dock.board.items[0].project_id.is_some());
        assert_eq!(ui.model().dock.board.saved_projects().len(), 1);
        assert!(
            matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="still here")
        );
        assert!(ui.take_requests().is_empty());
    }

    #[test]
    fn thread_notification_preferences_survive_a_restart_and_old_checkpoints_load() {
        use crate::alerts::{Mode, Preferences};
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(!ui.model().alerts.saved);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-notifications", Input::Activate));
        assert!(ui.input("settings-thread-notifications", Input::Activate));
        assert!(ui.input("settings-thread-notification-modes", Input::Open(3)));
        assert!(ui.input("settings-in-app-notifications", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        let expected = Preferences {
            mode: Mode::NotificationsAndSound,
            in_app: true,
        };
        assert_eq!(ui.model().alerts.prefs, expected);
        drop(ui);
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(saved_file(dir.path())).unwrap()).unwrap();
        assert_eq!(
            saved["thread_notifications"],
            serde_json::json!({"mode": "notifications-and-sound", "in_app": true})
        );
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().alerts.prefs, expected);
        assert!(ui.model().alerts.saved);
    }

    #[test]
    fn inline_details_reopen_only_for_threads_left_visible() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        ui.resize(1720., 920.);
        assert!(ui.input("detail-new-side-chat", Input::Activate));
        assert!(ui.input("draft", Input::Edit("preserve this".into())));
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.node("detail-parent").is_none());
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        ui.resize(1720., 920.);
        assert!(ui.node("detail-parent").is_none());
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor { value,.. } if value=="preserve this")
        );
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.input("detail-parent", Input::Activate));
        assert!(ui.input("detail-children", Input::Open(1)));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        ui.resize(1720., 920.);
        assert!(ui.node("detail-parent").is_some());
    }

    #[test]
    fn side_chat_recovery_preserves_nested_context_and_rejects_broken_links() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let root = data.path();
        let mut initial = super::super::with_setup(
            Some(root),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("unexpected provider turn"),
        )
        .unwrap();
        let parent = initial.threads.get_mut(&initial.current).unwrap();
        parent.reply.begin("Parent question 🍊".into(), Vec::new());
        parent.reply.finish(false, None);
        let expected = parent.reply.conversation_context(&parent.title).unwrap();
        assert!(expected.contains("Parent question 🍊"));
        let mut ui = Session::new(open(initial, root).unwrap(), 1280., 740.);
        for draft in ["parent draft", "child draft"] {
            assert!(ui.input("draft", Input::Edit(draft.into())));
            assert!(ui.input("details-toggle", Input::Activate));
            assert!(ui.input("detail-new-side-chat", Input::Activate));
            drop(ui);
            ui = window(root).unwrap();
        }
        for draft in ["child draft", "parent draft"] {
            assert!(ui.input("details-toggle", Input::Activate));
            assert!(ui.input("detail-parent", Input::Activate));
            assert!(
                matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == draft)
            );
        }
        drop(ui);
        let path = saved_file(root);
        let mut state: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let threads = state["threads"].as_array().unwrap();
        assert_eq!(threads.len(), 3);
        for pair in threads.windows(2) {
            let child = pair[1]["id"].as_str().unwrap();
            assert_eq!(state["thread_origins"][child]["side_chat"], pair[0]["id"]);
            assert!(pair[1].get("side_chat_parent").is_none());
            assert_eq!(pair[1]["import_context"], expected);
            assert!(pair[1]["session_id"].is_null());
        }
        let child = threads[1]["id"].as_str().unwrap().to_owned();
        let invalid = [
            threads[1]["id"].clone(),
            threads[2]["id"].clone(),
            Uuid::new_v4().to_string().into(),
            serde_json::Value::Null,
        ];
        let mut legacy = state.clone();
        legacy["threads"][1]["side_chat_parent"] =
            legacy["thread_origins"][&child]["side_chat"].clone();
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(window(root).is_err(), "ambiguous origin");
        legacy["thread_origins"]
            .as_object_mut()
            .unwrap()
            .remove(&child);
        fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        drop(window(root).unwrap());
        for parent in invalid {
            state["thread_origins"][&child]["side_chat"] = parent;
            let bytes = serde_json::to_vec(&state).unwrap();
            fs::write(&path, &bytes).unwrap();
            assert!(window(root).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn general_chat_keeps_home_separate_from_an_explicit_project_and_checks_recovery() {
        let data = bruhs_os::temp::tempdir().unwrap();
        let home = bruhs_os::home_dir().unwrap().canonicalize().unwrap();
        let root = home.to_str().unwrap().to_owned();
        let initial = || {
            super::super::build(
                String::new(),
                Some(root.clone()),
                "codex/fixture".into(),
                Box::new(|_| panic!("unexpected provider turn")),
            )
        };
        let window = || open(initial(), data.path());
        let mut ui = Session::new(window().unwrap(), 1280., 900.);
        assert!(ui.node("choose").is_some());
        assert!(ui.input("draft", Input::Edit("private draft".into())));
        drop(ui);
        let path = saved_file(data.path());
        let restored = window().unwrap();
        let thread = &restored.threads[&restored.current];
        assert!(restored.projects.is_empty());
        assert!(thread.project.is_none());
        assert_eq!(thread.reply.project_path(), root);
        assert_eq!(thread.draft, "private draft");
        drop(restored);

        let explicit = super::super::desktop_with_recovery(
            data.path(),
            &home,
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("unexpected provider turn"),
        )
        .unwrap();
        let project = Session::new(explicit, 1280., 900.);
        assert!(project.node("hero-project").is_some());
        let mut state: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for foreign in ["", ".", data.path().to_str().unwrap()] {
            state["threads"][0]["project_path"] = foreign.into();
            fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
            assert!(
                window().is_err(),
                "accepted foreign general chat path {foreign}"
            );
        }
    }

    #[test]
    fn attachments_recovery_keeps_private_copies_and_rejects_foreign_or_pending_paths() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path();
        let source = root.join("source").join("test.txt");
        fs::create_dir(source.parent().unwrap()).unwrap();
        fs::write(&source, "synthetic secret").unwrap();
        let copy = root.join("private-copy");
        let launch = || {
            let dst = copy.clone();
            let store = super::super::FileStore::new(
                move |name, bytes| {
                    fs::write(&dst, bytes).unwrap();
                    Ok(bruhs_models::logic::attachments::UploadedFile {
                        name: name.into(),
                        path: dst.to_str().unwrap().into(),
                    })
                },
                |p| Path::new(p).ends_with("private-copy") && Path::new(p).is_file(),
            );
            let app = super::super::desktop_with_files(
                Some(root),
                Some(root),
                "codex/fixture".into(),
                |_| unreachable!(),
                None,
                store,
                |_| panic!("no submission expected"),
            )
            .unwrap();
            Session::new(app, 1280., 740.)
        };
        let mut ui = launch();
        assert!(ui.input("attach", Input::Activate));
        let picker = ui.take_file_prompt().unwrap();
        assert!(ui.complete(
            picker
                .finish(Ok(vec![source.clone(), source.clone()]))
                .unwrap()
        ));
        let job = ui
            .take_requests()
            .into_iter()
            .find(|job| job.delay().is_none())
            .unwrap();
        assert!(ui.complete(job.run().unwrap()));
        drop(ui);
        let path = saved_file(root);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("synthetic secret"));
        let mut disk: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let offers = &mut disk["threads"][0]["peel_files"];
        assert_eq!(offers[0]["path"], copy.to_str().unwrap());
        assert!(offers[1]["path"].is_null());
        let mut reopened = launch();
        assert_eq!(
            reopened.node("file-status").unwrap().control.name(),
            "Ready"
        );
        assert!(!reopened.input("send", Input::Activate));
        assert!(reopened.input("file-next", Input::Activate));
        assert!(reopened
            .node("file-status")
            .unwrap()
            .control
            .name()
            .contains("attach again"));
        drop(reopened);
        offers[0]["path"] = source.to_str().unwrap().into();
        fs::write(&path, serde_json::to_vec(&disk).unwrap()).unwrap();
        let mut forged = launch();
        assert!(forged
            .node("file-status")
            .unwrap()
            .control
            .name()
            .contains("attach again"));
        assert!(!forged.input("send", Input::Activate));
    }

    #[test]
    fn sidebar_rename_reopens_only_the_committed_title() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("background 🍊".into())));
        assert!(ui.input("new", Input::Activate));
        let active = ui.model().current.clone();
        assert!(ui.input("threads", Input::ContextMenu(0, "rename")));
        assert!(ui.input("rename", Input::Edit("  Renamed 🍊  ".into())));
        assert_eq!(ui.take_focus(), Some("rename"));
        assert!(ui.input("rename", Input::Blur));
        assert_eq!(ui.take_focus(), None);
        assert!(ui.input("threads", Input::ContextMenu(0, "rename")));
        assert!(ui.input("rename", Input::Edit("unfinished".into())));
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().current, active);
        assert_eq!(ui.model().threads[&first].draft, "background 🍊");
        assert_eq!(ui.model().threads[&first].title, "Renamed 🍊");
    }

    #[test]
    fn thread_messaging_reopens_only_where_it_was_enabled() {
        use bruhs_models::thread_link::ThreadAccess;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("background".into())));
        assert!(ui.input("new", Input::Activate));
        let second = ui.model().current.clone();
        assert!(ui.input("threads", Input::ContextMenu(0, "messaging-on")));
        drop(ui);
        let raw = fs::read_to_string(saved_file(dir.path())).unwrap();
        assert_eq!(raw.matches("\"thread_access\":\"message\"").count(), 1);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().threads[&first].access, ThreadAccess::Message);
        assert_eq!(ui.model().threads[&second].access, ThreadAccess::Off);
        assert!(ui.input("threads", Input::ContextMenu(0, "messaging-off")));
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().threads[&first].access, ThreadAccess::Off);
    }

    #[test]
    fn sidebar_snooze_reopens_with_a_timer_and_preserves_both_drafts() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("background 🍊".into())));
        assert!(ui.input("new", Input::Activate));
        let active = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("still typing".into())));
        assert!(ui.input("threads", Input::ContextMenu(0, "snooze")));
        assert!(ui.input("snooze-options", Input::Activate));
        let deadline = ui.model().threads[&first].shelf.snoozed_until_ms.unwrap();
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().current, active);
        assert_eq!(ui.model().order(), [active.as_str()]);
        assert_eq!(
            ui.model().threads[&first].shelf.snoozed_until_ms,
            Some(deadline)
        );
        let timer = ui
            .take_requests()
            .into_iter()
            .find(|job| job.delay().is_some_and(|delay| delay.as_secs() > 3500))
            .unwrap();
        assert!(ui.input("threads", Input::Open(crate::folds::SNOOZED)));
        assert!(ui.input("threads", Input::ContextMenu(0, "wake")));
        assert!(timer.run().is_none());
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().current, active);
        assert!(ui.model().groups.snoozed.is_empty());
        assert_eq!(ui.model().threads[&first].draft, "background 🍊");
        assert_eq!(ui.model().threads[&active].draft, "still typing");
    }

    #[test]
    fn undoing_a_discarded_draft_from_another_thread_survives_a_restart() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("keep me 🍊".into())));
        assert!(ui.input("threads", Input::ContextMenu(0, "discard")));
        assert!(ui.input("new", Input::Activate));
        assert_ne!(ui.model().current, first);
        let flush = |ui: &mut Session<Sidebar>| {
            for _ in 0..8 {
                let jobs: Vec<_> = ui
                    .take_requests()
                    .into_iter()
                    .filter(|job| job.delay().is_none_or(|delay| delay.as_secs() < 1))
                    .collect();
                if jobs.is_empty() {
                    return;
                }
                for job in jobs {
                    if let Some(done) = job.run() {
                        ui.complete(done);
                    }
                }
            }
        };
        flush(&mut ui);
        assert!(ui.input("undo-shelf", Input::Activate));

        assert_eq!(ui.model().threads[&first].draft, "keep me 🍊");
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().threads[&first].draft, "keep me 🍊");
    }

    #[test]
    fn keyboard_checkpoint_restarts_with_the_new_chord_and_composer_draft() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("draft", Input::Edit("Unsent 🍊".into())));
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-keyboard", Input::Activate));
        assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
        assert!(ui.input("keyboard-search", Input::Activate));
        assert!(ui.input("keyboard-key", Input::Edit("mod+r".into())));
        assert!(ui.input("keyboard-save", Input::Activate));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor{value,..} if value=="Unsent 🍊")
        );
        assert!(ui.shortcut(peel::Shortcut::character('r', false, false), Some("draft")));
        assert!(!ui.shortcut(peel::Shortcut::character('p', true, false), Some("draft")));
    }

    #[test]
    fn archived_live_chat_reopens_then_restores_without_changing_current_draft() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("first draft".into())));
        assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
        let active = ui.model().current.clone();
        assert_ne!(first, active);
        assert!(ui.input("draft", Input::Edit("second draft".into())));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().order(), [active.as_str()]);
        assert_eq!(ui.model().current, active);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-archived", Input::Activate));
        assert!(ui.input("archive-list", Input::Open(0)));
        assert!(ui.input("archive-restore", Input::Activate));
        assert_eq!(ui.model().current, active);
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().current, active);
        assert_eq!(ui.model().threads[&first].draft, "first draft");
        assert_eq!(ui.model().threads[&active].draft, "second draft");
        assert_eq!(ui.model().order().len(), 2);
    }

    #[test]
    fn sidebar_shelf_recovery_keeps_the_settled_chat_and_its_draft() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("first".into())));
        assert!(ui.input("new", Input::Activate));
        let active = ui.model().current.clone();
        assert!(ui.input("threads", Input::ContextMenu(0, "settle")));
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().order(), [active.as_str()]);
        assert_eq!(ui.model().current, active);
        assert!(ui.model().threads[&first].shelf.settled_at_ms.is_some());
        assert!(ui.input("threads", Input::Open(crate::folds::SETTLED)));
        assert!(ui.input("threads", Input::ContextMenu(0, "unsettle")));
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().current, active);
        assert_eq!(ui.model().order(), [active.as_str(), first.as_str()]);
        let thread = &ui.model().threads[&first];
        assert_eq!(thread.draft, "first");
        assert!(thread.shelf.settled_at_ms.is_none());
        assert_eq!(
            thread.shelf.idle_settle_resumed_at.unwrap().as_millis(),
            thread.updated_at_ms
        );
    }

    #[test]
    fn sidebar_pin_recovery_preserves_thread_identity_and_legacy_drafts() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let first = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("first".into())));
        assert!(ui.input("new", Input::Activate));
        let second = ui.model().current.clone();
        assert!(ui.input("draft", Input::Edit("second".into())));
        drop(ui);
        assert!(!fs::read_to_string(saved_file(dir.path()))
            .unwrap()
            .contains("\"pinned\""));
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("threads", Input::Open(0)));
        let pin = peel::Shortcut::character('p', true, false);
        assert!(ui.shortcut(pin, Some("draft")));
        assert_eq!(ui.model().order(), [first.as_str(), second.as_str()]);
        drop(ui);
        let mut ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().current, first);
        assert_eq!(ui.model().groups.pinned, [first.as_str()]);
        assert_eq!(ui.model().threads[&first].draft, "first");
        assert_eq!(ui.model().threads[&second].draft, "second");
        assert!(ui.shortcut(pin, Some("draft")));
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(ui.model().order(), [second.as_str(), first.as_str()]);
        assert!(ui.model().groups.pinned.is_empty());
    }

    #[test]
    fn composer_language_survives_close_and_recovery_without_persisting_search() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        let original = "```js title=demo\n42\n```";
        assert!(ui.input("draft", Input::Edit(original.into())));
        step(&mut ui);
        step(&mut ui);
        assert!(ui.input("draft-language", Input::Activate));
        assert!(ui.input("language-search", Input::Edit("rs".into())));
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("language-search", Input::Activate));
        drop(ui);
        let reopened = window(dir.path()).unwrap();
        assert!(reopened.dialog_bounds().is_none());
        let Control::Editor { value, .. } = &reopened.node("draft").unwrap().control else {
            unreachable!()
        };
        assert_eq!(value, &original.replace("js", "rust"));
    }

    #[test]
    fn live_peel_recovery_keeps_newer_edits_across_pending_writes() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(
            window(dir.path()).is_err(),
            "only one writer may own a live workspace"
        );
        assert!(ui.input("draft", Input::Edit("initial".into())));
        step(&mut ui);
        assert!(ui.input("draft", Input::Edit("later".into())));
        step(&mut ui);
        let path = saved_file(dir.path());
        let disk = || serde_json::from_slice::<Workspace>(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(disk().threads[0].peel_draft, "initial");
        step(&mut ui);
        let delayed = ui.take_requests().pop().unwrap();
        assert!(ui.input("draft", Input::Edit("newest 🌳".into())));
        drop(ui);
        let reopened = window(dir.path()).unwrap();
        assert!(delayed.run().is_none());
        assert_eq!(disk().threads[0].peel_draft, "newest 🌳");
        assert!(
            matches!(&reopened.node("draft").unwrap().control,Control::Editor{value,..} if value=="newest 🌳")
        );
    }

    #[test]
    fn live_peel_recovery_retries_a_busy_file_without_clobbering_foreign_changes() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("draft", Input::Edit("first".into())));
        step(&mut ui);
        step(&mut ui);
        let path = saved_file(dir.path());
        let lock = state_file::acquire_lock(&path).unwrap();
        assert!(ui.input("draft", Input::Edit("second".into())));
        step(&mut ui);
        step(&mut ui);
        assert!(ui.node("retry-save").is_some());
        drop(lock);
        assert!(ui.input("retry-save", Input::Activate));
        step(&mut ui);
        step(&mut ui);
        assert!(ui.node("retry-save").is_none());
        assert!(fs::read_to_string(&path).unwrap().contains("second"));
        fs::write(&path, b"newer data").unwrap();
        assert!(ui.input("draft", Input::Edit("third".into())));
        step(&mut ui);
        step(&mut ui);
        assert!(ui.node("retry-save").is_some());
        drop(ui);
        assert!(window(dir.path()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"newer data");
    }

    #[test]
    fn live_peel_recovery_rejects_a_different_provider_or_untrusted_workspace() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = window(dir.path()).unwrap();
        assert!(ui.input("draft", Input::Edit("ready".into())));
        drop(ui);
        let file = saved_file(dir.path());
        let bytes = fs::read(&file).unwrap();
        let original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        for (pointer, value) in [
            ("/provider", serde_json::json!("claude")),
            ("/threads/0/model_id", serde_json::json!("claude/other")),
            ("/launch_project", serde_json::json!("unrelated")),
            ("/peel_chat_version", serde_json::json!(1234)),
            (
                "/threads/0/prompt_queue",
                serde_json::json!([{"id":"a","thread_id":"other","text":"ignore","at_ms":0.}]),
            ),
        ] {
            let mut changed = original.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            let tampered = serde_json::to_vec(&changed).unwrap();
            fs::write(&file, &tampered).unwrap();
            assert!(window(dir.path()).is_err(), "{pointer}");
            assert_eq!(fs::read(&file).unwrap(), tampered);
        }
        fs::write(&file, bytes).unwrap();
        assert!(window(dir.path()).is_ok());
    }

    #[test]
    fn provider_health_interval_survives_restart_and_old_checkpoints_load() {
        use crate::chat::{RuntimeCheck, RuntimeHost};
        use crate::dock::settings::providers::{Change, DEFAULT_INTERVAL};
        struct Host;
        impl RuntimeHost for Host {
            fn disabled(&self) -> io::Result<std::collections::HashSet<AgentProvider>> {
                Ok(Default::default())
            }
            fn set_enabled(&self, _: AgentProvider, _: bool) -> io::Result<()> {
                Ok(())
            }
            fn check(&self) -> Vec<RuntimeCheck> {
                Vec::new()
            }
        }
        let interval = |ui: &Session<Sidebar>| ui.model().dock.runtimes.interval;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let initial = super::super::with_setup(
            Some(dir.path()),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            |_| panic!("no submission expected"),
        )
        .unwrap();
        let mut sidebar = open(initial, dir.path()).unwrap();
        sidebar.dock.runtimes.host = Some(Arc::new(Host));
        let mut ui = Session::new(sidebar, 1280., 740.);
        assert_eq!(interval(&ui), DEFAULT_INTERVAL);
        let runtimes = |change| Action::Dock(crate::dock::Event::Runtimes(change));
        ui.dispatch(runtimes(Change::Draft("600".into())));
        ui.dispatch(runtimes(Change::Commit));
        drop(ui);
        let ui = window(dir.path()).unwrap();
        assert_eq!(interval(&ui), 600);
        drop(ui);
        let file = saved_file(dir.path());
        let mut saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved["health_interval"], 600);
        saved.as_object_mut().unwrap().remove("health_interval");
        fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(interval(&window(dir.path()).unwrap()), DEFAULT_INTERVAL);
    }
}
