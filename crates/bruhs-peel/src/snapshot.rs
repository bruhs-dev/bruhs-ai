mod choice;
mod export;
mod find;
mod fork;
mod media;
mod widget;
pub use widget::WidgetHost;
pub(crate) use widget::{Command as WidgetCommand, Widgets};
mod meta;
mod page;
mod phone_transcript;
mod render;
pub(crate) use render::{error_row, user_bubble};
mod rows;
mod thread_import;
use super::{
    appearance, icons, App, EpochMs, FoldOpen, Sidebar, SidebarFacts, TextBuffer, TextSnapshot,
};
use bruhs_models::{
    agent::{PermissionMode, Role},
    logic::{
        attachments::UploadedFile,
        text::is_legacy_agent_error_text,
        tools::{tool_kind, tool_label, tool_state, work_summary, ToolState},
        transcript::{
            desktop_tool_body_text, duration_ms, tool_title, turn_fold_label, ToolCall, Visibility,
        },
    },
};
pub(crate) use find::FindEvent;
pub(crate) use fork::ForkContext;
pub use media::MediaHost;
pub(crate) use media::{ImageAction, Loaded, Pictures};
#[cfg(test)]
pub(crate) use meta::prose;
pub(crate) use meta::MetaEvent;
use peel::{Guide, Paragraph, Rgb, TextDecoration, TextStyle};
pub(crate) use rows::RowKey;
use serde::Deserialize;
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
    fs,
    io::{self, ErrorKind},
    path::Path,
    sync::Arc,
};

#[derive(Deserialize)]
struct Workspace {
    appearance: Option<serde_json::Value>,
    diff_preferences: Option<serde_json::Value>,
    fonts: Option<serde_json::Value>,
    custom_themes: Option<serde_json::Value>,
    browser_preferences: Option<Box<serde_json::value::RawValue>>,
    #[serde(default)]
    projects: Arc<Vec<super::dock::TaskProject>>,
    #[serde(default)]
    project_list: Arc<super::dock::CheckoutList>,
    active_project: Option<super::projects::Project>,
    task_view_mode: Option<String>,
    #[serde(default)]
    calendar_rail_hidden: bool,
    #[serde(default)]
    work_items: Arc<Vec<Arc<super::dock::Task>>>,
    #[serde(default)]
    calendar_events: Arc<Vec<bruhs_ui::calendar::PersistedCalendarEvent>>,
    #[serde(default)]
    scheduling_preferences: Arc<bruhs_models::SchedulingPreferences>,
    day_plan_undo: Option<Arc<super::dock::DayPlanReceipt>>,
    #[serde(default)]
    meeting_notes: Arc<Vec<bruhs_models::MeetingNote>>,
    meeting_folders: Option<Box<serde_json::value::RawValue>>,
    #[serde(default)]
    google_events: Vec<bruhs_models::CalendarEvent>,
    chat_width: Option<super::details::ChatWidth>,
    zoom: Option<serde_json::Value>,
    terminal_drawer_height: Option<serde_json::Value>,
    health_interval: Option<u32>,
    #[serde(default)]
    thread_notifications: Option<serde_json::Value>,
    dictation_prefs: Option<serde_json::Value>,
    project_start_folder: Option<String>,
    clone_host_folders: Option<bool>,
    maintenance: Option<serde_json::Value>,
    #[serde(default)]
    hidden_inline_thread_details: std::collections::BTreeSet<String>,
    #[serde(default)]
    desktop_task_links: HashMap<String, serde_json::Value>,
    current_model: Option<String>,
    active_thread_id: Option<String>,
    permission_mode: Option<String>,
    #[serde(default)]
    favorite_models: std::collections::BTreeSet<String>,
    #[serde(default)]
    saved_prompts: Vec<bruhs_models::logic::saved_prompt::StashEntry>,
    threads: Vec<SavedThread>,
    archived_threads: Option<Vec<ArchivedThread>>,
    #[serde(default)]
    thread_origins: HashMap<String, SavedOrigin>,
    #[serde(default)]
    recent_projects: Vec<super::projects::Project>,
    #[serde(default)]
    keybindings: Vec<bruhs_models::logic::keybindings::Keybinding>,
    #[serde(default)]
    keybinding_schema: u8,
    #[serde(default)]
    tool_visibility: Visibility,
    idle_settle_days: Option<u16>,
    #[serde(default)]
    project_defaults: HashMap<String, Project>,
    #[serde(default)]
    sidebar_project_filter: Vec<String>,
    #[serde(default)]
    labs_sidebar: super::folds::Folders,
    sidebar_working_section: Option<bool>,
    sidebar_working_open: Option<bool>,
    sidebar_snoozed_open: Option<bool>,
    snooze_options: Option<Vec<bruhs_ui::snooze::Choice>>,
    sidebar_settled_open: Option<bool>,
}

