//! Desktop views with explicit offline and provider-backed entry points. Snapshot loading requires an explicit path.
pub mod chat;
pub mod panel;
pub mod phone;
mod prompts;
mod snapshot;
pub mod terminal;
mod workspace_copy;
pub use dock::library::KnowledgeStorage;
#[cfg(feature = "test-support")]
pub use snapshot::open_snapshot_with_runtimes;
pub use snapshot::{open_snapshot, open_snapshot_with_voice};
#[cfg(feature = "test-support")]
pub use workspace_copy::open_planning_fixture;
pub use workspace_copy::open_workspace_copy;
mod alerts;
mod appearance;
#[cfg(feature = "test-support")]
pub use appearance::fixture::reference_controls;
mod archive;
pub mod companion;
mod details;
mod dock;
mod folds;
mod messaging;
mod model_picker;
mod month_picker;
mod navigation;
mod projects;
mod shelf;
mod snooze;
mod titles;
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
const TRANSCRIPT_TOP_PADDING: u16 = 11;
const MODEL_LINE_MAX: u16 = 138;
const SETTLE_WIDTH: u16 = 76;

const NOW: i64 = 4_000_000_000_000;

enum ThreadStart {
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
}

struct Sidebar {
    title_inset: u16,
    alerts: alerts::State,
    appearance: appearance::Desktop,
    dock: dock::Dock,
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
    picker: Option<projects::Picker>,
    scope: std::collections::BTreeSet<usize>,
    menu: Option<navigation::Menu>,
    details: Option<details::Card>,
    layout: details::Layout,
    task_linked: std::collections::BTreeSet<String>,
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
    thread_waits: messaging::Waits,
    snooze: snooze::State,
    rename: Option<(u64, String)>,
    folds: FoldOpen,
    query: String,
    rows: Rows,
    unfiltered: Option<Rows>,
    current: String,
    visible: bool,
    compact_detail: bool,
}

#[derive(Clone)]
enum Action {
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
    Slash(chat::slash::Event),
    Submit,
    Composer(chat::ComposerCommand),
    Files(chat::FileEvent),
    Dictate(chat::DictationCommand),
    Setup(chat::SetupEvent),
    Permission(chat::PermissionCommand),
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
    Draft(String),
    Step(isize),
    ToggleSidebar,
    StartRename(u64),
    EditTitle(String),
    CommitTitle {
        restore_focus: bool,
    },
    CancelRename,
    Archive(archive::Event),
    Shelf(u64, shelf::Change),
    DiscardDraft(u64),
    Title(titles::Event),
    Messaging(u64),
    UndoShelf,
    ExpireShelf,
    ToggleActivity,
    Back,
}

impl Sidebar {
    fn fixture() -> Self {
        let ids: Vec<_> = (0..512).map(|n| format!("thread-{n}")).collect();
        let message = parse_markdown("Saved question: café, 日本語 and 👩🏽‍💻.\n\n### Saved response\n\nA short saved result with **Markdown**, café and 日本語.");
        let reply = appearance::prose().render(&message).snapshot();
        Self::new(
            ids.iter().enumerate().map(|(index, id)| {
                (
                    SidebarFacts {
                        id,
                        updated_at_ms: NOW,
                        idle_settle_after_ms: None,
                        pinned: index.is_multiple_of(4),
                        settled: index % 4 == 1,
                        pin_rank: None,
                        active_rank: None,
                        snoozed_until_ms: (index % 4 == 2).then_some(4_100_000_000_000),
                        working: false,
                        needs_you: false,
                        active: index == 0,
                        unread: false,
                    },
                    String::new(),
                    format!("Saved thread {index}: café 👩🏽‍💻"),
                    reply.clone().into(),
                )
            }),
            Vec::new(),
            EpochMs::saturating_from_i64(NOW),
            true,
            FoldOpen {
                working: true,
                snoozed: true,
                settled: true,
            },
        )
    }

    fn new<'a>(
        entries: impl IntoIterator<Item = (SidebarFacts<'a>, String, String, snapshot::History)>,
        recent_projects: Vec<projects::Project>,
        now: EpochMs,
        working_section: bool,
        folds: FoldOpen,
    ) -> Self {
        let mut model =
            Self::collect_threads(entries, recent_projects, now, working_section, folds);
        model.refresh_shelves();
        model
    }

    fn collect_threads<'a>(
        entries: impl IntoIterator<Item = (SidebarFacts<'a>, String, String, snapshot::History)>,
        recent_projects: Vec<projects::Project>,
        now: EpochMs,
        working_section: bool,
        folds: FoldOpen,
    ) -> Self {
        let mut ids = Vec::new();
        let mut threads = HashMap::new();
        let mut current = None;
        let mut projects = Vec::new();
        let mut project_indices = HashMap::new();
        let mut register = |location: projects::Project| {
            let key = if location.path.is_empty() {
                (false, location.name.clone())
            } else {
                (true, location.path.clone())
            };
            *project_indices.entry(key).or_insert_with(|| {
                projects.push(location);
                projects.len() - 1
            })
        };
        for project in recent_projects {
            if !project.name.trim().is_empty() {
                register(project);
            }
        }
        for (key, (info, project, title, reply)) in (0u64..).zip(entries) {
            let project = (!project.is_empty()).then(|| {
                let location = projects::Project {
                    name: project,
                    path: reply.project_path().to_owned(),
                };
                register(location)
            });
            ids.push(info.id.to_owned());
            let thread = Thread {
                key,
                parent: None,
                title,
                project,
                shelf: info.into(),
                updated_at_ms: info.updated_at_ms,
                draft: String::new(),
                chips: Vec::new(),
                files: Default::default(),
                reply,
                model: Default::default(),
                access: bruhs_models::thread_link::ThreadAccess::Off,
            };
            assert!(
                threads.insert(info.id.to_owned(), thread).is_none(),
                "duplicate thread"
            );
            if info.active && current.is_none() {
                current = Some(info.id.to_owned());
            }
        }
        Self {
            alerts: Default::default(),
            appearance: Default::default(),
            dock: Default::default(),
            live: None,
            terminal: Default::default(),
            panel: Default::default(),
            models: Default::default(),
            languages: Default::default(),
            mentions: Default::default(),
            slash: Default::default(),
            prompts: prompts::Prompts::default(),
            workspace_copy: None,
            projects,
            picker: None,
            menu: None,
            details: None,
            layout: Default::default(),
            task_linked: Default::default(),
            resources: Default::default(),
            scope: Default::default(),
            keybindings: dock::keyboard::Shortcuts::new(keybindings::default_keybindings()),
            current: current
                .or_else(|| ids.first().cloned())
                .expect("trial needs a thread"),
            archive: Default::default(),
            ids,
            threads,
            groups: Default::default(),
            working_section,
            undo_shelf: None,
            titles: Default::default(),
            thread_waits: Default::default(),
            snooze: Default::default(),
            rename: None,
            now,
            folds,
            query: String::new(),
            title_inset: 0,
            rows: Rows::default(),
            unfiltered: None,
            visible: true,
            compact_detail: false,
        }
    }

    fn id(&self, key: u64) -> &str {
        &self.ids[usize::try_from(key).expect("thread index")]
    }

    fn new_thread(&mut self, inherit_project: bool, cx: &mut Context<Action>) {
        let project = if inherit_project {
            self.threads[&self.current].project
        } else if self.scope.len() == 1 {
            self.scope.first().copied()
        } else if !self.allows_general_chat() {
            self.threads[&self.current].project
        } else if self.projects.iter().any(|p| !p.path.is_empty()) {
            self.navigate(
                navigation::Event::Open(navigation::Page::NewThread, "new"),
                cx,
            );
            return;
        } else {
            None
        };
        self.create_thread(project, cx);
    }

    fn create_thread(&mut self, project: Option<usize>, cx: &mut Context<Action>) {
        self.start_thread(project, ThreadStart::New, cx);
    }

    fn start_thread(
        &mut self,
        project: Option<usize>,
        start: ThreadStart,
        cx: &mut Context<Action>,
    ) {
        let key = self.insert_thread(project, start, self.models.initial.clone(), cx);
        self.query.clear();
        self.refresh();
        self.activate_thread(key, cx);
    }

    fn insert_thread(
        &mut self,
        project: Option<usize>,
        start: ThreadStart,
        model: model_picker::Selection,
        cx: &mut Context<Action>,
    ) -> u64 {
        let key = u64::try_from(self.ids.len()).expect("thread count fits a key");
        let mut id = if self.live.is_some() || self.workspace_copy.is_some() {
            bruhs_models::Uuid::new_v4().to_string()
        } else {
            format!("local-{key}")
        };
        while self.threads.contains_key(&id) || self.archive.threads.contains_key(&id) {
            id.push('-');
        }
        let now = self
            .threads
            .values()
            .map(|t| t.updated_at_ms)
            .max()
            .unwrap_or(self.now.as_millis())
            .max(EpochMs::now().as_millis());
        let mut reply: snapshot::History = TextBuffer::default().snapshot().into();
        reply.set_project_path(self.working_directory(project));
        let mut thread = Thread {
            key,
            parent: None,
            title: "New thread".into(),
            shelf: Default::default(),
            project,
            updated_at_ms: now.saturating_add(1),
            draft: String::new(),
            chips: Vec::new(),
            files: Default::default(),
            reply,
            model,
            access: bruhs_models::thread_link::ThreadAccess::Off,
        };
        if let ThreadStart::SideChat(parent) = &start {
            self.layout.link(&mut thread, Some(parent.clone()));
            if let Some(live) = &mut self.live {
                live.inherit_context(&self.threads[parent], key);
            }
        }
        assert!(self.threads.insert(id.clone(), thread).is_none());
        if !matches!(start, ThreadStart::Placeholder) {
            self.save_new_thread(&id, cx);
        }
        self.ids.push(id.clone());
        self.groups.active.insert(0, id);
        key
    }

