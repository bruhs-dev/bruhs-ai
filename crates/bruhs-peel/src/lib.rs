//! Desktop views with explicit offline and provider-backed entry points. Snapshot loading requires an explicit path.
pub mod chat;
pub mod meeting_actions;
mod speakers;
pub use speakers::{SpeakerChange, SpeakerHost, SpeakerReview};
pub mod panel;
pub mod phone;
#[cfg(feature = "test-support")]
pub mod preview;
mod prompts;
mod snapshot;
pub mod terminal;
mod workspace_components;
mod workspace_copy;
mod workspace_parts;
mod workspace_views;
pub use dock::library::{KnowledgeStorage, PeopleHost, PersonChange};
#[cfg(feature = "test-support")]
pub use snapshot::open_snapshot_with_runtimes;
pub use snapshot::{open_snapshot, open_snapshot_with_voice};
pub use snapshot::{MediaHost, WidgetHost};
#[cfg(feature = "test-support")]
pub use workspace_copy::open_planning_fixture;
pub use workspace_copy::open_workspace_copy;
mod alerts;
mod app;
mod appearance;
#[cfg(feature = "test-support")]
pub use appearance::fixture::reference_controls;
mod archive;
pub mod companion;
mod details;
mod dock;
mod usage_plot;
pub use dock::automations::AutomationHost;
#[cfg(target_os = "macos")]
pub use dock::automations::{ComputerFeed, FeedConnector, ScreenUpdate};
pub use dock::move_in::MoveInHost;
pub use dock::recording::{MeetingRecorder, RecordingError};
pub use dock::settings::backup::{BackupHost, BackupReply, BackupRequest};
pub use dock::settings::environments::EnvironmentHost;
pub use dock::settings::vault::sources as secret_sources;
pub use dock::settings::vault::{
    AccountHost, VaultHost, VaultOperation, VaultProblem, VaultReply, VaultRequest,
};
mod folds;
mod messaging;
mod model_picker;
mod month_picker;
mod navigation;
mod projects;
mod shelf;
mod snooze;
mod task_threads;
mod thread_list;
mod titles;
mod trust;
use bruhs_models::logic::keybindings::{self, KeyContext};
use bruhs_models::logic::sidebar::{
    group_threads, step_thread_index, thread_matches, FoldOpen, SidebarFacts, SidebarGroups,
};
use bruhs_models::{
    time::{format_relative_ms, RelativeTimeStyle},
    EpochMs,
};
use bruhs_ui::{icons, text::document::parse_markdown, tokens};
use peel::*;
use std::collections::HashMap;

const TRANSCRIPT_SIDE_PADDING: u16 = 11;
const TRANSCRIPT_TOP_PADDING: u16 = if cfg!(target_os = "macos") { 13 } else { 11 };
const MODEL_LINE_MAX: u16 = 138;
const SETTLE_WIDTH: u16 = 76;

const NOW: i64 = 4_000_000_000_000;

enum ThreadStart {
    Fork,
    Scratch { id: String, path: String },
    New,
    SideChat(String),
    Placeholder,
}

struct Thread {
    key: u64,
    parent: Option<String>,
    title: String,
    project: Option<usize>,
    shelf: shelf::Shelf,
    updated_at_ms: i64,
    draft: String,
    files: chat::Attachments,
    chips: Vec<bruhs_models::logic::context_chip::ContextChip>,
    reply: snapshot::History,
    model: model_picker::Selection,
    access: bruhs_models::thread_link::ThreadAccess,
    access_override: Option<model_picker::Access>,
}