#[derive(Deserialize)]
struct Project {
    artwork: Option<serde_json::Value>,
    permissions: Option<String>,
    snooze_choices: Option<Vec<bruhs_ui::snooze::Choice>>,
    idle_settle_days: Option<u16>,
    auto_pull: Option<bool>,
}

#[derive(Deserialize)]
struct SavedOrigin {
    handoff: Option<Box<str>>,
    side_chat: Option<String>,
}

#[derive(Deserialize)]
struct ArchivedThread {
    thread: SavedThread,
    archived_at: Option<EpochMs>,
    #[serde(default)]
    draft: String,
}

#[derive(Deserialize, Default)]
struct SavedThread {
    permission_mode: Option<String>,
    #[serde(default)]
    peel_draft: String,
    model_id: Option<String>,
    #[serde(default)]
    model_options: HashMap<String, Box<serde_json::value::RawValue>>,
    id: String,
    title: String,
    project_name: String,
    side_chat_parent: Option<String>,
    project_path: Option<String>,
    project_settings_root: Option<String>,
    messages: Vec<Message>,
    #[serde(default, deserialize_with = "bruhs_models::time::deserialize_legacy")]
    updated_at_ms: EpochMs,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    settled: bool,
    settled_at_ms: Option<EpochMs>,
    idle_settle_resumed_at: Option<EpochMs>,
    pin_rank: Option<i64>,
    active_rank: Option<i64>,
    snoozed_until_ms: Option<i64>,
    branch: Option<String>,
    worktree_path: Option<String>,
    #[serde(default)]
    cleanup_busy: bool,
    #[serde(default)]
    run_locked: bool,
    draft_placement: Option<serde_json::Value>,
    fork: Option<Box<serde_json::value::RawValue>>,
}

#[derive(Default, Deserialize)]
#[serde(from = "StoredMessage")]
struct Message {
    rendered: OnceCell<bruhs_ui::text::MarkdownStream>,
    card: changes::Card,
    choices: std::cell::RefCell<Vec<choice::Panel>>,
    streaming: bool,
    data: Arc<StoredMessage>,
}

impl From<StoredMessage> for Message {
    fn from(mut data: StoredMessage) -> Self {
        data.local_only |= data.blob.local_only;
        Self {
            data: Arc::new(data),
            ..Self::default()
        }
    }
}

impl std::ops::Deref for Message {
    type Target = StoredMessage;
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

#[derive(Default, Clone, serde::Serialize, Deserialize)]
pub(super) struct StoredMessage {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    local_only: bool,
    role: String,
    #[serde(default)]
    thinking: String,
    #[serde(default)]
    files: Vec<UploadedFile>,
    #[serde(default)]
    tool_calls: Vec<ToolCall>,
    duration_ms: Option<u64>,
    started_at_ms: Option<i64>,
    completed_at_ms: Option<i64>,
    pub(super) content: String,
    error: Option<String>,
    #[serde(default)]
    stopped: bool,
    #[serde(default)]
    interrupted_by_restart: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    usage: Option<bruhs_models::api::UsageInfo>,
    #[serde(default, rename = "peel", skip_serializing)]
    blob: MessageBlob,
}

#[derive(Default, Clone, Deserialize)]
struct MessageBlob {
    #[serde(default)]
    local_only: bool,
}

impl StoredMessage {
    pub(super) fn title_input(&self) -> (&str, &[UploadedFile]) {
        (&self.content, &self.files)
    }

