mod phone_transcript;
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
use peel::{Paragraph, Rgb, TextDecoration, TextStyle};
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
    health_interval: Option<u32>,
    #[serde(default)]
    thread_notifications: Option<serde_json::Value>,
    dictation_prefs: Option<serde_json::Value>,
    project_start_folder: Option<String>,
    maintenance: Option<serde_json::Value>,
    #[serde(default)]
    hidden_inline_thread_details: std::collections::BTreeSet<String>,
    #[serde(default)]
    desktop_task_links: HashMap<String, serde::de::IgnoredAny>,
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
    sidebar_working_section: Option<bool>,
    sidebar_working_open: Option<bool>,
    sidebar_snoozed_open: Option<bool>,
    snooze_options: Option<Vec<bruhs_ui::snooze::Choice>>,
    sidebar_settled_open: Option<bool>,
}

#[derive(Deserialize)]
struct Project {
    permissions: Option<String>,
    snooze_choices: Option<Vec<bruhs_ui::snooze::Choice>>,
    idle_settle_days: Option<u16>,
    auto_pull: Option<bool>,
}

#[derive(Deserialize)]
struct SavedOrigin {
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
}

#[derive(Default, Deserialize)]
#[serde(from = "StoredMessage")]
struct Message {
    rendered: OnceCell<bruhs_ui::text::MarkdownStream>,
    card: changes::Card,
    streaming: bool,
    data: Arc<StoredMessage>,
}

impl From<StoredMessage> for Message {
    fn from(data: StoredMessage) -> Self {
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
    content: String,
    error: Option<String>,
    #[serde(default)]
    stopped: bool,
    #[serde(default)]
    interrupted_by_restart: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
}

impl StoredMessage {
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
    changes: OnceCell<Vec<changes::Change>>,
    actions: OnceCell<std::rc::Rc<[peel::TextAction<super::Action>]>>,
    document: peel::DocumentId,
    root: Option<String>,
    branch: Option<String>,
    visibility: Visibility,
    expanded: bool,
    has_activity: bool,
    messages: Vec<Message>,
    text: OnceCell<TextSnapshot>,
    stream: OnceCell<TextBuffer>,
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
            false,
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

    pub(super) fn answer_model<'a>(&'a self, fallback: &'a str) -> Option<&'a str> {
        if self.messages.is_empty() {
            return None;
        }
        Some(
            self.messages
                .iter()
                .rev()
                .filter(|m| Role::parse_lossy(&m.role) == Role::Assistant)
                .find_map(|m| m.model.as_deref())
                .unwrap_or(fallback),
        )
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

    pub(super) fn project_path(&self) -> &str {
        self.root.as_deref().unwrap_or_default()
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
            self.invalidate();
        }
    }

