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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terminal_drawer_height: Option<u16>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    diff_viewed: Arc<bruhs_models::logic::review::ViewedBook>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    diff_collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    editor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thread_folder_opener: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_actions: Option<Arc<crate::panel::scripts::Book>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thread_preferred_scripts: Option<Arc<BTreeMap<String, String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat_width: Option<crate::details::ChatWidth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zoom: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fonts: Option<crate::appearance::Wrapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    browser_preferences: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    theme_edits: std::collections::BTreeMap<String, serde_json::Value>,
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
    #[serde(skip)]
    store: Option<store::Extras>,
    #[serde(
        default,
        deserialize_with = "super::quota::decode_recoveries",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    quota_recoveries: BTreeMap<String, super::quota::Recovery>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    import_key: Option<Arc<str>>,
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
    #[serde(
        default,
        skip_serializing_if = "bruhs_models::agent_extensions::KiroChoices::is_empty"
    )]
    kiro_choices: bruhs_models::agent_extensions::KiroChoices,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access: Option<crate::model_picker::Access>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instructions_stamp: Option<String>,
    fork: Option<Arc<crate::snapshot::ForkContext>>,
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
                let (session_id, session_provider) = state
                    .and_then(|c| c.session.clone().zip(c.session_provider))
                    .unzip();
                if let Some(parent) = &t.parent {
                    thread_origins.insert(id.clone(), Origin::SideChat(parent.clone()));
                }
                Chat {
                    id: id.clone(),
                    desktop_history: state.is_some_and(|c| c.desktop_history),
                    side_chat_parent: None,
                    import_context: state.and_then(|c| c.inherited.clone()),
                    import_key: state.and_then(|c| c.import_key.clone()),
                    title: t.title.clone(),
                    updated_at_ms: t.updated_at_ms,
                    pinned: t.shelf.pinned,
                    settled: t.shelf.settled,
                    settled_at_ms: t.shelf.settled_at_ms,
                    snoozed_until_ms: t.shelf.snoozed_until_ms,
                    idle_settle_resumed_at: t.shelf.idle_settle_resumed_at,
                    project_name: sidebar.project_name(t).to_owned(),
                    project_path: t
                        .reply
                        .place()
                        .unverified_scratch
                        .clone()
                        .unwrap_or_else(|| t.reply.project_path().to_owned()),
                    model_id: t.model.id.clone(),
                    model_options: t.model.options.clone(),
                    kiro_choices: t.model.kiro.clone(),
                    peel_model: t.model.metadata.clone(),
                    messages: t.reply.checkpoint(),
                    session_provider,
                    session_id,
                    fresh_session: state.is_some_and(|c| c.import_history),
                    prompt_queue: state.map(|c| c.queue.for_thread(id)).unwrap_or_default(),
                    peel_draft: t.draft.clone(),
                    peel_chips: t.chips.clone(),
                    peel_files: t.files.save(),
                    peel_edit: state.and_then(Conversation::saved_edit),
                    thread_access: (t.access != bruhs_models::thread_link::ThreadAccess::Off)
                        .then_some(t.access),
                    access: t.access_override,
                    role: state.and_then(|c| c.role.id.clone()),
                    instructions_stamp: state.and_then(|c| c.role.session_stamp.clone()),
                    fork: t.reply.fork().cloned(),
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
            terminal_drawer_height: sidebar.terminal.preferred_height(),
            diff_viewed: sidebar.panel.viewed.clone(),
            diff_collapsed: sidebar.panel.collapsed,
            editor_id: sidebar.panel.editor_id.clone(),
            thread_folder_opener: sidebar.panel.folder_opener.clone(),
            project_actions: sidebar.panel.scripts.book.clone(),
            thread_preferred_scripts: sidebar.panel.scripts.preferred.clone(),
            peel_shortcuts: sidebar.keybindings.saved(),
            peel_voice: sidebar.dock.voice.saved(),
            peel_code: sidebar.dock.code.saved_preferences(),
            peel_access: live.access,
            fonts: sidebar.layout.wrapping,
            browser_preferences: sidebar.panel.browser_edits().cloned(),
            theme_edits: sidebar.layout.themes.edits.clone(),
            zoom: sidebar.layout.zoom,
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
            store: disk.live_store.then(|| store::Extras::capture(sidebar)),
            quota_recoveries: live.saved_quota(sidebar),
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
                    && ((t.side_chat_parent.is_none() && t.import_key.is_none())
                        || t.session_id.is_some()))
                || t.model_id.parse::<ModelId>().is_err()
                || t.session_provider.is_some() != t.session_id.is_some()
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
        sidebar.layout.zoom = self.zoom;
        sidebar.layout.wrapping = self.fonts;
        sidebar.layout.themes.edits = self.theme_edits;
        if let Some(prefs) = self.browser_preferences {
            sidebar.panel.restore_browser_edits(prefs);
        }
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
        sidebar.panel.editor_id = self.editor_id.or_else(|| self.thread_folder_opener.clone());
        sidebar.panel.folder_opener = self.thread_folder_opener;
        sidebar
            .panel
            .scripts
            .restore(self.project_actions, self.thread_preferred_scripts);
        sidebar
            .terminal
            .restore_height(self.terminal_drawer_height.map(f64::from));
        sidebar.panel.preferred_width = self.right_panel_width.filter(|width| {
            width.is_finite() && *width >= bruhs_models::logic::layout::RIGHT_PANEL_MIN_WIDTH
        });
        sidebar.prompts = Prompts::load(self.saved_prompts)?;
        sidebar.models.favorites = self.favorite_models;
        sidebar.compact_detail = true;
        sidebar.layout.hidden = self.hidden_inline_thread_details;
        sidebar.task_linked = self.task_linked;
        let mut quota = std::mem::take(&mut self.quota_recoveries);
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
            thread.access_override = t.access.map(crate::model_picker::Access::sanitized);
            thread.files = super::Attachments::restore(t.peel_files, live.store.as_ref());
            thread.model = Selection::new(t.model_id);
            thread.model.options = t.model_options;
            thread.model.kiro = t.kiro_choices;
            thread.model.metadata = t.peel_model;
            thread.reply.set_fork(t.fork);
            let mut state = Conversation {
                session: t.session_id,
                session_provider: t.session_provider,
                import_history: t.fresh_session,
                desktop_history: t.desktop_history,
                inherited: t.import_context,
                import_key: t.import_key,
                held: !t.prompt_queue.is_empty(),
                queue: PromptQueue::from_items(t.prompt_queue),
                role: super::roles::Assigned::restored(t.role, t.instructions_stamp),
                ..Default::default()
            };
            state.restore_quota(quota.remove(&t.id), thread, live.access_for(thread).mode());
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
    disk: Arc<Mutex<Disk>>,
    dirty: bool,
    phase: Phase,
    generation: u64,
    live_store: bool,
    read_only: Option<&'static str>,
}