    pub(super) fn transcript_only(mut self) -> Self {
        if self.content.trim().is_empty() {
            if !self.files.is_empty() {
                self.content = "Attachment omitted from imported history".into();
            } else if !self.tool_calls.is_empty() {
                self.content = "Tool activity omitted from imported history".into();
            }
        }
        self.local_only = true;
        self.files = Vec::new();
        self.tool_calls = Vec::new();
        self
    }
}

#[derive(Default)]
pub(super) struct History {
    pub(super) handoff: Option<Box<str>>,
    changes: OnceCell<Vec<changes::Change>>,
    actions: OnceCell<changes::Links>,
    closing_links: std::cell::Cell<Option<changes::Links>>,
    document: page::DesktopPage,
    root: Option<String>,
    branch: Option<Arc<str>>,
    place: crate::chat::Place,
    visibility: Visibility,
    expanded: bool,
    rows: HashMap<RowKey, bool>,
    has_activity: bool,
    messages: Vec<Message>,
    text: OnceCell<TextSnapshot>,
    stream: OnceCell<TextBuffer>,
    media: std::collections::BTreeMap<String, String>,
    reveals: std::cell::RefCell<std::rc::Rc<[peel::HoverReveal]>>,
    fork: Option<Arc<ForkContext>>,
    copied: Option<usize>,
    tail: std::cell::Cell<usize>,
    find: Option<Box<find::Search>>,
    starts: std::cell::RefCell<Vec<find::Placed>>,
    pictures: std::cell::RefCell<media::Gallery>,
    widget: widget::Slot,
}

pub(super) fn saved_context(
    raw: &serde_json::value::RawValue,
    title: &str,
) -> serde_json::Result<Option<String>> {
    #[derive(Deserialize)]
    struct Source {
        messages: Vec<Message>,
        fork: Option<Fork>,
    }
    #[derive(Deserialize)]
    struct Fork {
        history: Vec<bruhs_models::logic::portable::PortableMessage>,
    }
    let Source { mut messages, fork } = serde_json::from_str(raw.get())?;
    messages.retain(|m| !matches!(Role::parse_lossy(&m.role), Role::Tool));
    let history = History {
        messages,
        ..Default::default()
    };
    Ok(history.context_with_history(title, fork.as_ref().map(|f| f.history.as_slice())))
}

impl From<TextSnapshot> for History {
    fn from(value: TextSnapshot) -> Self {
        Self {
            text: OnceCell::from(value),
            ..Self::default()
        }
    }
}

impl Message {
    fn has_activity(&self, visibility: Visibility) -> bool {
        Role::parse_lossy(&self.role) == Role::Assistant
            && ((visibility != Visibility::Zen && !self.thinking.is_empty())
                || self
                    .tool_calls
                    .iter()
                    .any(|call| visibility.shows(tool_state(call, self.streaming))))
    }

    fn answer(&self, visibility: Visibility) -> &str {
        if is_legacy_agent_error_text(&self.content, self.error.as_deref()) {
            return "";
        }
        visibility.answer(
            self.streaming,
            &self.content,
            self.tool_calls.iter().filter_map(|c| c.text_offset).max(),
        )
    }
}

impl History {
    pub(super) fn checkpoint(&self) -> Vec<Arc<StoredMessage>> {
        self.messages
            .iter()
            .map(|message| {
                if message.streaming {
                    let mut saved = (*message.data).clone();
                    saved.interrupted_by_restart = true;
                    Arc::new(saved)
                } else {
                    message.data.clone()
                }
            })
            .collect()
    }