    fn append_activity(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<peel::TextAction<super::Action>>,
        message: &Message,
        latest: bool,
    ) {
        let prose = appearance::transcript();
        let calls: Vec<_> = message
            .tool_calls
            .iter()
            .filter_map(|call| {
                let state = tool_state(call, message.streaming);
                self.visibility.shows(state).then_some((call, state))
            })
            .collect();
        let show_errors = self.visibility != Visibility::ShowAll
            && calls.iter().any(|(_, state)| *state == ToolState::Error);
        let row = TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[3])),
            ..prose.body
        };
        let detail = TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[4])),
            size: 12,
            ..prose.body
        };
        let expanded = self.expanded;
        let toggle = |label: &str| {
            format!(
                "{label}, {} activity",
                if expanded { "collapse" } else { "expand" }
            )
        };
        let mut first = true;
        let mut line =
            |buffer: &mut TextBuffer, text: &str, style, layout, name: Option<String>| {
                if !first {
                    buffer.push_styled("\n", style);
                }
                first = false;
                buffer.set_paragraph(Some(layout));
                let start = buffer.snapshot().utf16_len();
                buffer.push_styled(text, style);
                if let Some(name) = name {
                    actions.push(peel::TextAction::new(
                        start..buffer.snapshot().utf16_len(),
                        name,
                        super::Action::ToggleActivity,
                    ));
                }
            };
        let folded =
            !latest && !show_errors && message.error.is_none() && !message.interrupted_by_restart;
        let rows = |line_height| Paragraph {
            inset: if folded {
                ACTIVITY_INSET + ACTIVITY_NEST
            } else {
                ACTIVITY_INSET
            },
            end_inset: TRANSCRIPT_PROSE_INSET,
            line_height,
            ..Paragraph::default()
        };
        let header = |label: &str| (!folded).then(|| toggle(label));
        let window = Rgb::from_hex(prose.palette.surface[0]);
        let muted = Rgb::from_hex(prose.palette.text[4]);
        let iconic = |layout: Paragraph, path: &'static str, ink: Rgb| {
            if !ICONS_DRAWN {
                return layout;
            }
            Paragraph {
                inset: layout.inset + ICON_ROOM,
                decoration: Some(TextDecoration::Icon {
                    svg: appearance::tinted_icon(path, ink),
                    size: ICON_SIZE,
                    gap: ICON_GAP,
                }),
                ..layout
            }
        };
        let body = |layout: Paragraph, extra: u16| {
            if ICONS_DRAWN {
                Paragraph {
                    inset: layout.inset + extra,
                    ..layout
                }
            } else {
                layout
            }
        };
        if folded {
            let elapsed = duration_ms(
                message.started_at_ms,
                message.completed_at_ms,
                message.duration_ms,
            );
            let label = turn_fold_label(elapsed, message.stopped);
            let chevron = appearance::overlay(
                Rgb::from_hex(prose.palette.surface[0]),
                Rgb::from_hex(prose.palette.text[4]),
                70,
            );
            let drawn = cfg!(any(target_os = "macos", target_os = "ios"));
            let shown = if drawn {
                label.clone()
            } else {
                format!("{label} {}", if expanded { "⌄" } else { "›" })
            };
            line(
                buffer,
                &shown,
                row,
                Paragraph {
                    inset: ACTIVITY_INSET,
                    line_height: ROW_HEIGHT,
                    after: FOLD_AFTER,
                    decoration: drawn.then_some(TextDecoration::Disclosure {
                        color: chevron,
                        gap: 4,
                        size: 12,
                        open: expanded,
                    }),
                    ..Paragraph::default()
                },
                Some(toggle(&label)),
            );
            if !expanded {
                return;
            }
        }
        if self.visibility != Visibility::Zen && !message.thinking.is_empty() {
            let title = if message.streaming && message.content.trim().is_empty() {
                "Thinking"
            } else {
                "Thought process"
            };
            line(
                buffer,
                title,
                row,
                iconic(rows(ROW_HEIGHT), icons::BRAIN, muted),
                header(title),
            );
            if expanded {
                line(
                    buffer,
                    &message.thinking,
                    row,
                    body(rows(20), THINKING_BODY),
                    None,
                );
            }
        }
        let grouped = calls.len() > 1;
        if grouped {
            let kinds: Vec<_> = calls
                .iter()
                .map(|(call, _)| tool_kind(&call.tool))
                .collect();
            let summary = work_summary(&kinds);
            let icon = if kinds.iter().all(|kind| *kind == kinds[0]) {
                kind_icon(kinds[0])
            } else {
                icons::HAMMER
            };
            line(
                buffer,
                &summary,
                row,
                iconic(rows(ROW_HEIGHT), icon, muted),
                header(&summary),
            );
            if !expanded && !show_errors && !message.streaming {
                return;
            }
        }
        for (call, state) in calls {
            let label = tool_label(call, state, self.root.as_deref());
            let title = tool_title(&label, state);
            let tone = TextStyle {
                foreground: Some(match state {
                    ToolState::Error => appearance::danger_text(),
                    ToolState::Interrupted => Rgb::from_hex(prose.palette.text[4]),
                    _ => Rgb::from_hex(prose.palette.text[3]),
                }),
                ..row
            };
            let member = |line_height| {
                let base = rows(line_height);
                Paragraph {
                    inset: base.inset + if grouped { GROUP_NEST } else { 0 },
                    ..base
                }
            };
            let ink = if state == ToolState::Error {
                appearance::overlay(window, appearance::fruit(0xf06b65, 0xa03138), 70)
            } else {
                muted
            };
            line(
                buffer,
                &title,
                tone,
                iconic(member(ROW_HEIGHT), kind_icon(tool_kind(&call.tool)), ink),
                header(&title),
            );
            if expanded {
                let output = desktop_tool_body_text(call);
                if !output.is_empty() {
                    line(
                        buffer,
                        &output,
                        TextStyle {
                            font: prose.code,
                            ..detail
                        },
                        body(member(18), TOOL_BODY),
                        None,
                    );
                }
            }
        }
    }

    pub(super) fn snapshot(&self, owner: Option<u64>) -> &TextSnapshot {
        self.text.get_or_init(|| {
            let mut actions = Vec::new();
            let mut changes = owner
                .filter(|_| self.visibility != Visibility::Zen)
                .map(|_| self.changes())
                .unwrap_or_default()
                .iter()
                .peekable();
            let mut buffer = TextBuffer::for_document(&self.document);
            let theme = appearance::theme();
            let prose = appearance::transcript();
            let note = TextStyle {
                foreground: theme.secondary.foreground,
                size: 12,
                ..prose.body
            };
            let column = Paragraph {
                inset: TRANSCRIPT_PROSE_INSET,
                end_inset: TRANSCRIPT_PROSE_INSET,
                line_height: 21,
                ..Paragraph::default()
            };
            let latest = self
                .messages
                .iter()
                .rposition(|m| Role::parse_lossy(&m.role) == Role::Assistant);
            let mut previous = None;
            for (index, message) in self.messages.iter().enumerate() {
                let role = Role::parse_lossy(&message.role);
                let activity = role == Role::Assistant && message.has_activity(self.visibility);
                if let Some(before) = previous {
                    buffer.push_styled("\n", prose.body);
                    buffer.set_paragraph(Some(Paragraph {
                        line_height: message_gap(before, role, activity),
                        ..Paragraph::default()
                    }));
                    buffer.push_styled("\n", prose.body);
                }
                previous = Some(role);
                let mut wrote = true;
                if role == Role::Assistant {
                    buffer.set_paragraph(Some(column));
                    for (i, file) in message.files.iter().enumerate() {
                        if i > 0 {
                            buffer.push_styled("\n", note);
                        }
                        buffer.push_styled(&file.name, note);
                    }
                    let mut started = !message.files.is_empty();
                    if activity {
                        if started {
                            buffer.push_styled("\n", prose.body);
                        }
                        self.append_activity(
                            &mut buffer,
                            &mut actions,
                            message,
                            latest == Some(index),
                        );
                        started = true;
                    }
                    let answer = message.answer(self.visibility);
                    if !answer.trim().is_empty() {
                        if started {
                            buffer.push_styled("\n", prose.body);
                        }
                        buffer.set_paragraph(Some(column));
                        if message.streaming || message.rendered.get().is_some() {
                            let rendered = message.rendered.get_or_init(|| prose.stream(answer));
                            buffer.push_snapshot(&rendered.snapshot());
                        } else {
                            prose.append(
                                &mut buffer,
                                &bruhs_ui::text::document::parse_markdown(answer),
                            );
                        }
                        started = true;
                    } else if !message.streaming
                        && !activity
                        && message.tool_calls.is_empty()
                        && self.visibility != Visibility::Zen
                        && message.error.is_none()
                        && !message.interrupted_by_restart
                    {
                        if started {
                            buffer.push_styled("\n", prose.body);
                        }
                        buffer.set_paragraph(Some(column));
                        buffer.push_styled(
                            "(empty response)",
                            TextStyle {
                                foreground: Some(Rgb::from_hex(prose.palette.text[4])),
                                ..prose.body
                            },
                        );
                        started = true;
                    }
                    wrote = started;
                } else {
                    let body = bruhs_models::logic::composer_text::without_uploaded_file_labels(
                        &message.content,
                        &message.files,
                    );
                    let (style, layout) = if role == Role::Tool {
                        tool_panel(&prose)
                    } else {
                        user_bubble(&prose)
                    };
                    buffer.set_paragraph(Some(layout));
                    buffer.push_styled(body, style);
                    let mut any = !body.is_empty();
                    for file in &message.files {
                        if any {
                            buffer.push_styled("\n", style);
                        }
                        any = true;
                        buffer.push_styled(&file.name, note);
                    }
                }
                if let Some(change) = changes.next_if(|c| c.message == index) {
                    change.append_card(
                        self,
                        owner.expect("panel available"),
                        latest == Some(index),
                        &mut buffer,
                        &mut actions,
                    );
                    wrote = true;
                }
                let status = if message.interrupted_by_restart {
                    Some("Interrupted by restart")
                } else if message.stopped {
                    Some("Stopped")
                } else {
                    None
                };
                if let Some(status) = status {
                    if wrote {
                        buffer.push_styled("\n", prose.body);
                    }
                    wrote = true;
                    buffer.set_paragraph(Some(column));
                    buffer.push_styled(
                        status,
                        TextStyle {
                            foreground: Some(Rgb::from_hex(prose.palette.text[3])),
                            ..note
                        },
                    );
                }
                if let Some(error) = message.error.as_deref() {
                    if wrote {
                        buffer.push_styled("\n", prose.body);
                    }
                    let (style, layout) = error_row(note, theme.window);
                    buffer.set_paragraph(Some(layout));
                    buffer.push_styled(error, style);
                }
            }
            let snapshot = buffer.snapshot();
            let _ = self.actions.set(actions.into());
            if self.messages.last().is_some_and(|m| m.streaming) {
                let _ = self.stream.set(buffer);
            }
            snapshot
        })
    }
}