struct Sidebar {
    #[cfg(feature = "live-components")]
    preview_components: Option<Box<[workspace_parts::Components; 4]>>,
    title_inset: u16,
    alerts: alerts::State,
    appearance: appearance::Desktop,
    dock: Box<dock::Dock>,
    terminal: terminal::Drawer,
    panel: panel::Panel,
    live: Option<chat::Live>,
    models: model_picker::Models,
    languages: chat::languages::State,
    mentions: chat::mentions::State,
    slash: chat::slash::State,
    prompts: prompts::Prompts,
    workspace_copy: Option<workspace_copy::CopyWriter>,
    projects: Vec<projects::Project>,
    project_marks: projects::art::Marks,
    picker: Option<projects::Picker>,
    scope: std::collections::BTreeSet<usize>,
    menu: Option<navigation::Menu>,
    area_focus: navigation::AreaFocus,
    details: Option<details::Card>,
    layout: details::Layout,
    task_linked: std::collections::BTreeSet<String>,
    unread: std::collections::HashSet<String>,
    task_threads: task_threads::TaskThreads,
    resources: details::Activity,
    keybindings: dock::keyboard::Shortcuts,
    now: EpochMs,
    archive: archive::Archive,
    ids: Vec<String>,
    threads: HashMap<String, Thread>,
    groups: SidebarGroups,
    working_section: bool,
    undo_shelf: Option<shelf::UndoShelf>,
    titles: titles::Titles,
    trust: trust::Trust,
    thread_waits: messaging::Waits,
    snooze: snooze::State,
    rename: Option<(u64, String)>,
    rename_in_header: bool,
    folds: FoldOpen,
    folders: folds::Folders,
    query: String,
    rows: Rows,
    unfiltered: Option<Rows>,
    current: String,
    visible: bool,
    compact_detail: bool,
}

#[derive(Clone)]
enum Action {
    #[cfg(feature = "test-support")]
    Preview(preview::Event),
    #[cfg(all(feature = "live-components", debug_assertions))]
    ComponentUpdate(Option<String>),
    Phone(phone::Command),
    Alert(alerts::Event),
    Dock(dock::Event),
    Terminal(terminal::Event),
    Panel(panel::Event),
    Checkpoint,
    CheckSaved(Result<(), String>),
    RetrySave,
    Language(chat::languages::Event),
    Mention(chat::mentions::Event),
    Hint(chat::composer::hints::Event),
    Slash(chat::slash::Event),
    Submit,
    Composer(chat::ComposerCommand),
    Files(chat::FileEvent),
    Dictate(chat::DictationCommand),
    Setup(chat::SetupEvent),
    Permission(chat::PermissionCommand),
    Secret(chat::SecretCommand),
    Model(model_picker::Event),
    Navigate(navigation::Event),
    Details(details::Event),
    Queue(chat::QueueCommand),
    RetryTurn(u64),
    WorkingTick,
    Received {
        key: u64,
        generation: u64,
        event: Box<chat::Event>,
    },
    Prompt(prompts::Command),
    CopySaved(u64, Result<(), String>),
    RetryCopy,
    Projects,
    Folder(projects::Event),
    HeroProjects(u64),
    HeroChoice(u64),
    HeroClear(u64),
    FilterProjects(String),
    CloseProjects,
    SetProject(Option<u64>),
    NewThread {
        inherit_project: bool,
    },
    Search(String),
    Clear,
    Open(u64),
    Snooze(snooze::Event),
    Prediction(Box<chat::prediction::Change>),
    Draft(String),
    Step(isize),
    ToggleSidebar,
    StartRename(u64),
    EditTitle(String),
    CommitTitle {
        restore_focus: bool,
    },
    CancelRename,
    RenameTitle,
    Archive(archive::Event),
    Shelf(u64, shelf::Change),
    MoveThread(thread_list::moves::Drop),
    DiscardDraft(u64),
    Title(titles::Event),
    TaskThread(task_threads::Event),
    Trust(trust::Event),
    Quota(chat::QuotaEvent),
    Placement(chat::placement::Event),
    DismissNotice(u64),
    Messaging(u64),
    UndoShelf,
    ExpireShelf,
    ToggleActivity,
    Meta(snapshot::MetaEvent),
    Find(snapshot::FindEvent),
    Widget(snapshot::WidgetCommand),
    Image(snapshot::ImageAction),
    Pictures(snapshot::Loaded),
    Context(chat::context_meter::Event),
    Export(chat::export::Event),
    Back,
}