enum Disk {
    Checkpoint(File),
    Store(Box<store::Writer>),
}

impl Disk {
    fn write(&mut self, generation: u64, state: Workspace) -> io::Result<()> {
        match self {
            Self::Checkpoint(file) => file.write(generation, state),
            Self::Store(writer) => writer.write(generation, state),
        }
    }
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
mod store;

pub(super) use store::open as open_store;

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
        disk: Arc::new(Mutex::new(Disk::Checkpoint(File {
            path,
            version,
            written: 0,
            _lease: lease,
        }))),
        dirty: false,
        phase: Phase::Idle,
        generation: 0,
        live_store: false,
        read_only: None,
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
    pub(super) fn saved(&self) -> u64 {
        self.generation
    }

    pub(super) fn phone_directory(&self) -> Option<PathBuf> {
        if self.read_only.is_some() {
            return None;
        }
        match &*self.disk.lock().ok()? {
            Disk::Checkpoint(file) => Some(file.path.with_extension("connect")),
            Disk::Store(writer) => Some(writer.phone_directory()),
        }
    }

    fn schedule(&mut self, cx: &mut Context<Action>, stream: bool) {
        if self.read_only.is_some()
            || (self.phase != Phase::Idle && !(self.phase == Phase::Streaming && !stream))
        {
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
            Action::Open(key) if crate::folds::folder_key(*key) => return,
            Action::Navigate(event) if event.browsing(self.menu.as_ref()) => return,
            Action::Received { event, .. } => matches!(
                event.as_ref(),
                super::Event::Thinking(_) | super::Event::Text(_) | super::Event::Usage(_)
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
            | Action::Context(
                super::context_meter::Event::Toggle
                | super::context_meter::Event::Close
                | super::context_meter::Event::KeepFull,
            )
            | Action::RetrySave
            | Action::Setup(_)
            | Action::Dictate(_)
            | Action::StartRename(_)
            | Action::EditTitle(_)
            | Action::CommitTitle { .. }
            | Action::CancelRename
            | Action::RenameTitle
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
            | Action::Quota(_)
            | Action::Placement(
                super::placement::Event::Menu
                | super::placement::Event::Dismiss
                | super::placement::Event::Repo(..)
                | super::placement::Event::Cleanup(super::placement::cleanup::Event::Poll),
            )
            | Action::DismissNotice(_)
            | Action::Back => return,
            _ => false,
        };
        self.schedule_checkpoint(cx, stream);
    }

    pub(crate) fn schedule_checkpoint(&mut self, cx: &mut Context<Action>, stream: bool) {
        if let Some(recovery) = self
            .live
            .as_mut()
            .and_then(|l| l.recovery.as_mut())
            .filter(|r| r.read_only.is_none())
        {
            recovery.dirty = true;
            recovery.schedule(cx, stream);
        }
    }

    pub(crate) fn checkpoint(&mut self, cx: &mut Context<Action>) {
        let Some(live) = &self.live else { return };
        let Some(store) = &live.recovery else { return };
        if store.read_only.is_some() {
            return;
        }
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
        let written = result.is_ok() && store.phase == Phase::Writing;
        store.phase = Phase::Idle;
        if let Err(e) = result {
            eprintln!("Could not save chat: {e}");
            store.phase = Phase::Failed;
            store.dirty = true;
        }
        if store.dirty {
            store.schedule(cx, false)
        }
        #[cfg(target_os = "macos")]
        if store.live_store {
            let generation = store.generation;
            self.browser_checkpoint(generation, written, cx);
        }
        if written {
            self.dispatch_saved_quota(cx);
            self.dispatch_scratch_cleanup(cx);
        }
    }
}

impl Live {
    pub(crate) fn saving(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|store| store.phase == Phase::Writing || store.dirty)
    }
    pub(super) fn storage_warning(&self) -> Option<&'static str> {
        match &self.recovery {
            Some(Recovery {
                read_only: Some(reason),
                ..
            }) => Some(reason),
            Some(_) => None,
            None => Some("In memory"),
        }
    }
    pub(crate) fn saved(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|s| !s.dirty && !matches!(s.phase, Phase::Writing | Phase::Failed))
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn writable_store_generation(&self) -> Option<u64> {
        self.recovery
            .as_ref()
            .filter(|s| s.live_store && s.read_only.is_none())
            .map(|s| s.generation)
    }

    pub(crate) fn any_running(&self) -> bool {
        self.conversations.values().any(|c| c.running.is_some())
    }

    pub(crate) fn has_saved_projects(&self) -> bool {
        self.recovery.as_ref().is_some_and(|store| store.live_store)
    }

    pub(crate) fn read_only_store(&self) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|s| s.read_only.is_some())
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
        if store.read_only.is_some() || (!store.dirty && store.phase != Phase::Writing) {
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
mod tests;