const TRANSCRIPT_PROSE_INSET: u16 = appearance::TRANSCRIPT_PROSE_INSET;
const ACTIVITY_INSET: u16 = TRANSCRIPT_PROSE_INSET + 1;
const ACTIVITY_NEST: u16 = 9;
const GROUP_NEST: u16 = 19;
const ICONS_DRAWN: bool = cfg!(target_os = "macos");
const ICON_SIZE: u16 = 14;
const ICON_GAP: u16 = 11;
const ICON_ROOM: u16 = 28;
const THINKING_BODY: u16 = 36;
const TOOL_BODY: u16 = 26;
const ROW_HEIGHT: u16 = 24;
const FOLD_AFTER: u16 = 11;
const BUBBLE_PADDING_X: u16 = 12;
const ERROR_PADDING_X: u16 = 13;
const ERROR_PADDING_Y: u16 = 9;
const ERROR_GAP: u16 = 8;
const USER_SHARE: u8 = 15;

fn user_bubble(prose: &bruhs_ui::text::Prose) -> (TextStyle, Paragraph) {
    (
        TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[0])),
            ..prose.body
        },
        Paragraph {
            right_aligned: true,
            inset: BUBBLE_PADDING_X,
            end_inset: BUBBLE_PADDING_X,
            inset_percent: USER_SHARE,
            line_height: 20,
            decoration: Some(TextDecoration::Background {
                color: Rgb::from_hex(prose.palette.surface[2]),
                radius: 14,
                padding_x: BUBBLE_PADDING_X,
                padding_y: 8,
                border: None,
            }),
            ..Paragraph::default()
        },
    )
}