fn framed_sidebar(contents: View<Action>) -> View<Action> {
    let fill = appearance::sidebar();
    let border = appearance::pane_border(fill);
    row([contents.padding(8), spacer().width(1).background(border)])
        .gap(0)
        .background(fill)
        .width(tokens::SIDEBAR_WIDTH)
}

fn markdown_edit(
    source: &str,
    selection: std::ops::Range<usize>,
    command: edit::Command,
) -> Option<edit::TextEdit> {
    structural_edit(source, selection, command, true)
}

fn chat_newline(
    source: &str,
    selection: std::ops::Range<usize>,
    command: edit::Command,
) -> Option<edit::TextEdit> {
    markdown_edit(source, selection.clone(), command).or_else(|| {
        (command == edit::Command::Enter).then(|| {
            let caret = selection.start + 1;
            edit::TextEdit::insert(selection, "\n".into(), caret)
        })
    })
}

fn chat_edit(
    source: &str,
    selection: std::ops::Range<usize>,
    command: edit::Command,
) -> Option<edit::TextEdit> {
    structural_edit(source, selection, command, false)
}

fn structural_edit(
    source: &str,
    selection: std::ops::Range<usize>,
    command: edit::Command,
    newline: bool,
) -> Option<edit::TextEdit> {
    use bruhs_models::logic::composer_text::ComposerKey;
    use bruhs_ui::input::markdown::Projection;
    let key = match command {
        edit::Command::Enter => ComposerKey::Enter,
        edit::Command::ShiftEnter => ComposerKey::ShiftEnter,
        edit::Command::Tab => ComposerKey::Tab,
        edit::Command::ShiftTab => ComposerKey::ShiftTab,
        edit::Command::Click(at) => {
            return bruhs_ui::input::markdown::click_task(source, at, selection)
        }
    };
    Projection::new(source, Some(selection.clone()))
        .structural_edit(source, selection, key, newline)
}

impl Sidebar {
    fn binding_context(&self, focus: Option<Key>, editable_focus: bool) -> KeyContext {
        KeyContext {
            calendar_page_open: self.calendar_keys_live(),
            usage_page_open: self.dock.usage_keys_live(),
            is_desktop: true,
            terminal_open: self.terminal.open || self.dock.page == dock::Page::Terminal,
            terminal_focus: focus == Some("terminal"),
            preview_open: self.panel.preview_open(),
            preview_focus: self.panel.preview_open()
                && matches!(focus, Some("preview-page" | "preview-url")),
            model_picker_open: self.models.is_open(),
            editable_focus,
            composer_focus: focus == Some("draft"),
            composer_draft: !self.threads[&self.current].draft.trim().is_empty(),
            turn_running: self
                .live
                .as_ref()
                .is_some_and(|l| l.working(self.threads[&self.current].key)),
            ..KeyContext::default()
        }
    }
}

const NOTICE_HEIGHT: u16 = 66;
const NOTICE_ICON: u16 = 28;