    pub(super) fn recovered(messages: Vec<Arc<StoredMessage>>, root: String) -> Self {
        let messages: Vec<_> = messages
            .into_iter()
            .map(|data| Message {
                data,
                ..Default::default()
            })
            .collect();
        Self {
            root: Some(root),
            has_activity: messages
                .iter()
                .any(|m| m.has_activity(Visibility::default())),
            messages,
            ..Default::default()
        }
    }

    pub(super) fn clear(&mut self) {
        *self = Self {
            root: self.root.take(),
            branch: self.branch.take(),
            place: std::mem::take(&mut self.place),
            ..Default::default()
        };
    }

    pub(super) fn sent_prompts(&self) -> Vec<bruhs_models::logic::recall::SentPrompt> {
        bruhs_models::logic::recall::sent_prompts(self.messages.iter().enumerate().map(
            |(index, message)| {
                (
                    index.to_string(),
                    Role::parse_lossy(&message.role) == Role::User,
                    message.content.as_str(),
                )
            },
        ))
    }

    pub(super) fn search_messages(&self) -> Vec<Arc<StoredMessage>> {
        self.messages
            .iter()
            .filter(|message| {
                !message.streaming
                    && !message.local_only
                    && message.error.is_none()
                    && matches!(message.role.as_str(), "user" | "assistant")
            })
            .map(|message| message.data.clone())
            .collect()
    }

    pub(super) fn matches_message(&self, mut matches: impl FnMut(&str) -> bool) -> bool {
        self.messages
            .iter()
            .any(|message| matches(&message.content))
    }

    pub(super) fn set_project_path(&mut self, root: Option<String>) {
        if self.root != root {
            self.root = root;
            self.changes.take();
            if self.has_activity || !self.messages.is_empty() {
                self.invalidate();
            }
        }
    }

    pub(super) fn has_messages(&self) -> bool {
        !self.messages.is_empty()
    }

    pub(super) fn answer_model<'a>(&'a self, fallback: &'a str) -> Option<&'a str> {
        if self.messages.is_empty() {
            return None;
        }
        Some(self.answer_models().next().unwrap_or(fallback))
    }

    pub(super) fn answer_models(&self) -> impl Iterator<Item = &str> {
        self.messages
            .iter()
            .rev()
            .filter(|m| Role::parse_lossy(&m.role) == Role::Assistant)
            .filter_map(|m| m.model.as_deref())
    }

    pub(super) fn thread_lines(&self) -> Vec<bruhs_models::thread_link::ThreadLine<'_>> {
        self.messages
            .iter()
            .filter(|m| !m.streaming)
            .filter_map(|m| {
                let from_user = match Role::parse_lossy(&m.role) {
                    Role::User => true,
                    Role::Assistant => false,
                    _ => return None,
                };
                Some(bruhs_models::thread_link::ThreadLine {
                    from_user,
                    text: m.content.as_str(),
                })
            })
            .collect()
    }

    pub(super) fn last_prompt(&self) -> &str {
        self.messages
            .iter()
            .rev()
            .find(|m| Role::parse_lossy(&m.role) == Role::User)
            .map_or("", |m| m.content.as_str())
    }

    pub(super) fn last_answer(&self) -> String {
        self.messages
            .last()
            .filter(|m| Role::parse_lossy(&m.role) == Role::Assistant)
            .map(|m| m.content.clone())
            .unwrap_or_default()
    }

    pub(super) fn title_turns(&self) -> Vec<crate::titles::TitleTurn> {
        self.messages
            .iter()
            .filter(|m| !m.streaming)
            .filter_map(|m| {
                let from_user = match Role::parse_lossy(&m.role) {
                    Role::User => true,
                    Role::Assistant => false,
                    _ => return None,
                };
                (!m.content.trim().is_empty() || !m.files.is_empty()).then(|| {
                    crate::titles::TitleTurn {
                        from_user,
                        text: m.content.clone(),
                        files: m.files.clone(),
                    }
                })
            })
            .collect()
    }

    pub(super) fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub(super) fn branch_label(&self) -> Option<Arc<str>> {
        self.branch.clone()
    }

    pub(super) fn project_path(&self) -> &str {
        self.root.as_deref().unwrap_or_default()
    }