fn error_row(note: TextStyle, window: Rgb) -> (TextStyle, Paragraph) {
    (
        TextStyle {
            font: appearance::small_label().font,
            foreground: Some(appearance::fruit(0xfcc6c4, 0x742426)),
            ..note
        },
        Paragraph {
            inset: ERROR_PADDING_X,
            end_inset: ERROR_PADDING_X,
            line_height: 18,
            before: ERROR_GAP + ERROR_PADDING_Y,
            decoration: Some(TextDecoration::Background {
                color: appearance::overlay(window, appearance::fruit(0xdf3f37, 0xa92e37), 10),
                radius: 8,
                padding_x: ERROR_PADDING_X,
                padding_y: ERROR_PADDING_Y,
                border: Some(appearance::overlay(
                    window,
                    appearance::fruit(0xf06b65, 0xa03138),
                    30,
                )),
            }),
            ..Paragraph::default()
        },
    )
}

fn tool_panel(prose: &bruhs_ui::text::Prose) -> (TextStyle, Paragraph) {
    let window = Rgb::from_hex(prose.palette.surface[0]);
    let (fill, border) = prose
        .layout
        .map_or((window, None), |layout| (window, layout.code.border));
    (
        TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[2])),
            size: 12,
            ..prose.body
        },
        Paragraph {
            inset: BUBBLE_PADDING_X + 1,
            end_inset: BUBBLE_PADDING_X + 1,
            line_height: 18,
            decoration: Some(TextDecoration::Background {
                color: fill,
                radius: 8,
                padding_x: BUBBLE_PADDING_X + 1,
                padding_y: 9,
                border,
            }),
            ..Paragraph::default()
        },
    )
}