fn notice_card(
    icon: &'static str,
    title: View<Action>,
    detail: Option<&'static str>,
) -> View<Action> {
    let theme = appearance::theme();
    let prose = appearance::prose();
    let surface = appearance::overlay(theme.window, Rgb::from_hex(prose.palette.surface[2]), 75);
    let muted = Rgb::from_hex(prose.palette.text[3]);
    let mark = label("notice-icon", "")
        .control_style(ControlStyle {
            svg: Some(appearance::icon(icon, "").bytes),
            svg_size: Some(16),
            text: peel::TextStyle {
                foreground: Some(muted),
                ..theme.secondary
            },
            centered: true,
            ..Default::default()
        })
        .width(NOTICE_ICON)
        .height(NOTICE_ICON)
        .background(appearance::overlay(surface, muted, 12))
        .corner_radius(8);
    let title = title.height(20);
    let mut lines = vec![title];
    if let Some(detail) = detail {
        lines.push(
            label("notice-detail", detail)
                .height(18)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(muted),
                        ..theme.secondary
                    },
                    ..Default::default()
                }),
        );
    }
    let text_height = if detail.is_some() { 40 } else { 20 };
    let inner = NOTICE_HEIGHT - 2;
    let content = row([
        column([spacer().height((inner - NOTICE_ICON) / 2), mark])
            .gap(0)
            .width(NOTICE_ICON),
        column([
            spacer().height((inner - text_height) / 2),
            column(lines).gap(2),
        ])
        .gap(0),
    ])
    .gap(12)
    .padding_xy(16, 0)
    .background(surface)
    .corner_radius(13);
    column([content])
        .gap(0)
        .padding(1)
        .height(NOTICE_HEIGHT)
        .background(appearance::overlay(surface, Rgb(255, 255, 255), 10))
        .corner_radius(14)
}