    fn activate_thread(&mut self, key: u64, cx: &mut Context<Action>) {
        self.dock.page = dock::Page::Chat;
        cx.cancel(chat::QUESTION_ADVANCE);
        self.prompts.close();
        self.picker = None;
        self.details = None;
        let next = self.id(key).to_owned();
        let unfolded = self.open_fold_for(&next, cx);
        let previous = std::mem::replace(&mut self.current, next);
        if previous != self.current || unfolded {
            self.refresh();
        }
        self.alerts.opened(&self.current);
        self.panel_project_changed(cx);
        self.compact_detail = true;
        cx.select_in_place("threads", key);
        self.check_account(cx);
        cx.focus("draft");
    }

    fn save_rename(&mut self, restore_focus: bool, cx: &mut Context<Action>) {
        let Some((key, draft)) = self.rename.take() else {
            return;
        };
        if restore_focus {
            cx.focus("threads");
            cx.select("threads", key);
        }
        let id = self.id(key).to_owned();
        let Some(thread) = self.threads.get_mut(&id) else {
            return;
        };
        if let Some(title) = bruhs_models::logic::text::resolve_rename(&draft, &thread.title) {
            if let Some(writer) = &mut self.workspace_copy {
                writer.save_title(key, &id, &title, cx);
            }
            thread.title = title;
            if self.layout.inline {
                self.details = None;
            }
            self.refresh();
            self.schedule_checkpoint(cx, false);
        }
    }

    fn filter(&mut self, query: String) {
        let was_empty = self.query.trim().is_empty();
        self.query = query;
        if self.query.trim().is_empty() {
            if was_empty {
                return;
            }
            if let Some(rows) = self.unfiltered.take() {
                self.rows = rows;
                return;
            }
        } else if was_empty {
            self.unfiltered = Some(self.rows.clone());
        }
        self.rebuild_rows();
    }

    fn refresh(&mut self) {
        self.unfiltered = None;
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        let entries = if self.query.trim().is_empty() {
            self.shelved_entries()
        } else {
            let mut matches: Vec<_> = self
                .active_ids()
                .filter(|id| {
                    let t = &self.threads[*id];
                    thread_matches(self.project_name(t), &t.title, &self.query)
                        && (self.scope.is_empty()
                            || t.project.is_some_and(|index| self.scope.contains(&index)))
                })
                .collect();
            matches.sort_by_key(|id| std::cmp::Reverse(self.threads[*id].updated_at_ms));
            matches.into_iter().map(folds::Entry::Thread).collect()
        };
        let now = self.now;
        static FOLDER: std::sync::LazyLock<peel::SvgIcon> =
            std::sync::LazyLock::new(|| appearance::icon(bruhs_ui::icons::FOLDER, ""));
        static PIN: std::sync::LazyLock<peel::SvgIcon> =
            std::sync::LazyLock::new(|| appearance::icon(bruhs_ui::icons::PIN, "Pinned"));
        let (folder, pin) = (&*FOLDER, &*PIN);
        static QUICK: std::sync::LazyLock<[peel::RowAction; 2]> = std::sync::LazyLock::new(|| {
            [
                peel::RowAction {
                    key: "snooze",
                    width: 24,
                    icon: appearance::icon(bruhs_ui::icons::CLOCK, "").bytes,
                    caption: false,
                },
                peel::RowAction {
                    key: "settle",
                    width: SETTLE_WIDTH,
                    icon: appearance::icon(bruhs_ui::icons::CHECK, "").bytes,
                    caption: true,
                },
            ]
        });
        let quick: std::sync::Arc<[peel::RowAction]> = std::sync::Arc::new(*QUICK);
        let mut menus = shelf::Menus::default();
        let current = self.current.as_str();
        let rows = Rows::new(entries.iter().map(|entry| {
            let id = match entry {
                folds::Entry::Thread(id) => *id,
                folds::Entry::Header(shelf, count, open) => {
                    return folds::header(*shelf, *count, *open);
                }
            };
            let t = &self.threads[id];
            let open = id == current;
            let model = open
                .then(|| {
                    t.reply
                        .answer_model(&t.model.id)
                        .or_else(|| t.reply.branch().map(|_| t.model.id.as_str()))
                })
                .flatten();
            let footer = model.map(|id| {
                let label = bruhs_models::agent::model_label(id);
                let compact = label.strip_prefix("Claude ").unwrap_or(&label).to_owned();
                (
                    compact,
                    model_picker::provider_mark(bruhs_models::agent::AgentProvider::for_model(id)),
                )
            });
            let item = Item::new(t.key, t.title.as_str())
                .emphasized(open)
                .detail(
                    t.project
                        .map_or("No project", |i| self.projects[i].name.as_str()),
                )
                .detail_icons(folder, t.shelf.pinned.then_some(pin))
                .context_menu(menus.for_thread(self, id))
                .disable_commands(if self.titles.pending(id) {
                    &["regenerate-title"][..]
                } else {
                    &[]
                })
                .actions(if self.quick_actions(id) {
                    quick.clone()
                } else {
                    std::sync::Arc::from([])
                })
                .trailing(
                    if self.live.as_ref().is_some_and(|live| live.waiting(t.key)) {
                        "Review".to_owned()
                    } else if self.live.as_ref().is_some_and(|live| live.working(t.key)) {
                        "Working".to_owned()
                    } else {
                        format_relative_ms(
                            EpochMs::saturating_from_i64(t.updated_at_ms),
                            now,
                            RelativeTimeStyle::Compact,
                        )
                    },
                );
            match footer {
                Some((text, mark)) => item
                    .footer(text, Some(mark))
                    .footer_lead(t.reply.branch().unwrap_or_default())
                    .footer_max(MODEL_LINE_MAX),
                None => item,
            }
        }))
        .expect("each thread belongs to exactly one shelf")
        .with_actions(appearance::thread_actions())
        .with_disclosure_style(folds::style());
        self.rows = rows;
    }

    fn drafted(&self) -> Option<(u64, bool)> {
        let thread = self.threads.get(&self.current)?;
        Some((thread.key, thread.draft.is_empty()))
    }

    fn quick_actions(&self, id: &str) -> bool {
        let t = &self.threads[id];
        let idle = !self
            .live
            .as_ref()
            .is_some_and(|live| live.waiting(t.key) || live.working(t.key));
        idle && (t.reply.branch().is_some() || t.reply.answer_model("").is_some())
            && self.groups.active.iter().any(|active| active == id)
    }

    fn order(&self) -> Vec<&str> {
        self.thread_rows().map(|row| self.id(row.id)).collect()
    }

    fn sidebar(&self, compact: bool) -> View<Action> {
        let height = if compact { 44 } else { 32 };
        let palette = button(
            "palette",
            "Command palette",
            Action::Navigate(navigation::Event::Open(
                navigation::Page::Commands,
                "palette",
            )),
        )
        .width(136)
        .height(height)
        .icon(appearance::icon(icons::COMMAND, "").bytes)
        .control_style(appearance::sidebar_icon());
        let brand = label("sidebar", "bruhs").width(44).height(14);
        let search = input("filter", "Search", &self.query, Action::Search)
            .navigates("threads")
            .on_cancel(Action::Clear);
        let (header, search) = if cfg!(target_os = "macos") {
            let logo = label("brand-mark", "")
                .width(20)
                .height(20)
                .control_style(ControlStyle {
                    svg: Some(include_bytes!("../../bruhs-desktop/assets/bruhs.svg")),
                    ..ControlStyle::default()
                });
            let magnifier =
                label("search-mark", "")
                    .width(16)
                    .height(16)
                    .control_style(ControlStyle {
                        svg: Some(appearance::icon(icons::SEARCH, "").bytes),
                        text: appearance::theme().secondary,
                        ..ControlStyle::default()
                    });
            (
                row([
                    spacer().width(
                        self.title_inset
                            .saturating_sub(if compact { 12 } else { 8 }),
                    ),
                    logo,
                    spacer().width(6),
                    brand,
                    spacer(),
                    palette,
                    spacer().width(u16::from(compact)),
                ])
                .gap(0),
                row([
                    spacer().width(8),
                    magnifier,
                    spacer().width(6),
                    search.plain_field().height(16).control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                            ..appearance::theme().body
                        },
                        ..ControlStyle::default()
                    }),
                ])
                .gap(0)
                .center_items(),
            )
        } else {
            (row([brand, spacer(), palette]), search.height(height))
        };
        let header = header.center_items().height(28);
        if !compact && self.dock.page.away() {
            let controls = if self.dock.page == dock::Page::Life {
                self.dock.life.sidebar()
            } else if self.dock.page.library() {
                self.library_sidebar()
            } else if self.dock.page.agenda() {
                self.agenda_sidebar()
            } else {
                self.dock.board.sidebar()
            };
            return framed_sidebar(column([header, controls, self.dock(false)]));
        }
        let mut contents = vec![
            header,
            row([
                search,
                spacer().width(if cfg!(target_os = "macos") { 12 } else { 4 }),
                button(
                    "scope",
                    self.scope_label(),
                    Action::Navigate(navigation::Event::Open(navigation::Page::Scope, "scope")),
                )
                .width(66)
                .height(height)
                .icon(
                    appearance::icon(
                        if self.scope.is_empty() {
                            icons::FOLDER
                        } else {
                            icons::FOLDER_SEARCH
                        },
                        "",
                    )
                    .bytes,
                )
                .control_style(appearance::sidebar_icon()),
                spacer().width(4),
                button(
                    "new",
                    "New thread",
                    Action::NewThread {
                        inherit_project: false,
                    },
                )
                .width(106)
                .height(height)
                .icon(appearance::icon(icons::SQUARE_PEN, "").bytes)
                .control_style(appearance::sidebar_icon()),
                spacer().width(u16::from(compact)),
            ])
            .gap(0)
            .height(height),
        ];
        let list = list_box("threads", "Threads", self.rows.clone(), Action::Open)
            .on_context_menu(shelf::command)
            .edit_command("rename")
            .active_row(self.threads[&self.current].key);
        let empty = !self.query.trim().is_empty() && self.rows.items().is_empty();
        let list = if empty {
            column([
                spacer().height(24),
                row([label("no-matches", "No threads match.")
                    .height(if cfg!(target_os = "macos") { 14 } else { 18 })
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        centered: true,
                        ..Default::default()
                    })])
                .height(18)
                .center_items(),
                list,
            ])
            .gap(0)
        } else if let Some((key, value)) = &self.rename {
            let colors = appearance::prose().palette;
            let fill = appearance::overlay(appearance::sidebar(), Rgb(255, 255, 255), 5);
            let edit = input("rename", "Thread title", value, Action::EditTitle)
                .row_title("threads", *key)
                .on_cancel(Action::CancelRename)
                .on_submit(Action::CommitTitle {
                    restore_focus: true,
                })
                .on_blur(Action::CommitTitle {
                    restore_focus: false,
                })
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: appearance::prose().strong,
                        size: tokens::APP_INPUT_TEXT_SIZE,
                        ..appearance::theme().body
                    },
                    fill: Some(fill),
                    selection: Some(appearance::overlay(
                        fill,
                        Rgb::from_hex(colors.accent[4]),
                        24,
                    )),
                    border: Some(Rgb::from_hex(colors.accent[3])),
                    radius: 8,
                    text_padding: Some((11, 2)),
                    ..Default::default()
                })
                .height(if cfg!(target_os = "macos") { 0 } else { 32 });
            column([list, edit]).gap(0)
        } else {
            list
        };
        contents.push(if cfg!(target_os = "macos") && !compact {
            list.flush_right()
        } else {
            list
        });
        if !empty && !self.query.trim().is_empty() {
            contents.push(label(
                "count",
                match self.rows.items().len() {
                    0 => "No visible threads".to_owned(),
                    1 => "1 visible thread".to_owned(),
                    n => format!("{n} visible threads"),
                },
            ));
        }
        if let Some(status) = &self.titles.status {
            contents.push(
                label(titles::STATUS, status.as_str())
                    .height(44)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..ControlStyle::default()
                    }),
            );
        }
        if let Some(undo) = &self.undo_shelf {
            contents.push(
                row([
                    label("shelf-status", undo.message),
                    button("undo-shelf", "Undo", Action::UndoShelf).width(68),
                ])
                .height(44)
                .center_items(),
            );
        }
        contents.push(self.dock(compact));
        let sidebar = column(contents);
        if compact {
            sidebar.background(appearance::sidebar())
        } else {
            framed_sidebar(sidebar)
        }
    }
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
    };
    Projection::new(source, Some(selection.clone()))
        .structural_edit(source, selection, key, newline)
}