fn kind_icon(kind: bruhs_models::logic::tools::ToolKind) -> &'static str {
    use bruhs_models::logic::tools::ToolKind;
    match kind {
        ToolKind::Read => icons::EYE,
        ToolKind::Edit => icons::SQUARE_PEN,
        ToolKind::Write => icons::FILE_PLUS,
        ToolKind::Bash => icons::TERMINAL,
        ToolKind::Search => icons::SEARCH,
        ToolKind::Web => icons::GLOBE,
        ToolKind::Other => icons::WRENCH,
    }
}

fn message_gap(before: Role, after: Role, activity: bool) -> u16 {
    match (before, after) {
        (Role::User, Role::Assistant) if activity => 51,
        (Role::User, _) => 54,
        (_, Role::User) => 60,
        _ => 32,
    }
}

#[cfg(test)]
pub(crate) fn toggle_activity<M: peel::App<Action = super::Action>>(
    ui: &mut peel::Session<M>,
) -> bool {
    let Some(peel::Control::Document { actions, .. }) = ui.node("reply").map(|n| &n.control) else {
        return false;
    };
    let Some(id) = actions
        .iter()
        .find(|a| matches!(a.action, super::Action::ToggleActivity))
        .map(peel::TextAction::id)
    else {
        return false;
    };
    ui.input("reply", peel::Input::Open(id))
}