impl Sidebar {
    fn apply_action(&mut self, action: Action, cx: &mut Context<Action>) {
        if self.dock.library.inline_locked()
            && matches!(
                action,
                Action::Back
                    | Action::Open(_)
                    | Action::Step(_)
                    | Action::NewThread { .. }
                    | Action::Alert(alerts::Event::Banner(_) | alerts::Event::Open(_))
                    | Action::Navigate(navigation::Event::Open(..) | navigation::Event::Pick(..))
            )
        {
            cx.announce("Save or discard your changes first.");
            return;
        }
        if self.rename.is_some()
            && matches!(
                action,
                Action::ToggleSidebar
                    | Action::Dock(
                        dock::Event::Apps | dock::Event::Usage(_) | dock::Event::Settings(_)
                    )
                    | Action::Open(_)
                    | Action::Alert(alerts::Event::Banner(_))
                    | Action::Details(details::Event::Open)
                    | Action::NewThread { .. }
                    | Action::Search(_)
                    | Action::Navigate(navigation::Event::Open(..))
                    | Action::Archive(archive::Event::Store(_))
                    | Action::Shelf(..)
                    | Action::MoveThread(_)
            )
        {
            self.save_rename(false, cx);
        }
        self.record_change(&action, cx);
        match action {
            #[cfg(feature = "test-support")]
            Action::Preview(_) => unreachable!("handled by preview"),
            #[cfg(all(feature = "live-components", debug_assertions))]
            Action::ComponentUpdate(_) => unreachable!("handled before workspace actions"),
            Action::Phone(command) => return self.control_phone(command, cx),
            Action::Alert(event) => return self.alert_event(event, cx),
            Action::Dock(event) => return self.workspace_action(event, cx),
            Action::Terminal(event) => return self.terminal_event(event, cx),
            Action::Panel(event) => return self.panel_event(event, cx),
            Action::Checkpoint => return self.checkpoint(cx),
            Action::CheckSaved(result) => return self.saved_chat(result, cx),
            Action::RetrySave => return self.saved_chat(Ok(()), cx),
            Action::Files(event) => return self.file_event(event, cx),
            Action::Dictate(cmd) => return self.dictate(cmd, cx),
            Action::Language(event) => return self.language_event(event, cx),
            Action::Mention(event) => return self.mention_event(event, cx),
            Action::Hint(event) => return self.hint_event(event, cx),
            Action::Slash(event) => return self.slash_event(event, cx),
            Action::Submit => return self.submit(cx),
            Action::Composer(command) => return self.composer_command(command, cx),
            Action::Permission(command) => return self.permission_command(command, cx),
            Action::Secret(command) => return self.secret_command(command, cx),
            Action::Setup(event) => return self.setup_event(event, cx),
            Action::Navigate(event) => return self.navigate(event, cx),
            Action::Details(event) => return self.details_event(event, cx),
            Action::Queue(command) => return self.queue_command(command, cx),
            Action::RetryTurn(key) => return self.retry_turn(key, cx),
            Action::WorkingTick => return self.working_tick(cx),
            Action::Received {
                key,
                generation,
                event,
            } => return self.receive(key, generation, *event, cx),
            Action::Prompt(command) => return self.prompt(command, cx),
            Action::CopySaved(generation, result) => {
                if let Some(writer) = &mut self.workspace_copy {
                    writer.complete(generation, result, cx);
                }
                return;
            }
            Action::RetryCopy => {
                if let Some(writer) = &mut self.workspace_copy {
                    writer.retry(cx);
                }
                return;
            }
            Action::Model(event) => return self.model_event(event, cx),
            Action::Folder(event) => return self.folder(event, cx),
            Action::Projects => {
                if (cfg!(target_os = "macos")
                    && self.dock.page == dock::Page::Knowledge
                    && !self.knowledge_picker_available())
                    || (!self.uses_workspace_picker() && !self.can_choose_project())
                {
                    return;
                }
                cx.cancel(projects::READ);
                self.prompts.close();
                self.picker = Some(projects::Picker::new(
                    &self.projects,
                    &self.project_marks,
                    String::new(),
                    self.uses_workspace_picker(),
                ));
                cx.focus("project-filter");
                return;
            }
            Action::HeroProjects(key) => return self.open_hero_picker(key, cx),
            Action::HeroChoice(id) => return self.pick_hero_choice(id, cx),
            Action::HeroClear(key) => return self.clear_hero_project(key, cx),
            Action::FilterProjects(query) => return self.filter_projects(query),
            Action::CloseProjects => return self.close_picker(cx),
            Action::SetProject(id) => {
                return self
                    .set_project(id.map(|id| usize::try_from(id).expect("project index")), cx)
            }
            Action::NewThread { inherit_project } => {
                self.new_thread(inherit_project, cx);
                return;
            }
            Action::Prediction(event) => return self.apply_prediction(*event, cx),
            Action::Draft(value) => {
                let end = value.len();
                return self.edit_draft(value, Some(end), cx);
            }
            Action::Step(delta) => {
                if let Some(index) = step_thread_index(&self.order(), Some(&self.current), delta) {
                    if let Some(row) = self.thread_rows().nth(index) {
                        cx.emit(Action::Open(row.id));
                    }
                }
                return;
            }
            Action::Back => {
                cx.cancel(chat::QUESTION_ADVANCE);
                self.prompts.close();
                self.picker = None;
                self.compact_detail = false;
                self.dock.page = dock::Page::Chat;
                cx.select("threads", self.threads[&self.current].key);
                return;
            }
            Action::ToggleSidebar => {
                self.visible = !self.visible;
                if self.visible {
                    cx.select("threads", self.threads[&self.current].key);
                }
                return;
            }
            Action::Open(key) if folds::shelf(key).is_some() => {
                return self.toggle_fold(key, cx);
            }
            Action::Open(key) if folds::folder_key(key) => return self.toggle_folder(key, cx),
            Action::Open(key) => {
                if self.rows.position(key).is_some() {
                    self.activate_thread(key, cx);
                }
                return;
            }
            Action::ToggleActivity => {
                if let Some(thread) = self.threads.get_mut(&self.current) {
                    thread.reply.toggle_activity();
                }
                return;
            }
            Action::Meta(event) => return self.meta_event(event, cx),
            Action::Find(event) => return self.find_event(event, cx),
            Action::Widget(command) => return self.widget_command(command, cx),
            Action::Image(event) => return self.image_action(event, cx),
            Action::Pictures(loaded) => return self.pictures_loaded(loaded, cx),
            Action::Context(event) => return self.context_event(event, cx),
            Action::Export(event) => return self.export_event(event, cx),
            Action::StartRename(key) => {
                if self.rename.is_none() && self.rows.position(key).is_some() {
                    self.rename = Some((key, self.threads[self.id(key)].title.clone()));
                    self.rename_in_header = false;
                    cx.focus("rename");
                }
                return;
            }
            Action::RenameTitle => return self.start_title_rename(cx),
            Action::EditTitle(value) => {
                if let Some((_, draft)) = &mut self.rename {
                    *draft = value;
                }
                return;
            }
            Action::CancelRename => {
                if let Some((key, _)) = self.rename.take() {
                    if std::mem::take(&mut self.rename_in_header) {
                        cx.focus("draft");
                    } else {
                        cx.focus("threads");
                        cx.select("threads", key);
                    }
                }
                return;
            }
            Action::CommitTitle { restore_focus } => return self.save_rename(restore_focus, cx),
            Action::Archive(event) => return self.archive_event(event, cx),
            Action::Shelf(key, change) => self.change_shelf(key, change, cx),
            Action::MoveThread(drop) => self.move_thread(drop, cx),
            Action::UndoShelf => self.undo_shelf(cx),
            Action::DiscardDraft(key) => self.discard_draft(key, cx),
            Action::Title(event) => return self.title_event(event, cx),
            Action::TaskThread(event) => return self.task_thread_event(event, cx),
            Action::Trust(event) => return self.trust_event(event, cx),
            Action::Quota(event) => return self.quota_event(event, cx),
            Action::Placement(event) => self.placement_event(event, cx),
            Action::DismissNotice(serial) => return self.dismiss_notice(serial, cx),
            Action::Messaging(key) => return self.toggle_messaging(key, cx),
            Action::ExpireShelf => {
                self.undo_shelf = None;
                return;
            }
            Action::Snooze(event) => return self.snooze_event(event, cx),
            Action::Search(value) => return self.apply_filter(value, cx),
            Action::Clear => return self.apply_filter(String::new(), cx),
        }
        self.refresh();
        self.select_current(cx);
    }