impl Sidebar {
    fn binding_context(&self, focus: Option<Key>, editable_focus: bool) -> KeyContext {
        KeyContext {
            calendar_page_open: self.calendar_keys_live(),
            is_desktop: true,
            terminal_open: self.terminal.open,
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

impl App for Sidebar {
    type Action = Action;
    fn title_bar(&self) -> Option<peel::TitleBar> {
        Some(peel::TitleBar {
            buttons: (12, 15),
            leading: 88,
        })
    }

    fn set_title_bar_inset(&mut self, leading: u16) {
        self.title_inset = leading;
    }

    fn suspended_editor(&self) -> Option<(Key, u64)> {
        self.dock
            .page
            .away()
            .then(|| ("draft", self.threads[&self.current].key))
    }
    fn start(&mut self, cx: &mut Context<Action>) {
        let _appearance = self.appearance.enter();
        self.arm_snooze(cx);
        self.panel_project_changed(cx);
        self.check_account(cx);
        self.start_runtime_checks(cx);
        self.start_checkout_refresh(cx);
        self.watch_keymap(cx);
        if self.live.is_some() {
            cx.focus("draft");
        }
    }

    fn activation_changed(&mut self, active: bool, _: &mut Context<Action>) {
        self.alerts.set_active(active);
    }

    fn alert_activated(&self, target: &str) -> Option<Action> {
        self.alert_target(target)
    }

    fn cancel(&self, focus: Key) -> Option<Action> {
        if self.dock.open() {
            return None;
        }
        if self.dock.page.away() {
            return self.library_cancel();
        }
        self.mention_cancel(focus)
            .or_else(|| self.slash_cancel(focus))
            .or_else(|| self.queue_cancel(focus))
            .or_else(|| self.panel.cancel_find(focus))
    }

    fn dialog_key(&self, ch: char, _: Option<Key>) -> Option<Action> {
        self.dock.settings_find(ch == '/')
    }

    fn page_key(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        if !self.calendar_keys_live() {
            return None;
        }
        let ctx = self.binding_context(focus, false);
        Self::calendar_key(self.keybindings.map.unmodified(ch, &ctx)?)
    }

    fn shortcut_press(
        &self,
        shortcut: Shortcut,
        focus: Option<ShortcutFocus>,
        selection: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
    ) -> Option<ShortcutPress<Action>> {
        if self.dock.open() {
            if self.dock.boards.editing() {
                return self
                    .dock
                    .boards
                    .shortcut(shortcut)
                    .map(ShortcutPress::Action);
            }
            if self.dock.library.editing() {
                return self
                    .dock
                    .library
                    .shortcut(shortcut)
                    .map(ShortcutPress::Action);
            }
            if let Some(press) = self.dock.record_key(shortcut) {
                return Some(ShortcutPress::Action(press));
            }
            let find = shortcut == Shortcut::character('f', false, false);
            return self.dock.settings_find(find).map(ShortcutPress::Action);
        }
        if self.snooze.open() || self.details_modal() || self.panel.choosing_editor() {
            return None;
        }
        if self.dictation().is_some_and(chat::Dictation::visible) {
            return self.press_dictation(shortcut, selection);
        }
        let editable = focus.is_some_and(|f| f.accepts_text);
        let focus = focus.map(|f| f.key);
        if let Some(action) = self.edit_latest_key(shortcut, focus, selection) {
            return Some(ShortcutPress::Action(action));
        }
        let ctx = self.binding_context(focus, editable);
        let command = self.keybindings.map.modified(
            shortcut.key.name(&mut [0; 4])?,
            shortcut.primary,
            shortcut.shift,
            shortcut.alt,
            &ctx,
        );
        if self.models.is_open() {
            return self
                .models
                .shortcut(shortcut, command)
                .map(ShortcutPress::Action);
        }
        let command = command?;
        if self.picker.is_some() {
            return (command == "command.palette")
                .then_some(ShortcutPress::Action(Action::CloseProjects));
        }
        if self.menu.is_some() {
            return (command == "command.palette").then_some(ShortcutPress::Action(
                Action::Navigate(navigation::Event::Close),
            ));
        }
        if ctx.calendar_page_open {
            if let Some(action) = Self::calendar_key(command) {
                return Some(ShortcutPress::Action(action));
            }
        }
        if self.dock.page.away()
            && !matches!(
                command,
                "command.palette"
                    | "calendar.planDay"
                    | "chat.new"
                    | "sidebar.toggle"
                    | "settings.open"
                    | "thread.previous"
                    | "thread.next"
            )
            && !command.starts_with("thread.jump.")
        {
            return None;
        }
        match command {
            "mention.file"
                if self.live.is_some() && !self.prompts.is_open() && self.slash.dialog_closed() =>
            {
                Some(Action::Mention(chat::mentions::Event::Start))
            }
            "calendar.planDay" => Some(Action::Dock(dock::Event::PlanDay)),
            "settings.open" => Some(Action::Dock(dock::Event::Settings(
                focus.unwrap_or(self.dock.page.focus()),
            ))),
            "voice.dictate" if matches!(focus, Some("draft" | "reply" | "dictate")) => {
                return self.press_dictation(shortcut, selection);
            }
            "command.palette" => Some(Action::Navigate(navigation::Event::Open(
                navigation::Page::Commands,
                focus.unwrap_or(self.dock.page.focus()),
            ))),
            "snapshot.capture"
                if self
                    .live
                    .as_ref()
                    .and_then(|live| live.store.as_ref())
                    .is_some_and(chat::FileStore::can_capture) =>
            {
                Some(Action::Files(chat::FileEvent::Capture))
            }
            "draft.stash" if ctx.composer_focus => Some(Action::Prompt(prompts::Command::Stash)),
            "model.picker" => Some(model_picker::open(false)),
            "effort.menu" => Some(model_picker::open(true)),
            "thread.undo" if self.undo_shelf.is_some() => Some(Action::UndoShelf),
            "thread.pin" => Some(Action::Shelf(
                self.threads[&self.current].key,
                shelf::Change::Pin,
            )),
            "thread.settle" => Some(Action::Shelf(
                self.threads[&self.current].key,
                shelf::Change::Settle,
            )),
            "rightPanel.toggle" if self.panel.available() => {
                Some(Action::Panel(panel::Event::Toggle(None)))
            }
            "rightPanel.close" if self.panel.open => Some(Action::Panel(panel::Event::Close)),
            "chat.find" => self.panel.find_action(focus),
            "preview.toggle" if self.panel.available() => Some(Action::Panel(
                panel::Event::Toggle(Some(panel::Tool::Preview)),
            )),
            "diff.toggle" if self.panel.available() => {
                Some(Action::Panel(panel::Event::Toggle(Some(panel::Tool::Diff))))
            }
            "tasks.toggle" if self.panel.available() => Some(Action::Panel(panel::Event::Toggle(
                Some(panel::Tool::Tasks),
            ))),
            "terminal.toggle" if self.terminal.available() => {
                Some(Action::Terminal(terminal::Event::Toggle))
            }
            "sidebar.toggle" => Some(Action::ToggleSidebar),
            "chat.new" => Some(Action::NewThread {
                inherit_project: true,
            }),
            "thread.previous" => Some(Action::Step(-1)),
            "thread.next" => Some(Action::Step(1)),
            command => {
                let [digit @ b'1'..=b'9'] = command.strip_prefix("thread.jump.")?.as_bytes() else {
                    return None;
                };
                let row = self.thread_rows().nth(usize::from(digit - b'1'))?;
                Some(Action::Open(row.id))
            }
        }
        .map(ShortcutPress::Action)
    }

    fn prepare_view(&mut self, bounds: Rect) {
        let _appearance = self.appearance.enter();
        if self.dock.page == dock::Page::Boards {
            self.dock.boards.title_inset = self.title_inset;
            self.dock.boards.prepare(bounds);
            return;
        }
        self.prepare_calendar(bounds);
        if self.dock.page == dock::Page::Tasks {
            self.prepare_tasks(bounds);
        }
        self.prepare_panel(bounds);
        self.prepare_details(self.terminal.chat_bounds(bounds));
    }

    fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let _appearance = self.appearance.enter();
        if self.picker.is_some() && self.dock.page == dock::Page::Tasks {
            return self.project_dialog(bounds);
        }
        if self.dock.open() {
            return self.dock_dialog(bounds);
        }
        self.remove_dialog(bounds)
            .or_else(|| self.language_dialog(bounds))
            .or_else(|| self.slash_dialog(bounds))
            .or_else(|| self.dictation_dialog(bounds))
            .or_else(|| self.models.dialog(bounds))
            .or_else(|| self.project_dialog(bounds))
            .or_else(|| self.navigation_dialog(bounds))
            .or_else(|| self.snooze_dialog(bounds))
            .or_else(|| self.details_dialog(bounds))
            .or_else(|| {
                if self.dock.page.away() {
                    None
                } else {
                    self.panel_overlay(bounds)
                }
            })
    }

    fn dialog_row(&self) -> Option<(Key, u64)> {
        if self.dock.open() {
            return None;
        }
        self.snooze.anchored_row().map(|id| ("threads", id))
    }

    fn dialog_backdrop(&self) -> Option<(peel::Rgb, u8)> {
        let _appearance = self.appearance.enter();
        if self.dock.apps()
            || self.languages.is_open()
            || self.dock.agenda.drawer
            || self.dock.board.calendar_open()
            || (self.snooze.open() && !self.snooze.custom())
            || self.details_modal()
            || self.panel.adding
            || self.panel.scopes_visible()
        {
            return Some((appearance::theme().window, 0));
        }
        (self.dock.open() || self.snooze.custom() || self.removing().is_some())
            .then(|| appearance::controls().modal_backdrop())
    }

    fn input_style(&self, multiline: bool, background: Option<peel::Rgb>) -> Option<ControlStyle> {
        let _appearance = self.appearance.enter();
        Some(appearance::field_style(multiline, background))
    }

    fn scrollbar_style(&self) -> Option<peel::ScrollbarStyle> {
        let _appearance = self.appearance.enter();
        let palette = appearance::prose().palette;
        Some(peel::ScrollbarStyle {
            thumb: peel::Rgb::from_hex(palette.text[4]),
            active: peel::Rgb::from_hex(palette.text[3]),
        })
    }

    fn theme(&self) -> Option<peel::Theme> {
        let _appearance = self.appearance.enter();
        let mut theme = appearance::theme();
        theme.heading.size = tokens::CHAT_HERO_SIZE;
        theme.secondary = appearance::small_label();
        Some(theme)
    }

    fn view(&self) -> View<Action> {
        self.view_for(Rect {
            width: 1280.,
            height: 640.,
            ..Rect::default()
        })
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        let _appearance = self.appearance.enter();
        let compact = bounds.width < bruhs_models::logic::layout::SM_BREAKPOINT;
        if compact && !self.compact_detail {
            return self.sidebar(true).padding(12);
        }
        if self.dock.page == dock::Page::Tasks {
            return self.tasks_view(compact, bounds);
        }
        if self.dock.page == dock::Page::Life {
            return self.life_view(compact, bounds);
        }
        if self.dock.page == dock::Page::Boards {
            return self.dock.boards.view(bounds);
        }
        if self.dock.page.library() {
            return self.library_view(compact, bounds);
        }
        if self.dock.page.agenda() {
            return self.agenda_view(compact, bounds);
        }
        let current = &self.threads[&self.current];
        let composer = appearance::composer();
        let surface = composer.fill;
        let ring = composer.border;
        let radius = tokens::CHAT_COMPOSER_RADIUS;
        let inset = tokens::CHAT_COMPOSER_INPUT_INSET - 1;
        let input = editor(
            "draft",
            bruhs_models::logic::commands::COMPOSER_PLACEHOLDER,
            current.key,
            &current.draft,
            Action::Draft,
        )
        .control_style(ControlStyle {
            radius: radius - 1,
            fill: Some(surface),
            placeholder: Some(composer.placeholder),
            caret: Some(composer.caret),
            selection: Some(composer.selection),
            text: TextStyle {
                foreground: Some(composer.value),
                font: appearance::prose().code,
                size: tokens::APP_INPUT_TEXT_SIZE,
                ..appearance::theme().body
            },
            text_padding: Some((inset, inset + 2)),
            ..ControlStyle::default()
        });
        let input = if let Some(live) = &self.live {
            let input = input.on_command(chat_edit).on_submit(Action::Submit);
            let input = match live.recall_arrows(current) {
                Some((older, newer)) => input.on_arrows(older, newer),
                None => input,
            };
            self.mention_input(self.slash_input(input))
        } else {
            input.on_command(markdown_edit)
        };
        let extra_height = current
            .draft
            .matches('\n')
            .take(3)
            .map(|_| 20u16)
            .sum::<u16>();
        let pane_width = self.pane_width(bounds);
        let desktop_min = if cfg!(target_os = "macos") && self.live.is_some() {
            392.
        } else {
            480.
        };
        let gutter = if !compact && pane_width >= desktop_min {
            8
        } else {
            0
        };
        let content_width = pane_width - f64::from(2 * gutter);
        let extra_height = extra_height
            + if self.split_footer(compact, content_width) {
                if compact {
                    48
                } else {
                    36
                }
            } else {
                0
            };
        let panel = current.files.panel();
        let extra_height = extra_height + if panel.is_some() { 64 } else { 0 };
        let language = self.languages.trigger(&current.draft);
        let limit = self.live.as_ref().and_then(|_| chat::limit_hint(current));
        let editing = self
            .live
            .as_ref()
            .and_then(|live| live.queue_banner(current.key, compact, content_width));
        let draft_height = if compact { 112 } else { 101 }
            + extra_height
            + if language.is_some() {
                tokens::CONTROL_HEIGHT
            } else {
                0
            }
            + if limit.is_some() {
                chat::LIMIT_HINT_HEIGHT
            } else {
                0
            }
            + editing.as_ref().map_or(0, |(_, height)| *height);
        let draft = column([column(
            editing
                .map(|(banner, _)| banner)
                .into_iter()
                .chain(panel)
                .chain(language)
                .chain([input])
                .chain(limit)
                .chain([
                    self.prompt_footer(compact, content_width),
                    spacer().height(if compact { 11 } else { 12 }),
                ]),
        )
        .gap(0)
        .background(surface)
        .corner_radius(radius - 1)])
        .padding(1)
        .height(draft_height)
        .background(ring)
        .corner_radius(radius);
        let (draft, menu_height) = self.mention_view(draft, draft_height, compact);
        let reply = current
            .reply
            .snapshot(self.panel.available().then_some(current.key));
        let notice = if let Some(live) = &self.live {
            live.notice(current)
        } else {
            self.workspace_copy.as_ref().map_or_else(
                || label("notice", "Offline. Drafts stay in memory"),
                workspace_copy::CopyWriter::notice,
            )
        };
        let setup = self
            .live
            .as_ref()
            .filter(|live| !live.missing_project(current) && !live.failed_save())
            .and_then(|live| live.account.as_ref())
            .and_then(|account| {
                account.banner(
                    bruhs_models::agent::AgentProvider::for_model(&current.model.id),
                    content_width,
                )
            });
        let answering = self
            .live
            .as_ref()
            .is_some_and(|live| live.needs_answer(current.key));
        let offline = self.live.is_none() && self.workspace_copy.is_none();
        let card = self.live.as_ref().is_none_or(|live| live.alert(current));
        let banner = |notice: View<Action>, compact_notice: bool| {
            if compact_notice || !card {
                notice.height(20)
            } else if offline {
                notice_card(
                    icons::PLUG,
                    label("notice", "Offline").control_style(ControlStyle {
                        text: peel::TextStyle {
                            font: appearance::prose().strong,
                            ..appearance::theme().body
                        },
                        ..Default::default()
                    }),
                    Some("Messages can’t be sent here. Drafts last until you quit."),
                )
            } else if self.live.is_none() {
                notice_card(icons::PLUG, notice, None)
            } else {
                notice_card(icons::INFO, notice, None)
            }
        };
        let body =
            if self.prompts.is_open() {
                column([
                    self.prompts
                        .panel(!current.draft.trim().is_empty(), compact),
                    draft,
                ])
            } else if reply.utf16_len() == 0 {
                column([
                    spacer(),
                    self.hero(current, content_width),
                    setup.unwrap_or_else(|| banner(notice, false)),
                    draft,
                    spacer().flex_basis(menu_height),
                ])
            } else {
                let mut body = Vec::new();
                if let Some(title) = current
                    .reply
                    .activity_label()
                    .filter(|_| !cfg!(any(target_os = "macos", target_os = "ios")))
                {
                    body.push(
                        button("activity", title, Action::ToggleActivity).height(if compact {
                            44
                        } else {
                            32
                        }),
                    );
                }
                let transcript = document(
                    "reply",
                    if self.live.is_some() {
                        "Conversation"
                    } else {
                        "Saved conversation"
                    },
                    reply.clone(),
                )
                .text_actions(current.reply.actions())
                .control_style(ControlStyle {
                    fill: Some(appearance::theme().window),
                    text_padding: Some((TRANSCRIPT_SIDE_PADDING, TRANSCRIPT_TOP_PADDING)),
                    ..ControlStyle::default()
                });
                body.push(if answering {
                    transcript.flex_basis(48)
                } else {
                    transcript
                });
                body.extend(
                    self.live
                        .as_ref()
                        .and_then(|live| live.working_row(current, compact)),
                );
                if self
                    .live
                    .as_ref()
                    .is_some_and(|live| live.can_send(current))
                    && current.reply.can_retry()
                {
                    body.push(
                        button("retry", "Retry", Action::RetryTurn(current.key))
                            .height(if compact { 44 } else { 32 }),
                    );
                }
                body.push(setup.unwrap_or_else(|| banner(notice, answering)));
                if let Some(live) = &self.live {
                    body.extend(live.permission(
                        current.key,
                        compact,
                        self.terminal.chat_bounds(bounds).height,
                    ));
                    live.queue_controls(current.key, compact, &mut body);
                }
                body.push(draft);
                let body = column(body);
                if answering {
                    body.gap(4)
                } else {
                    body
                }
            };
        let body = match self.alerts.view() {
            Some(notice) => column([notice, body]).gap(8),
            None => body,
        };
        let leading = if self.visible && !compact {
            0
        } else {
            self.title_inset
        };
        let pane_width = pane_width - f64::from(leading);
        let tight = cfg!(target_os = "macos") && pane_width < 360.;
        let mut controls = vec![if compact {
            let back = button("back", "Threads", Action::Back)
                .width(if pane_width < 400. { 74 } else { 88 })
                .height(44);
            if tight {
                back.icon(appearance::icon(icons::PANEL_LEFT, "").bytes)
            } else {
                back
            }
        } else {
            button(
                "toggle",
                if self.visible {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                Action::ToggleSidebar,
            )
            .width(122)
            .icon(appearance::icon(icons::PANEL_LEFT, "").bytes)
        }];
        let crumbs = [
            self.project_crumb(
                current,
                pane_width
                    < if cfg!(target_os = "macos") {
                        desktop_min
                    } else {
                        620.
                    },
            ),
            label("crumb-slash", "/")
                .width(8)
                .height(16)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[5])),
                        ..appearance::theme().body
                    },
                    ..ControlStyle::default()
                }),
            label("title", &current.title).height(15),
        ];
        let stacked = if cfg!(target_os = "macos") {
            leading > 0 && pane_width < 280.
        } else {
            pane_width < 590.
        };
        let second_row = if stacked {
            controls.push(spacer());
            Some(row(crumbs).center_items().padding(6).height(44))
        } else {
            controls.extend(crumbs);
            None
        };
        let can_step = self.thread_rows().next().is_some();
        let narrow = pane_width < 790.;
        let small = pane_width < 400.;
        let icon_group = cfg!(target_os = "macos") && !compact;
        let height = if compact { 44 } else { 32 };
        let mut details = button(
            "details-toggle",
            if cfg!(target_os = "macos") || !narrow {
                "Thread details"
            } else {
                "Details"
            },
            Action::Details(details::Event::Open),
        )
        .width(if narrow { 76 } else { 144 })
        .height(if tight { 32 } else { height })
        .icon(appearance::icon(icons::SQUARE_MENU, "").bytes);
        if icon_group && self.layout.inline && self.details.is_some() {
            let theme = appearance::theme();
            let accent = Rgb::from_hex(appearance::prose().palette.accent[4]);
            details = details
                .background(appearance::overlay(theme.window, accent, 24))
                .background_inset(2)
                .corner_radius(8)
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                });
        }
        let steps = [
            if self.terminal.available() {
                let mut toggle = button(
                    "terminal-toggle",
                    "Toggle terminal",
                    Action::Terminal(terminal::Event::Toggle),
                )
                .width(if narrow { 82 } else { 150 })
                .height(height)
                .icon(appearance::icon(icons::PANEL_BOTTOM, "").bytes);
                if icon_group && self.terminal.open {
                    toggle = toggle
                        .background(appearance::overlay(
                            appearance::theme().window,
                            Rgb::from_hex(appearance::prose().palette.accent[4]),
                            24,
                        ))
                        .background_inset(2)
                        .corner_radius(8)
                        .control_style(ControlStyle {
                            text: appearance::theme().body,
                            ..Default::default()
                        });
                }
                toggle
            } else {
                button(
                    "previous",
                    if narrow {
                        "Previous"
                    } else {
                        "Previous thread"
                    },
                    Action::Step(-1),
                )
                .enabled(can_step)
                .width(if small {
                    82
                } else if narrow {
                    88
                } else {
                    150
                })
                .height(height)
                .icon(appearance::icon(icons::CHEVRON_LEFT, "").bytes)
            },
            if self.panel.available() {
                let mut toggle = button(
                    "panel-toggle",
                    if narrow && !cfg!(target_os = "macos") {
                        "Panel"
                    } else {
                        "Toggle right panel"
                    },
                    Action::Panel(panel::Event::Toggle(None)),
                )
                .width(if narrow { 60 } else { 120 })
                .height(height)
                .icon(appearance::icon(icons::PANEL_RIGHT, "").bytes);
                if icon_group && self.panel.open {
                    toggle = toggle
                        .background(appearance::overlay(
                            appearance::theme().window,
                            Rgb::from_hex(appearance::prose().palette.accent[4]),
                            24,
                        ))
                        .background_inset(2)
                        .corner_radius(8);
                }
                toggle
            } else {
                button(
                    "next",
                    if narrow { "Next" } else { "Next thread" },
                    Action::Step(1),
                )
                .enabled(can_step)
                .width(if narrow { 60 } else { 120 })
                .height(height)
                .icon(appearance::icon(icons::CHEVRON_RIGHT, "").bytes)
            },
        ];
        if icon_group {
            let [previous, next] = steps;
            controls.push(
                row([details, previous, next])
                    .gap(0)
                    .width(100)
                    .center_items(),
            );
        } else {
            controls.push(details);
            controls.extend(steps);
        }
        let header = row([
            spacer().width(if leading > 0 {
                leading.saturating_sub(if compact { 6 } else { 8 })
            } else if compact {
                0
            } else {
                4
            }),
            row(controls).gap(if small { 3 } else { 8 }).center_items(),
        ])
        .gap(0);
        let header = if compact {
            header.padding(6).height(56)
        } else {
            column([spacer().height(1), header.padding_xy(6, 5).height(42)])
                .gap(0)
                .height(43)
        };
        let rule = appearance::pane_border(appearance::theme().window);
        let pane = column(
            std::iter::once(header)
                .chain(second_row)
                .chain([
                    spacer().height(1).background(rule),
                    self.conversation(body, gutter),
                ])
                .chain(if self.panel.side_terminal() {
                    None
                } else {
                    self.terminal.panel(bounds, pane_width)
                }),
        )
        .gap(0);
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane])
            .chain(
                (self.panel.docked() > 0).then(|| self.panel_view(bounds).width(self.panel.width)),
            ))
        .gap(0)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let _appearance = self.appearance.enter();
        let notify = self.dock.phone.running
            && matches!(
                action,
                Action::Received { .. }
                    | Action::Slash(chat::slash::Event::Confirm(_))
                    | Action::Submit
                    | Action::Composer(_)
                    | Action::Queue(_)
                    | Action::RetryTurn(_)
                    | Action::Archive(_)
                    | Action::SetProject(_)
                    | Action::CommitTitle { .. }
                    | Action::Permission(_)
                    | Action::Folder(_)
                    | Action::Model(_)
                    | Action::NewThread { .. }
            );
        let in_meetings = self.dock.page == dock::Page::Meetings;
        let in_library = self.dock.page.library();
        let in_boards = self.dock.page == dock::Page::Boards;
        let in_life = self.dock.page == dock::Page::Life;
        let drafted = self.drafted();
        self.apply_action(action, cx);
        if let (Some(before), Some(after)) = (drafted, self.drafted()) {
            if before.0 == after.0 && before.1 != after.1 {
                self.refresh();
                cx.keep_selection("threads");
            }
        }
        self.reconcile_mentions(cx);
        self.reconcile_language();
        if in_boards && self.dock.page != dock::Page::Boards {
            self.dock.boards.leave(cx);
        }
        if in_life && self.dock.page != dock::Page::Life {
            self.dock.life.leave(cx);
        }
        if in_meetings && self.dock.page != dock::Page::Meetings {
            self.dock.agenda.leave_history(cx);
        }
        if in_library && !self.dock.page.library() {
            self.dock.library.leave(cx);
        }
        if self.dock.phone.offering && !self.sharing_open() {
            self.control_phone(phone::Command::Cancel, cx);
        }
        if notify {
            if let Some(host) = &self.dock.host {
                host.borrow_mut().changed();
            }
        }
    }
}