    pub(super) fn settings_path(&self) -> &str {
        self.place
            .settings_root
            .as_deref()
            .unwrap_or_else(|| self.project_path())
    }

    pub(super) fn place(&self) -> &crate::chat::Place {
        &self.place
    }

    pub(super) fn place_mut(&mut self) -> &mut crate::chat::Place {
        &mut self.place
    }

    pub(super) fn place_on(&mut self, path: String, branch: Option<String>) {
        if branch.is_some() {
            let root = self.project_path().to_owned();
            self.place.settings_root.get_or_insert(root);
            self.branch = branch.map(Arc::from);
        }
        self.place.worktree = Some(path.clone());
        self.place.lock();
        self.root = Some(path);
    }

    pub(super) fn activity_label(&self) -> Option<&'static str> {
        self.has_activity.then_some(if self.expanded {
            "Collapse activity"
        } else {
            "Expand activity"
        })
    }

    pub(super) fn toggle_activity(&mut self) {
        if self.has_activity {
            self.expanded = !self.expanded;
            self.rows.clear();
            self.invalidate();
        }
    }
}

#[cfg(test)]
pub(crate) fn toggle_activity(ui: &mut peel::Session<Sidebar>) -> bool {
    let model = ui.model();
    if !model.threads[&model.current].reply.has_activity {
        return false;
    }
    ui.dispatch(super::Action::ToggleActivity);
    true
}

#[cfg(test)]
pub(crate) fn toggle_row<M: peel::App<Action = super::Action>>(
    ui: &mut peel::Session<M>,
    key: RowKey,
) -> bool {
    let Some(peel::Control::Document { actions, .. }) = ui.node("reply").map(|n| &n.control) else {
        return false;
    };
    let Some(id) = actions
        .iter()
        .find(|a| matches!(a.action, super::Action::Meta(MetaEvent::Row(row)) if row == key))
        .map(peel::TextAction::id)
    else {
        return false;
    };
    ui.input("reply", peel::Input::Open(id))
}

pub(super) use changes::CardAction;
mod changes;
mod live;
mod prediction;

/// Open only the specified copy. Local edits and new threads live in memory.
pub fn open_snapshot(path: &Path) -> io::Result<impl App> {
    open_snapshot_model(path)
}

/// Open a saved workspace with Settings → Voice backed by `devices`.
pub fn open_snapshot_with_voice(
    path: &Path,
    devices: impl crate::chat::VoiceDevices + 'static,
) -> io::Result<impl App> {
    let mut model = open_snapshot_model(path)?;
    model.dock.voice.attach(None, Some(Arc::new(devices)));
    Ok(model)
}

fn open_snapshot_model(path: &Path) -> io::Result<Sidebar> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Expected a workspace file",
        ));
    }
    decode(&fs::read(path)?, EpochMs::now())
}

/// [`open_snapshot_with_voice`] with a runtime host whose first check has
/// finished, a Workbench host for the task panel and a host behind
/// Settings, Code.
#[cfg(feature = "test-support")]
pub fn open_snapshot_with_runtimes(
    path: &Path,
    devices: impl crate::chat::VoiceDevices + 'static,
    host: impl crate::chat::RuntimeHost + 'static,
    workbench: impl crate::chat::WorkbenchHost + 'static,
    code: impl crate::chat::CodeHost + 'static,
) -> io::Result<impl App> {
    let mut model = open_snapshot_model(path)?;
    model.dock.voice.attach(None, Some(Arc::new(devices)));
    model.dock.runtimes.seed(Arc::new(host));
    model.dock.board.handoff.host = Some(Arc::new(workbench));
    model.dock.code.host = Some(Arc::new(code));
    Ok(model)
}

pub(super) fn decode(bytes: &[u8], now: EpochMs) -> io::Result<Sidebar> {
    decode_with_metadata(bytes, now).map(|(model, _)| model)
}