    fn apply_filter(&mut self, value: String, cx: &mut Context<Action>) {
        self.filter(value);
        self.select_current(cx);
    }

    fn select_current(&self, cx: &mut Context<Action>) {
        if self.query.trim().is_empty() {
            let current = self.threads[&self.current].key;
            if self.rows.position(current).is_some() {
                cx.select("threads", current);
            }
        }
    }
}

/// Create the offline workspace used by both the native trial and native checks.
pub fn sidebar() -> impl App {
    Sidebar::fixture()
}

#[cfg(test)]
fn native_sidebar(count: usize) -> Sidebar {
    let ids = (0..count)
        .map(|n| format!("native-thread-{n:06}"))
        .collect::<Vec<_>>();
    let empty = TextBuffer::default().snapshot();
    Sidebar::new(
        ids.iter().enumerate().map(|(index, id)| {
            let title = if index + 1 == count {
                format!("Native quartz café 👩🏽‍💻 {index}")
            } else {
                format!("Native saved thread café {index}")
            };
            (
                SidebarFacts {
                    id,
                    updated_at_ms: 4_102_444_800_000,
                    idle_settle_after_ms: None,
                    pinned: true,
                    settled: false,
                    pin_rank: Some(i64::try_from(index).expect("fixture rank fits in i64")),
                    active_rank: None,
                    snoozed_until_ms: None,
                    working: false,
                    needs_you: false,
                    active: index == 0,
                    unread: false,
                },
                String::new(),
                title,
                empty.clone().into(),
            )
        }),
        Vec::new(),
        EpochMs::saturating_from_i64(NOW),
        true,
        FoldOpen {
            working: true,
            snoozed: false,
            settled: false,
        },
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod dock_tests;