impl Sidebar {
    fn apply_action(&mut self, action: Action, cx: &mut Context<Action>) {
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
            )
        {
            self.save_rename(false, cx);
        }
        self.record_change(&action, cx);
        match action {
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
            Action::Slash(event) => return self.slash_event(event, cx),
            Action::Submit => return self.submit(cx),
            Action::Composer(command) => return self.composer_command(command, cx),
            Action::Permission(command) => return self.permission_command(command, cx),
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
                if self.dock.page != dock::Page::Tasks && !self.can_choose_project() {
                    return;
                }
                cx.cancel(projects::READ);
                self.prompts.close();
                self.picker = Some(projects::Picker::new(
                    &self.projects,
                    String::new(),
                    self.dock.page == dock::Page::Tasks,
                ));
                cx.focus("project-filter");
                return;
            }
            Action::FilterProjects(query) => {
                self.picker = Some(projects::Picker::new(
                    &self.projects,
                    query,
                    self.dock.page == dock::Page::Tasks,
                ));
                return;
            }
            Action::CloseProjects => return self.close_picker(cx),
            Action::SetProject(id) => {
                return self
                    .set_project(id.map(|id| usize::try_from(id).expect("project index")), cx)
            }
            Action::NewThread { inherit_project } => {
                self.new_thread(inherit_project, cx);
                return;
            }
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
            Action::StartRename(key) => {
                if self.rename.is_none() && self.rows.position(key).is_some() {
                    self.rename = Some((key, self.threads[self.id(key)].title.clone()));
                    cx.focus("rename");
                }
                return;
            }
            Action::EditTitle(value) => {
                if let Some((_, draft)) = &mut self.rename {
                    *draft = value;
                }
                return;
            }
            Action::CancelRename => {
                if let Some((key, _)) = self.rename.take() {
                    cx.focus("threads");
                    cx.select("threads", key);
                }
                return;
            }
            Action::CommitTitle { restore_focus } => return self.save_rename(restore_focus, cx),
            Action::Archive(event) => return self.archive_event(event, cx),
            Action::Shelf(key, change) => self.change_shelf(key, change, cx),
            Action::UndoShelf => self.undo_shelf(cx),
            Action::DiscardDraft(key) => self.discard_draft(key, cx),
            Action::Title(event) => return self.title_event(event, cx),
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
mod tests {
    use super::*;
    #[test]
    fn sidebar_clear_restores_unchanged_rows_and_invalidates_on_rename() {
        let mut ui = Session::new(native_sidebar(512), 1280., 900.);
        let original = ui.model().rows.clone();
        ui.dispatch(Action::Search("quartz".into()));
        ui.dispatch(Action::Search("no matches".into()));
        ui.dispatch(Action::Clear);
        assert!(
            original.same_snapshot(&ui.model().rows),
            "clearing search rebuilt the unchanged thread list"
        );
        ui.dispatch(Action::Search("quartz".into()));
        let key = ui.model().rows.items()[0].id;
        ui.dispatch(Action::StartRename(key));
        ui.dispatch(Action::EditTitle("Renamed".into()));
        ui.dispatch(Action::CommitTitle {
            restore_focus: false,
        });
        ui.dispatch(Action::Search(String::new()));
        let rows = &ui.model().rows;
        assert_eq!(rows.items().len(), 512);
        assert_eq!(
            rows.items()[rows.position(key).unwrap()].label.as_ref(),
            "Renamed"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sidebar_window_controls_clear_the_top_row_across_layouts() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
        assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 88.);
        ui.resize_window(1280., 900., true);
        assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 8.);
        ui.resize_window(1280., 900., false);
        assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 88.);
        assert!(ui.input("toggle", Input::Activate));
        assert!(ui.node("toggle").unwrap().bounds.x >= 86.);
        assert!(ui.input("toggle", Input::Activate));
        ui.resize(340., 650.);
        assert_eq!(ui.node("brand-mark").unwrap().bounds.x, 88.);
        assert!(ui.input("threads", Input::Open(101)));
        assert!(ui.node("back").unwrap().bounds.x >= 88.);
        for key in ["back", "title", "details-toggle", "previous", "next"] {
            let node = ui.node(key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                node.bounds.width >= 30. && node.bounds.x + node.bounds.width <= 340.,
                "{key} {:?}",
                node.bounds
            );
        }
        ui.resize_window(340., 650., true);
        assert!(ui.node("back").unwrap().bounds.x < 88.);
    }

    #[test]
    fn sidebar_empty_search_reports_no_match_where_the_results_were() {
        let mut ui = Session::new(native_sidebar(512), 1280., 900.);
        let top = ui.node("threads").expect("thread list").bounds.y;
        assert!(ui.input(
            "filter",
            Input::Edit("no-native-title-matches-this-query".into())
        ));
        let message = ui
            .find(Role::Label, "No threads match.")
            .expect("empty search result");
        assert_eq!(message.bounds.y + message.bounds.height / 2., top + 33.);
        assert_eq!(
            message.bounds.width,
            ui.node("threads").unwrap().bounds.width
        );
        assert!(ui.find(Role::Label, "No visible threads").is_none());
        assert!(!ui.input("filter", Input::Activate));
        assert!(ui.input("filter", Input::Cancel));
        assert!(ui.find(Role::Label, "No threads match.").is_none());
        assert_eq!(ui.node("threads").unwrap().bounds.y, top);
        assert_eq!(ui.model().rows.items().len(), 512);
    }

    #[test]
    fn sidebar_matches_native_desktop() {
        use serde_json::{json, Value};
        use sha2::{Digest, Sha256};
        let reference: Value =
            serde_json::from_str(include_str!("../tests/fixtures/sidebar.json")).unwrap();
        let count = usize::try_from(reference["threads"].as_u64().unwrap()).unwrap();
        let cases = reference["cases"].as_object().unwrap();
        assert_eq!(cases.len(), 7);
        let input = std::env::var_os("BRUHS_PEEL_FIXTURE_INPUT")
            .map(|path| std::fs::read(path).expect("native fixture"));
        for (action, expected) in cases {
            let model = input.as_ref().map_or_else(
                || native_sidebar(count),
                |bytes| snapshot::decode(bytes, EpochMs::now()).expect("desktop workspace"),
            );
            let mut ui = Session::new(model, 1280., 640.);
            match action.as_str() {
                "redraw" => ui.redraw(),
                "search-hit" => assert!(ui.input("filter", Input::Edit("quartz".into()))),
                "search-miss" => assert!(ui.input(
                    "filter",
                    Input::Edit("no-native-title-matches-this-query".into())
                )),
                "clear-search" => {
                    assert!(ui.input("filter", Input::Edit("quartz".into())));
                    assert_eq!(ui.model().rows.items().len(), 1);
                    assert!(ui.input("filter", Input::Edit(String::new())));
                }
                "previous-thread-wrap" => {
                    assert!(ui.shortcut(Shortcut::character('{', true, false), Some("draft")))
                }
                "hide-sidebar" => {
                    assert!(ui.shortcut(Shortcut::character('b', false, false), Some("filter")))
                }
                "show-sidebar" => {
                    assert!(ui.input("toggle", Input::Activate));
                    assert!(ui.node("threads").is_none());
                    assert!(ui.shortcut(Shortcut::character('b', false, false), Some("draft")));
                }
                _ => panic!("unhandled reference action {action}"),
            }
            let model = ui.model();
            let ids = model.order();
            let digest = Sha256::digest(serde_json::to_vec(&ids).unwrap());
            let actual = json!({
                "active_thread_id": model.current,
                "sidebar_query": model.query,
                "sidebar_order_ids": ids.len(),
                "sidebar_order_sha256": format!("{digest:x}"),
                "sidebar_visible": ui.node("threads").is_some(),
            });
            assert_eq!(&actual, expected, "{action}");
            if let Some(list) = ui.node("threads") {
                let sidebar = ui.backgrounds().first().unwrap();
                assert_eq!(
                    sidebar.bounds,
                    Rect {
                        x: 0.,
                        y: 0.,
                        width: 248.,
                        height: 640.
                    }
                );
                assert_eq!(list.bounds.x, 8.);
                if action == "search-miss" {
                    let message = ui.find(Role::Label, "No threads match.").unwrap();
                    assert_eq!(message.bounds.x, list.bounds.x);
                    assert_eq!(
                        message.bounds.y + message.bounds.height / 2.,
                        84. + 24. + 9.
                    );
                    assert_eq!(list.bounds.y, 84. + 24. + 18.);
                    assert!(model.rows.items().is_empty());
                } else {
                    assert!(ui.node("no-matches").is_none());
                    assert_eq!(list.bounds.y, 84.);
                }
                if cfg!(target_os = "macos") {
                    assert_eq!(
                        list.bounds.x + list.bounds.width,
                        sidebar.bounds.width - 1.,
                        "scrollbar is inset from the sidebar edge"
                    );
                } else {
                    assert_eq!(list.bounds.width, 232.);
                }
                assert!(list.bounds.height > 0.);
                let Control::List { rows, .. } = &list.control else {
                    panic!("missing list")
                };
                assert!(rows.same_snapshot(&model.rows));
                if model.query.is_empty() {
                    assert_eq!(
                        list.selected,
                        Some(model.threads[&model.current].key),
                        "{action} must select the active thread"
                    );
                }
                assert_eq!(
                    ui.node("title").unwrap().control.name(),
                    model.threads[&model.current].title
                );
            }
        }
    }

    #[test]
    fn sidebar_saved_prompts_cross_threads_without_overwriting_a_draft() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let stash = Shortcut::character('s', false, false);
        assert!(ui.input("draft", Input::Edit("Summarize the changes".into())));
        assert!(!ui.shortcut(stash, Some("filter")));
        assert!(ui.shortcut(stash, Some("draft")));
        assert_eq!(ui.model().threads[&ui.model().current].draft, "");
        assert!(ui.input("next", Input::Activate));
        assert!(ui.input("draft", Input::Edit("First 🍊  ".into())));
        assert!(ui.input("stash", Input::Activate));
        assert!(ui.input("saved-prompts", Input::Activate));
        assert_eq!(
            ui.model().threads[&ui.model().current].draft,
            "First 🍊\nSummarize the changes"
        );
        assert_eq!(ui.take_focus(), Some("draft"));
    }

    #[test]
    fn sidebar_shortcuts_use_current_rows_and_preserve_unclaimed_editor_keys() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let primary = |ch| Shortcut::character(ch, false, false);
        let revision = ui.revision();
        for key in ['c', 'v', 'z', 'a', '0'] {
            assert!(!ui.shortcut(primary(key), Some("draft")));
        }
        assert_eq!(revision, ui.revision());
        let order = ui.model().groups.flattened(ui.model().folds);
        for (index, digit) in ('1'..='9').enumerate() {
            assert!(ui.shortcut(primary(digit), Some("draft")));
            assert_eq!(ui.model().current, order[index]);
            assert_eq!(
                ui.node("threads").unwrap().selected,
                Some(ui.model().threads[&order[index]].key)
            );
        }
        assert!(ui.shortcut(Shortcut::character('}', true, false), Some("draft")));
        assert_eq!(ui.model().current, order[9]);
        for (key, expected) in [(ShortcutKey::Up, &order[8]), (ShortcutKey::Down, &order[9])] {
            assert!(ui.shortcut(
                Shortcut {
                    primary: true,
                    key,
                    shift: false,
                    alt: true
                },
                Some("filter")
            ));
            assert_eq!(&ui.model().current, expected);
        }
        ui.input("filter", Input::Edit("101: café".into()));
        assert!(!ui.shortcut(primary('2'), Some("filter")));
        assert!(ui.shortcut(primary('1'), Some("filter")));
        assert_eq!(ui.model().current, "thread-101");
        assert_eq!(ui.take_focus(), Some("draft"));
        for shortcut in [
            primary('n'),
            Shortcut::character('N', true, false),
            Shortcut::character('O', true, false),
        ] {
            assert!(ui.shortcut(shortcut, Some("draft")));
            assert!(ui.model().query.is_empty());
            assert_eq!(ui.take_focus(), Some("draft"));
        }
        assert_eq!(ui.model().threads.len(), 515);
    }

    #[test]
    fn sidebar_open_thread_shows_the_answering_model_below_its_project() {
        let snapshot = serde_json::json!({
            "current_model": "claude-sonnet-4-6",
            "threads": [
                {"id":"a","title":"Asked","project_name":"","model_id":"claude-opus-4-1","updated_at_ms":4102444800000_u64,"messages":[
                    {"role":"user","content":"Hi"},
                    {"role":"assistant","content":"Hello","model":"claude-sonnet-4-6"}
                ]},
                {"id":"b","title":"Empty","project_name":"","updated_at_ms":4102444700000_u64,"messages":[]}
            ],
            "active_thread_id": "a"
        });
        let model =
            snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
        let mut ui = Session::new(model, 1280., 640.);
        let row = |ui: &Session<Sidebar>, id: &str| {
            let rows = &ui.model().rows;
            let key = ui.model().threads[id].key;
            rows.items()[rows.position(key).unwrap()].clone()
        };
        let open = row(&ui, "a");
        assert!(open.emphasized);
        assert_eq!(open.footer.as_deref(), Some("Sonnet 4.6"));
        assert_eq!(open.footer_icon.map(|icon| icon.alt), Some("Claude"));
        assert!(!row(&ui, "b").emphasized && row(&ui, "b").footer.is_none());
        let key = ui.model().threads["b"].key;
        ui.dispatch(Action::Open(key));
        assert!(row(&ui, "b").emphasized);
        assert!(
            row(&ui, "b").footer.is_none(),
            "an empty thread has no model line"
        );
        let left = row(&ui, "a");
        assert!(!left.emphasized && left.footer.is_none());
    }

    #[test]
    fn sidebar_open_thread_shows_its_branch_before_the_model() {
        let snapshot = serde_json::json!({
            "current_model": "claude-sonnet-4-6",
            "threads": [
                {"id":"a","title":"Asked","project_name":"","model_id":"claude-sonnet-4-6","updated_at_ms":4102444800000_u64,"branch":"peel/sidebar","messages":[
                    {"role":"user","content":"Hi"},
                    {"role":"assistant","content":"Hello","model":"claude-sonnet-4-6"}
                ]},
                {"id":"b","title":"Fresh","project_name":"","model_id":"claude-opus-4-1","updated_at_ms":4102444700000_u64,"branch":"main","messages":[]},
                {"id":"c","title":"Blank","project_name":"","updated_at_ms":4102444600000_u64,"branch":" ","messages":[]}
            ],
            "active_thread_id": "a"
        });
        let model =
            snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
        let mut ui = Session::new(model, 1280., 640.);
        let row = |ui: &Session<Sidebar>, id: &str| {
            let rows = &ui.model().rows;
            let key = ui.model().threads[id].key;
            rows.items()[rows.position(key).unwrap()].clone()
        };
        let open = row(&ui, "a");
        assert_eq!(open.footer_lead.as_deref(), Some("peel/sidebar"));
        assert_eq!(open.footer_max, MODEL_LINE_MAX);
        assert_eq!(
            open.secondary_text().as_deref(),
            Some("No project, peel/sidebar, Claude, Sonnet 4.6")
        );
        assert!(row(&ui, "b").footer.is_none() && row(&ui, "b").footer_lead.is_none());
        let key = ui.model().threads["b"].key;
        ui.dispatch(Action::Open(key));
        let fresh = row(&ui, "b");
        assert_eq!(fresh.footer_lead.as_deref(), Some("main"));
        assert!(
            fresh.footer.is_some(),
            "a branch shows the model line before any reply"
        );
        let key = ui.model().threads["c"].key;
        ui.dispatch(Action::Open(key));
        assert!(
            row(&ui, "c").footer.is_none(),
            "a blank branch is no branch"
        );
        let quick = |ui: &Session<Sidebar>, id: &str| {
            row(ui, id)
                .actions
                .map(|actions| actions.iter().map(|a| a.key).collect::<Vec<_>>())
        };
        assert_eq!(quick(&ui, "a"), Some(vec!["snooze", "settle"]));
        assert_eq!(quick(&ui, "b"), Some(vec!["snooze", "settle"]));
        assert_eq!(
            quick(&ui, "c"),
            None,
            "a thread without work keeps its menu"
        );
        let key = ui.model().threads["a"].key;
        ui.dispatch(Action::Shelf(key, shelf::Change::Pin));
        assert_eq!(
            quick(&ui, "a"),
            None,
            "only active threads offer quick actions"
        );
    }

    #[test]
    fn sidebar_shortcuts_respect_saved_conditions_and_inherit_the_project() {
        let snapshot = serde_json::json!({
            "threads":[{"id":"t","project_name":"Peel","title":"Hi","messages":[]}],
            "keybinding_schema":1,
            "keybindings":[{"command":"chat.new", "key":"mod+r", "when":"composerFocus && composerDraft"}]
        });
        let model =
            snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
        let mut ui = Session::new(model, 1280., 640.);
        let new = Shortcut::character('r', false, false);
        assert!(!ui.shortcut(Shortcut::character('n', false, false), Some("draft")));
        assert!(!ui.shortcut(new, Some("draft")));
        ui.input("draft", Input::Edit("saved".into()));
        assert!(!ui.shortcut(new, Some("filter")));
        assert!(ui.shortcut(new, Some("draft")));
        assert_eq!(
            ui.model()
                .project_name(&ui.model().threads[&ui.model().current]),
            "Peel"
        );
        assert_eq!(ui.model().threads["t"].draft, "saved");
        assert!(ui.input("new", Input::Activate));
        assert!(ui.model().threads[&ui.model().current].project.is_none());
    }

    #[test]
    fn sidebar_new_thread_clears_search_focuses_and_keeps_both_drafts() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        ui.input("draft", Input::Edit("original".into()));
        ui.input("filter", Input::Edit("missing text".into()));
        assert!(ui.model().order().is_empty());
        assert!(ui.input("new", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.node("threads").unwrap().selected, Some(512));
        assert_eq!(ui.model().order().len(), 513);
        assert_eq!(ui.model().groups.active[0], ui.model().current);
        assert!(ui.model().query.is_empty());
        assert!(ui.node("hero").is_some());
        ui.input("draft", Input::Edit("new 🍊".into()));
        ui.input("threads", Input::Open(0));
        assert_eq!(ui.model().threads[&ui.model().current].draft, "original");
        ui.input("threads", Input::Open(512));
        assert_eq!(ui.model().threads[&ui.model().current].draft, "new 🍊");
        ui.resize(390., 844.);
        ui.input("back", Input::Activate);
        assert!(ui.input("new", Input::Activate));
        assert!(ui.node("threads").is_none());
        assert!(ui.model().threads[&ui.model().current].draft.is_empty());
        assert_eq!(ui.model().threads["local-512"].draft, "new 🍊");
    }

    #[test]
    fn sidebar_positions_the_empty_composer_inside_the_remaining_pane() {
        let mut ui = Session::new(native_sidebar(512), 1280., 900.);
        let draft = ui.node("draft").unwrap().bounds;
        assert_eq!((draft.x, draft.width), (397., 734.));
        let outer = ui
            .backgrounds()
            .iter()
            .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS)
            .unwrap();
        let inner = ui
            .backgrounds()
            .iter()
            .find(|b| b.radius == tokens::CHAT_COMPOSER_RADIUS - 1)
            .unwrap();
        assert_eq!(
            (outer.bounds.x, outer.bounds.width, outer.bounds.height),
            (396., 736., 101.)
        );
        assert_eq!(inner.bounds.width, outer.bounds.width - 2.);
        assert_eq!(inner.bounds.height, outer.bounds.height - 2.);
        assert_eq!(draft.y, outer.bounds.y + 1.);
        let bookmark = ui.node("stash").unwrap().bounds;
        assert_eq!(
            (bookmark.x, bookmark.width, bookmark.height),
            (outer.bounds.x + 12., 30., 24.)
        );
        assert_eq!(bookmark.y, draft.y + draft.height + 4.5);
        assert_eq!(
            bookmark.y + bookmark.height,
            outer.bounds.y + outer.bounds.height - 13. - 4.5
        );
        let send = ui.node("send").unwrap().bounds;
        assert_eq!((send.width, send.height), (32., 32.));
        assert_eq!(
            send.x + send.width,
            outer.bounds.x + outer.bounds.width - 13.
        );
        assert!(!ui.input("send", Input::Activate));
        assert_eq!(
            ui.node("hero").unwrap().control.name(),
            tokens::CHAT_HERO_GENERAL
        );
        let heading = ui.node("hero").unwrap().bounds;
        let choose = ui.node("choose").unwrap().bounds;
        assert_eq!(choose.y, heading.y + heading.height);
        assert_eq!(choose.height, 32.);
        assert_eq!(ui.model().rows.items()[0].trailing.as_deref(), Some("now"));
        assert_eq!(
            ui.model().rows.items()[0].detail.as_deref(),
            Some("No project")
        );
        assert!(ui.input("toggle", Input::Activate));
        assert_eq!(ui.node("draft").unwrap().bounds.x, 273.);
        assert!(ui.backgrounds().iter().all(|bg| bg.bounds.width != 248.));
        ui.resize(720., 480.);
        assert!(ui.input("toggle", Input::Activate));
        let draft = ui.node("draft").unwrap().bounds;
        assert_eq!((draft.x, draft.width), (261., 446.));
        assert_eq!(ui.backgrounds()[0].bounds.height, 480.);
    }

    #[test]
    fn sidebar_search_finds_folded_threads_and_opening_one_opens_its_shelf() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        assert!(ui.input("threads", Input::Open(folds::SETTLED)));
        assert!(!ui.model().folds.settled);
        assert!(ui.input("filter", Input::Edit(" 101: CAFÉ ".into())));
        assert!(ui.model().rows.position(folds::SETTLED).is_none());
        assert!(ui.input("threads", Input::Open(101)));
        assert!(ui.model().folds.settled);
        assert!(ui.input("filter", Input::Cancel));
        assert_eq!(ui.node("threads").unwrap().selected, Some(101));
        assert!(ui.model().rows.position(folds::SETTLED).is_some());
    }

    #[test]
    fn sidebar_multiline_drafts_use_composer_edits_and_separate_undo_domains() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let text = "- [x] café 🍊";
        assert!(ui.input("draft", Input::Edit(text.into())));
        let end = text.len();
        assert_eq!(
            ui.editor_command("draft", end..end, edit::Command::Enter),
            Some(end + 7..end + 7)
        );
        assert_eq!(
            ui.model().threads["thread-0"].draft,
            "- [x] café 🍊\n- [ ] "
        );
        assert!(ui.input("threads", Input::Open(101)));
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor {document_id: 101, value, ..} if value.is_empty())
        );
        assert!(ui.input("threads", Input::Open(0)));
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor {document_id: 0, value, ..} if value.ends_with("- [ ] "))
        );
    }

    #[test]
    fn sidebar_project_controls_fit_beside_navigation_at_small_widths() {
        let mut ui = Session::new(Sidebar::fixture(), 320., 640.);
        assert!(ui.input("threads", Input::Open(101)));
        for width in [
            320., 390., 560., 589., 590., 639., 640., 680., 768., 837., 838., 868., 1037., 1038.,
            1280.,
        ] {
            ui.resize(width, 640.);
            for key in [
                "title",
                "project-crumb",
                "details-toggle",
                "previous",
                "next",
            ] {
                let bounds = ui
                    .node(key)
                    .unwrap_or_else(|| panic!("missing {key} at {width}"))
                    .bounds;
                assert!(
                    bounds.width >= 30. && bounds.x + bounds.width <= width,
                    "{key} at {width}: {bounds:?}"
                );
            }
            assert!(ui.input("project-crumb", Input::Activate));
            assert!(ui.input("cancel-project", Input::Activate));
        }
    }

    #[test]
    fn sidebar_compact_navigation_retains_selection_across_rotation() {
        let mut ui = Session::new(Sidebar::fixture(), 390., 790.);
        assert_eq!(ui.node("threads").unwrap().bounds.width, 366.);
        assert!(ui.node("draft").is_none());
        assert!(ui.input("threads", Input::Open(101)));
        assert!(ui.node("threads").is_none());
        assert!(ui.input("draft", Input::Edit("draft".into())));
        ui.resize(1024., 768.);
        assert_eq!(ui.node("threads").unwrap().selected, Some(101));
        assert!(ui.node("threads").is_some());
        assert!(ui.node("draft").is_some());
        ui.resize(390., 460.);
        assert!(ui.node("reply").unwrap().bounds.height > 0.);
        assert!(ui.input("back", Input::Activate));
        assert_eq!(ui.node("threads").unwrap().selected, Some(101));
        assert_eq!(ui.model().threads["thread-101"].draft, "draft");
    }

    #[test]
    fn sidebar_order_matches_shared_keyboard_navigation_for_every_fold() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        for (toggle, count, headers) in [
            (folds::SETTLED, 384, ["Snoozed (128) ▾", "Settled (128) ▸"]),
            (folds::SNOOZED, 256, ["Snoozed (128) ▸", "Settled (128) ▸"]),
            (folds::SETTLED, 384, ["Snoozed (128) ▸", "Settled (128) ▾"]),
            (folds::SNOOZED, 512, ["Snoozed (128) ▾", "Settled (128) ▾"]),
        ] {
            assert!(ui.input("threads", Input::Open(toggle)));
            let m = ui.model();
            let ids: Vec<_> = m
                .thread_rows()
                .map(|row| format!("thread-{}", row.id))
                .collect();
            assert_eq!(ids.len(), count);
            assert_eq!(ids, m.groups.flattened(m.folds));
            let shown: Vec<_> = m
                .rows
                .items()
                .iter()
                .filter(|row| row.is_disclosure())
                .map(|row| row.primary_text().replace("  ", " "))
                .collect();
            assert_eq!(shown, headers);
        }
    }

    #[test]
    fn sidebar_search_never_selects_an_unopened_match_by_default() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let selected = |ui: &Session<Sidebar>| ui.node("threads").unwrap().selected;
        assert_eq!(selected(&ui), Some(0));
        assert!(ui.input("filter", Input::Edit("thread 10".into())));
        assert_eq!(ui.model().current, "thread-0");
        assert_eq!(selected(&ui), None);
        assert!(ui.input("filter", Input::Down));
        assert_eq!(selected(&ui), Some(10));
        assert!(ui.input("filter", Input::Down));
        assert_eq!(selected(&ui), Some(100));
        assert!(ui.input("draft", Input::Edit("still thread zero".into())));
        assert_eq!(selected(&ui), Some(100));
        assert!(ui.input("filter", Input::Edit("thread 100".into())));
        assert_eq!(selected(&ui), None);
        assert!(ui.input("filter", Input::Activate));
        assert_eq!(ui.model().current, "thread-100");
        assert_eq!(selected(&ui), Some(100));
        assert!(ui.input("filter", Input::Edit("thread 101".into())));
        assert_eq!(selected(&ui), None);
        assert!(ui.input("threads", Input::Open(101)));
        assert_eq!(ui.model().current, "thread-101");
        assert!(ui.input("filter", Input::Edit("no results".into())));
        assert!(!ui.input("filter", Input::Activate));
        assert!(ui.input("filter", Input::Cancel));
        assert_eq!(selected(&ui), Some(101));
        assert_eq!(ui.model().threads["thread-0"].draft, "still thread zero");
    }

    #[test]
    fn sidebar_drafts_follow_thread_identity_through_filtering_and_folding() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        assert!(ui.input("filter", Input::Edit("101: CAFÉ".into())));
        assert!(ui.find(Role::Label, "1 visible thread").is_some());
        assert!(ui.input("filter", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.model().current, "thread-101");
        let rows = ui.model().rows.clone();
        ui.input("draft", Input::Edit("draft".into()));
        assert!(
            !ui.model().rows.same_snapshot(&rows),
            "a first draft offers Discard draft"
        );
        let rows = ui.model().rows.clone();
        ui.input("draft", Input::Edit("draft 🍊".into()));
        assert!(ui.model().rows.same_snapshot(&rows));
        ui.input("filter", Input::Cancel);
        ui.input("threads", Input::Open(crate::folds::SETTLED));
        assert!(!ui.input("threads", Input::Open(101)));
        ui.input("threads", Input::Open(0));
        assert!(ui.model().threads["thread-0"].draft.is_empty());
        ui.input("threads", Input::Open(crate::folds::SETTLED));
        assert!(ui.input("threads", Input::Open(101)));
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor {value, ..} if value == "draft 🍊")
        );
    }
}