pub(super) use changes::CardAction;
mod changes;
mod live;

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
    let Workspace {
        appearance: saved_appearance,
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
        thread_notifications,
        dictation_prefs,
        project_start_folder,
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
        .with_custom_themes(custom_themes);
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
            active: index == if blank { count } else { 0 },
            working: false,
            needs_you: false,
            unread: false,
        };
        let history = History {
            root: t
                .project_path
                .take()
                .filter(|path| !path.is_empty() && !t.project_name.is_empty()),
            branch: t.branch.take().filter(|branch| !branch.trim().is_empty()),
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
    sidebar.appearance = desktop;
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
    sidebar.layout.hidden = hidden_inline_thread_details
        .into_iter()
        .filter(|id| sidebar.threads.contains_key(id))
        .collect();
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
        let parent = thread_origins
            .remove(&saved.id)
            .and_then(|origin| origin.side_chat)
            .or(saved.side_chat_parent)
            .filter(|id| id != &saved.id && sidebar.threads.contains_key(id));
        let thread = sidebar
            .threads
            .get_mut(&saved.id)
            .expect("validated thread");
        thread.draft = saved.peel_draft;
        thread.model = model;
        sidebar.layout.link(thread, parent);
        if let Some(root) = saved.project_settings_root {
            sidebar.snooze.settings_roots.insert(thread.key, root);
        }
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
mod tests {
    use super::*;
    use peel::{Control, Input, Session};
    use serde_json::json;

    fn transcript(ui: &Session<Sidebar>) -> String {
        let Control::Document { text, .. } = &ui.node("reply").expect("visible reply").control
        else {
            panic!("expected transcript")
        };
        text.text()
    }

    fn fold_open(ui: &Session<Sidebar>) -> Option<bool> {
        let Control::Document { text, .. } = &ui.node("reply").expect("visible reply").control
        else {
            panic!("expected transcript")
        };
        text.runs()
            .iter()
            .find_map(|run| match run.paragraph?.decoration? {
                TextDecoration::Disclosure { open, .. } => Some(open),
                _ => None,
            })
    }

    #[test]
    fn sidebar_loads_the_desktop_compatibility_fixture_and_restores_message_states() {
        let bytes =
            include_bytes!("../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");
        let now = EpochMs::new(1_757_000_001_600).unwrap();
        let model = decode(bytes, now).unwrap();
        assert_eq!(model.current, "thread-a");
        assert_eq!(model.groups.pinned, ["thread-a"]);
        assert_eq!(model.groups.settled, ["thread-b"]);
        assert!(model.threads.values().all(|t| t.reply.text.get().is_none()));
        let mut ui = Session::new(model, 1280., 800.);
        let original = transcript(&ui);
        assert_eq!(
            original,
            "hello\n\nWorked for 1.5s\nHi! Running a command.\n\npartial\nStopped\nProvider error"
        );
        assert_eq!(fold_open(&ui), Some(false));
        assert!(toggle_activity(&mut ui));
        assert_eq!(fold_open(&ui), Some(true));
        let expanded = transcript(&ui);
        assert!(
            expanded.contains(
                "Thought process\nThink first.\nRan ls\n$ ls\n\nCargo.toml\nHi! Running a command."
            ),
            "{expanded}"
        );
        assert!(
            expanded.starts_with("hello\n\nWorked for 1.5s\nThought process"),
            "{expanded}"
        );
        assert!(toggle_activity(&mut ui));
        assert_eq!(transcript(&ui), original);
        assert!(ui.model().threads["thread-b"].reply.text.get().is_none());
        assert!(ui.input("filter", Input::Edit("bruhs-ai".into())));
        assert_eq!(ui.model().order(), ["thread-b"]);
        assert!(ui.input("threads", Input::Open(1)));
        assert!(ui.node("reply").is_none());
        assert!(ui.input("filter", Input::Cancel));
        assert!(ui.input("threads", Input::Open(0)));
        assert_eq!(transcript(&ui), original);
    }

    #[test]
    fn sidebar_snapshot_uses_project_preferences_and_keeps_new_draft_ids_distinct() {
        let model = decode(
            &serde_json::to_vec(&json!({
                "project_defaults": {"/a": {"idle_settle_days": 0}},
                "threads": [
                    {"id":"local-2", "title":"One", "project_name":"A", "project_path":"/a",
                     "updated_at_ms":"now", "messages":[
                         {"role":"user","content":"**literal**"},
                         {"role":"assistant","content":"**café 👩🏽‍💻**"},
                         {"role":"tool","content":"output"}
                     ]},
                    {"id":"other", "title":"Two", "project_name":"B", "messages":[]}
                ]
            }))
            .unwrap(),
            EpochMs::new(172_800_000).unwrap(),
        )
        .unwrap();
        assert_eq!(model.order(), ["local-2"]);
        let mut ui = Session::new(model, 1024., 640.);
        assert_eq!(transcript(&ui), "**literal**\n\ncafé 👩🏽‍💻\n\noutput");
        assert!(ui.input("new", Input::Activate));
        assert_eq!(ui.model().current, "local-2");
        assert_eq!(ui.take_focus(), Some("command-query"));
        assert!(ui.input("command-query", Input::Activate));
        assert_ne!(ui.model().current, "local-2");
        assert_eq!(ui.model().threads["local-2"].title, "One");
    }

    #[test]
    fn panel_turn_diff_zen_hides_successful_edits_even_with_review_available() {
        let bytes = serde_json::to_vec(&json!({
            "tool_visibility":"zen",
            "threads":[{"id":"a","title":"One","project_name":"Project","project_path":"/root",
                "messages":[
                    {"role":"user","content":"Fix"},
                    {"role":"assistant","content":"Done","tool_calls":[
                        {"tool":"Edit","id":"ok","input":{"file_path":"/root/hidden","old_string":"before","new_string":"after"},"output":"ok"}
                    ]}
                ]}]
        })).unwrap();
        let mut model = decode(&bytes, EpochMs::now()).unwrap();
        model.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
        assert_eq!(model.threads["a"].reply.changes().len(), 1);
        let ui = Session::new(model, 1024., 650.);
        assert_eq!(transcript(&ui), "Fix\n\nDone");
        let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
            panic!()
        };
        assert!(actions.is_empty());
        assert!(ui.node("changed-files").is_none());
    }

    #[test]
    fn sidebar_zen_preserves_only_the_final_answer_and_failed_tools() {
        let bytes = serde_json::to_vec(&json!({
            "tool_visibility":"zen",
            "threads":[{"id":"a","title":"One","project_name":"Project","project_path":"/root",
                "messages":[
                    {"role":"user","content":"Inspect", "files":[{"name":"notes.md","path":"/ignored/private"}]},
                    {"role":"assistant","content":"前**Answer**","thinking":"hidden",
                     "tool_calls":[
                         {"tool":"Bash","id":"ok","input":{"command":"hidden"},"output":"hidden","text_offset":0},
                         {"tool":"Read","id":"fail","input":{"file_path":"/root/a"},"output":"denied","is_error":true,"text_offset":3}
                     ]},
                    {"role":"assistant","content":"Agent error: unavailable","error":"unavailable"}
                ]}]
        })).unwrap();
        let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1024., 650.);
        assert_eq!(
            transcript(&ui),
            "Inspect\nnotes.md\n\nRead a (failed)\nAnswer\n\nunavailable"
        );
        assert!(toggle_activity(&mut ui));
        assert_eq!(
            transcript(&ui),
            "Inspect\nnotes.md\n\nRead a (failed)\n/root/a\n\ndenied\nAnswer\n\nunavailable"
        );
    }

    #[test]
    fn sidebar_activity_keeps_omitted_outputs_interrupted_and_isolated_per_thread() {
        let message = json!({"role":"assistant","content":"","tool_calls":[
            {"tool":"Bash","id":"one","input":{"command":"echo hello"}}
        ]});
        let bytes = serde_json::to_vec(&json!({"threads":[
            {"id":"a","title":"One","project_name":"","messages":[message]},
            {"id":"b","title":"Two","project_name":"","messages":[message]}
        ]}))
        .unwrap();
        let mut ui = Session::new(
            decode(&bytes, EpochMs::new(0).unwrap()).unwrap(),
            1024.,
            650.,
        );
        let collapsed = "Ran echo (interrupted)";
        assert_eq!(transcript(&ui), collapsed);
        assert!(toggle_activity(&mut ui));
        assert!(transcript(&ui).ends_with("$ echo hello"));
        assert!(ui.input("threads", Input::Open(1)));
        assert_eq!(transcript(&ui), collapsed);
        assert!(ui.input("threads", Input::Open(0)));
        assert!(transcript(&ui).ends_with("$ echo hello"));
    }

    #[test]
    fn sidebar_snapshot_fails_cleanly_on_ambiguous_or_damaged_input() {
        let row = json!({"id":"a","title":"One","project_name":"","messages":[]});
        for bytes in [
            vec![0xff],
            b"{}".to_vec(),
            b"{\"threads\":[]}".to_vec(),
            serde_json::to_vec(&json!({"threads":[row,row]})).unwrap(),
        ] {
            assert!(
                matches!(decode(&bytes, EpochMs::now()), Err(e) if e.kind() == ErrorKind::InvalidData)
            );
        }
    }
}