pub(super) struct CopyMetadata {
    pub(super) saved_threads: u64,
    pub(super) permissions: PermissionMode,
    pub(super) scoped: HashMap<String, PermissionMode>,
}

pub(super) fn decode_with_metadata(
    bytes: &[u8],
    now: EpochMs,
) -> io::Result<(Sidebar, CopyMetadata)> {
    decode_selecting(bytes, now, None)
}

pub(super) fn decode_selecting(
    bytes: &[u8],
    now: EpochMs,
    active: Option<&str>,
) -> io::Result<(Sidebar, CopyMetadata)> {
    let Workspace {
        appearance: saved_appearance,
        diff_preferences,
        fonts,
        custom_themes,
        browser_preferences,
        task_view_mode,
        projects,
        mut project_list,
        active_project,
        calendar_rail_hidden,
        work_items,
        calendar_events,
        scheduling_preferences,
        day_plan_undo,
        meeting_notes,
        meeting_folders,
        google_events,
        chat_width,
        zoom,
        terminal_drawer_height,
        thread_notifications,
        dictation_prefs,
        project_start_folder,
        clone_host_folders,
        maintenance,
        health_interval,
        hidden_inline_thread_details,
        desktop_task_links,
        current_model,
        active_thread_id,
        permission_mode,
        favorite_models,
        saved_prompts,
        mut threads,
        archived_threads,
        mut thread_origins,
        mut recent_projects,
        keybindings,
        keybinding_schema,
        tool_visibility,
        idle_settle_days,
        project_defaults,
        sidebar_project_filter,
        labs_sidebar,
        sidebar_working_section,
        sidebar_working_open,
        sidebar_snoozed_open,
        snooze_options,
        sidebar_settled_open,
    } = serde_json::from_slice(bytes)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, "Invalid desktop workspace"))?;
    let desktop = saved_appearance
        .as_ref()
        .map(appearance::Desktop::from_saved)
        .unwrap_or_default()
        .with_custom_themes(custom_themes.clone())
        .with_fonts(fonts.as_ref());
    let _appearance = desktop.enter();
    let permissions = permission_mode
        .as_deref()
        .or_else(|| {
            active_thread_id
                .as_deref()
                .and_then(|id| threads.iter().find(|t| t.id == id))
                .or_else(|| threads.first())
                .and_then(|t| t.permission_mode.as_deref())
        })
        .map(PermissionMode::parse_lossy)
        .unwrap_or_default();
    let blank = threads.is_empty() && archived_threads.is_some();
    let mut archive = Vec::new();
    for saved in archived_threads.unwrap_or_default() {
        let mut thread = saved.thread;
        thread.peel_draft = saved.draft;
        archive.push(super::archive::Entry {
            id: thread.id.clone(),
            archived_at: saved.archived_at,
        });
        threads.push(thread);
    }
    let count = threads.len();
    let selected = active
        .and_then(|id| {
            threads
                .iter()
                .take(count - archive.len())
                .position(|t| t.id == id)
        })
        .unwrap_or(0);
    if blank {
        let mut id = format!("local-{count}");
        while threads.iter().any(|t| t.id == id) {
            id.push('-');
        }
        threads.push(SavedThread {
            id,
            title: "New thread".into(),
            updated_at_ms: now,
            ..Default::default()
        });
    }
    let mut ids = HashSet::new();
    if threads.is_empty()
        || threads
            .iter()
            .any(|t| t.id.trim().is_empty() || !ids.insert(&t.id))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Expected threads with unique IDs",
        ));
    }
    let checkouts = Arc::make_mut(&mut project_list);
    let legacy = checkouts.entries.is_empty();
    let folders = active_project
        .iter()
        .chain(recent_projects.iter())
        .map(|p| (p.path.as_str(), p.name.as_str()));
    let history = threads.iter().filter(|_| legacy).filter_map(|t| {
        let path = t
            .project_settings_root
            .as_deref()
            .or(t.project_path.as_deref())?;
        Some((path, t.project_name.as_str()))
    });
    checkouts.restore(folders.chain(history))?;
    recent_projects.extend(checkouts.entries.iter().map(|e| super::projects::Project {
        name: e.name.clone(),
        path: e.path.clone(),
    }));
    let entries = threads.iter_mut().enumerate().map(|(index, t)| {
        let path = t.project_settings_root.as_ref().or(t.project_path.as_ref());
        let days = path
            .and_then(|key| project_defaults.get(key))
            .and_then(|project| project.idle_settle_days)
            .or(idle_settle_days)
            .unwrap_or(1)
            .min(365);
        let delay = (days > 0 && t.idle_settle_resumed_at != Some(t.updated_at_ms))
            .then(|| i64::from(days) * 86_400_000);
        let facts = SidebarFacts {
            id: &t.id,
            updated_at_ms: t.updated_at_ms.as_millis(),
            idle_settle_after_ms: delay,
            pinned: t.pinned,
            settled: t.settled,
            pin_rank: t.pin_rank,
            active_rank: t.active_rank,
            snoozed_until_ms: t.snoozed_until_ms,
            active: index == if blank { count } else { selected },
            working: false,
            needs_you: false,
            unread: false,
        };
        let history = History {
            root: t
                .project_path
                .take()
                .filter(|path| !path.is_empty() && !t.project_name.is_empty()),
            branch: t
                .branch
                .take()
                .filter(|branch| !branch.trim().is_empty())
                .map(Arc::from),
            place: crate::chat::Place::saved(
                t.project_settings_root.take(),
                t.worktree_path.take(),
                t.cleanup_busy,
                t.run_locked,
                t.draft_placement.take(),
            ),
            fork: t
                .fork
                .take()
                .and_then(|raw| serde_json::from_str(raw.get()).ok())
                .map(Arc::new),
            visibility: tool_visibility,
            has_activity: t.messages.iter().any(|m| m.has_activity(tool_visibility)),
            messages: std::mem::take(&mut t.messages),
            ..History::default()
        };
        (
            facts,
            std::mem::take(&mut t.project_name),
            std::mem::take(&mut t.title),
            history,
        )
    });
    let mut sidebar = Sidebar::collect_threads(
        entries,
        recent_projects,
        now,
        sidebar_working_section.unwrap_or(true),
        FoldOpen {
            working: sidebar_working_open.unwrap_or(false),
            snoozed: sidebar_snoozed_open.unwrap_or(false),
            settled: sidebar_settled_open.unwrap_or(false),
        },
    );
    sidebar.folders = labs_sidebar;
    if active.is_none() && sidebar.folders.enabled {
        if let Some(root) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|doc| bruhs_models::logic::desktop_store::Object::parse(doc).ok())
        {
            sidebar.panel.lifecycle = Some(crate::panel::lifecycle::State::restore(&root, false));
        }
    }
    sidebar.appearance = desktop;
    sidebar.layout.themes = appearance::choices::Choices::new(saved_appearance, custom_themes);
    sidebar.layout.themes.fonts = fonts;
    sidebar
        .panel
        .apply_diff_preferences(diff_preferences.as_ref());
    sidebar.dock.board.load(
        project_list,
        projects,
        work_items,
        bruhs_models::TaskViewMode::from_str(task_view_mode.as_deref().unwrap_or_default()),
    )?;
    sidebar.dock.agenda.rail_hidden = calendar_rail_hidden;
    sidebar.dock.agenda.events = calendar_events;
    sidebar.dock.agenda.preferences = scheduling_preferences;
    sidebar.dock.agenda.day_plan_undo = day_plan_undo;
    sidebar.dock.agenda.notes = meeting_notes;
    if let Some(folders) = meeting_folders {
        sidebar.dock.agenda.import_folders(&folders);
    }
    sidebar.dock.agenda.load_provider(google_events);
    sidebar.layout.width = chat_width.unwrap_or_default();
    sidebar.layout.zoom = zoom.and_then(|value| f32::deserialize(value).ok());
    sidebar
        .terminal
        .restore_height(terminal_drawer_height.and_then(|v| v.as_f64()));
    if let Some(saved) = &thread_notifications {
        sidebar.alerts.prefs = crate::alerts::Preferences::from_saved(saved);
    }
    sidebar.dock.voice.attach(
        dictation_prefs.and_then(|value| serde_json::from_value(value).ok()),
        None,
    );
    if let Some(seconds) = health_interval {
        sidebar.dock.runtimes.set_interval(seconds);
    }
    sidebar.dock.code.prefs = crate::chat::CodePreferences::from_desktop(
        project_start_folder.as_deref(),
        maintenance
            .as_ref()
            .and_then(|m| m.get("auto_pull"))
            .and_then(serde_json::Value::as_bool),
    );
    sidebar.dock.code.prefs.clone_host_folders = clone_host_folders.unwrap_or_default();
    sidebar.layout.hidden = hidden_inline_thread_details
        .into_iter()
        .filter(|id| sidebar.threads.contains_key(id))
        .collect();
    sidebar.task_threads.names = crate::task_threads::names(&desktop_task_links);
    sidebar.task_linked = desktop_task_links
        .into_keys()
        .filter(|id| sidebar.threads.contains_key(id))
        .collect();
    sidebar
        .panel
        .restore_browser(browser_preferences.as_deref());
    sidebar.snooze.environment = snooze_options;
    let scoped = project_defaults
        .iter()
        .filter_map(|(path, project)| {
            let mode = PermissionMode::parse_lossy(project.permissions.as_deref()?);
            Some((path.clone(), mode))
        })
        .collect();
    sidebar.dock.code.project_auto_pull = project_defaults
        .iter()
        .filter_map(|(path, project)| Some((path.clone(), project.auto_pull?)))
        .collect();
    for (path, prefs) in &project_defaults {
        if let Some(art) = &prefs.artwork {
            sidebar.project_marks.restore(path, art);
        }
    }
    sidebar.snooze.projects = project_defaults
        .into_iter()
        .filter_map(|(path, project)| Some((path, project.snooze_choices?)))
        .collect();
    sidebar.models.favorites = favorite_models;
    if let Some(id) = current_model.filter(|id| !id.is_empty()) {
        sidebar.models.initial = super::model_picker::Selection::new(id);
    }
    for saved in threads {
        let id = saved
            .model_id
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| sidebar.models.initial.id.clone());
        let model = super::model_picker::Selection::restored(id, &saved.model_options);
        let (handoff, side_chat) = thread_origins
            .remove(&saved.id)
            .map(|origin| (origin.handoff, origin.side_chat))
            .unwrap_or_default();
        let parent = side_chat
            .or(saved.side_chat_parent)
            .filter(|id| id != &saved.id && sidebar.threads.contains_key(id));
        let thread = sidebar
            .threads
            .get_mut(&saved.id)
            .expect("validated thread");
        thread.reply.handoff = handoff;
        thread.draft = saved.peel_draft;
        thread.model = model;
        sidebar.layout.link(thread, parent);
        thread.shelf.settled_at_ms = saved.settled_at_ms;
        thread.shelf.idle_settle_resumed_at = saved.idle_settle_resumed_at;
    }
    sidebar.prompts = super::prompts::Prompts::load(saved_prompts)?;
    let keys: HashSet<_> = sidebar_project_filter
        .into_iter()
        .filter(|key| !key.is_empty())
        .collect();
    for (index, project) in sidebar.projects.iter().enumerate() {
        if keys.contains(&project.path) {
            sidebar.scope.insert(index);
        }
    }
    if !keybindings.is_empty() {
        use bruhs_models::logic::keybindings::rules_from_saved;
        sidebar.keybindings =
            crate::dock::keyboard::Shortcuts::new(rules_from_saved(keybindings, keybinding_schema));
    }
    sidebar.load_archive(archive)?;
    sidebar.refresh_shelves();
    Ok((
        sidebar,
        CopyMetadata {
            saved_threads: count as u64,
            permissions,
            scoped,
        },
    ))
}

#[cfg(test)]
mod tests;