#[cfg(test)]
mod dock_tests {
    use super::*;

    #[test]
    fn dock_local_usage_drops_stale_periods_and_retries_without_rereading_on_sort() {
        use bruhs_models::agent_extensions::{UsageDashboardReport, UsageTotal};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let mut model = Sidebar::fixture();
        let attempts = AtomicUsize::new(0);
        model.dock.usage.load = Some(Arc::new(move |request| {
            let days = request.period.days.unwrap();
            if days == 7 && attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err("locked".into());
            }
            let mut data = UsageDashboardReport::default();
            data.report.by_model.insert(
                format!("model-{days}"),
                UsageTotal {
                    turns: 2,
                    input: 500,
                    output: 42,
                    ..Default::default()
                },
            );
            data.local_unpriced_models.insert("other".into());
            data.notices.push("Partial history".into());
            Ok(data)
        }));
        let mut ui = Session::new(model, 390., 720.);
        assert!(ui.input("usage", Input::Activate));
        assert!(ui.node("usage-loading").is_some());
        let stale = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.input("usage-week", Input::Activate));
        assert!(!ui.complete(stale));
        let failure = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(failure));
        assert!(ui.node("usage-error").is_some());
        assert!(ui.input("usage-refresh", Input::Activate));
        let data = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(data));
        let read = |ui: &Session<Sidebar>| match &ui.node("usage-body").unwrap().control {
            Control::Document { text, .. } => text.text(),
            _ => panic!("usage document"),
        };
        let text = read(&ui);
        for fragment in ["model-7", "542 tokens", "Partial history", "other"] {
            assert!(text.contains(fragment), "{text}");
        }
        assert!(ui.input("usage-cost", Input::Activate));
        assert_ne!(read(&ui), text);
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("usage-quarter", Input::Activate));
        let closing = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.input("usage-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("usage"));
        assert!(!ui.complete(closing));
    }

    #[test]
    fn dock_keyboard_switch_and_settings_keep_the_current_draft() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
        ui.input("draft", Input::Edit("keep 🍊".into()));
        let current = ui.model().current.clone();
        let buttons = if cfg!(target_os = "macos") {
            [
                ("apps", 8., 159.),
                ("usage", 173., 32.),
                ("settings", 207., 32.),
            ]
        } else {
            [
                ("apps", 8., 71.),
                ("usage", 85., 68.),
                ("settings", 155., 84.),
            ]
        };
        for (key, x, width) in buttons {
            let frame = ui
                .node(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .bounds;
            assert_eq!(
                (frame.x, frame.y, frame.width, frame.height),
                (x, 860., width, 32.)
            );
        }
        assert!(ui.input("apps", Input::Activate));
        assert_eq!(ui.take_focus(), Some("apps-list"));
        assert!(ui.input("apps-list", Input::Cancel));
        assert_eq!(ui.take_focus(), Some("apps"));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Down));
        assert!(ui.input("apps-list", Input::Activate));
        assert!(ui.node("draft").is_none());
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.node("task-title").is_some());
        assert!(ui.input("task-title", Input::Edit("Review 🍊".into())));
        assert!(ui.input("task-title", Input::Activate));
        assert!(ui.input("task-list", Input::Check(0, true)));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Up));
        assert!(ui.input("apps-list", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        let width = ui.node("draft").unwrap().bounds.width;
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("width-full", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.node("draft").unwrap().bounds.width > width);
        assert_eq!(ui.model().current, current);
        assert_eq!(ui.model().threads[&current].draft, "keep 🍊");
    }
}
