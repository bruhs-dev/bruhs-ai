use super::*;
mod cards;
mod checkout;
mod dates;
pub(crate) use checkout::{Checkout, CheckoutList};
mod details;
mod due;
pub(super) use due::month_grid;
mod form;
pub(crate) mod handoff;
#[cfg(test)]
mod list_tests;
mod mode;
mod panel;
mod planning;
mod projects;
#[cfg(test)]
mod records;
mod removal;
mod source;
mod view;
use bruhs_models::{
    EpochMs, Priority, TaskViewMode, Uuid, WorkItemPlanning, WorkItemSource,
    WorkItemStatus as Status,
};
use peel::input;
pub(crate) use projects::Project;
use projects::{Picker, Projects};
use removal::{Confirmation, Remove};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Task {
    pub id: String,
    pub title: String,
    pub(crate) project_id: Option<String>,
    pub(crate) description: Option<String>,
    pub status: String,
    pub(crate) priority: String,
    pub(crate) due_date: Option<String>,
    #[serde(default)]
    pub(crate) planning: WorkItemPlanning,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) source: Option<WorkItemSource>,
    #[serde(deserialize_with = "bruhs_models::time::deserialize_legacy")]
    pub updated_at: EpochMs,
}

impl Task {
    pub(super) fn planning_record(&self) -> bruhs_models::WorkItem {
        bruhs_models::WorkItem {
            id: self.id.clone(),
            project_id: self.project_id.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            status: self.status(),
            priority: self.priority.parse().unwrap_or(Priority::None),
            due_date: self.due_date.clone(),
            planning: self.planning.clone(),
            source: self.source.clone(),
            created_at: 0,
            updated_at: self.updated_at.as_millis(),
        }
    }

    pub(super) fn status(&self) -> Status {
        self.status.parse().unwrap_or(Status::Backlog)
    }
    pub(super) fn unscheduled(&self) -> bool {
        !self.status().is_completed() && self.planning.time_block_event_ids.is_empty()
    }
    fn next(&self) -> Option<Self> {
        let due = bruhs_models::next_recurrence_date(
            self.due_date.as_deref()?,
            self.planning.recurrence?,
        )?;
        let mut next = self.clone();
        next.id = Uuid::new_v4().to_string();
        next.status = Status::Todo.as_str().into();
        next.due_date = Some(due);
        next.planning.time_block_event_ids.clear();
        Some(next)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Overdue,
    Waiting,
}
impl Filter {
    fn name(self) -> &'static str {
        match self {
            Self::All => "All tasks",
            Self::Overdue => "Overdue",
            Self::Waiting => "Waiting on",
        }
    }
}

#[derive(Default)]
struct Counts {
    open: usize,
    dated: bool,
    overdue: usize,
    waiting: usize,
}

impl Counts {
    fn record(&mut self, task: &Task, completed: bool, today: &str, filter: Filter) -> bool {
        let overdue = bruhs_models::task_is_overdue(completed, task.due_date.as_deref(), today);
        let waiting = bruhs_models::task_is_waiting(completed, &task.planning);
        self.dated |= task.due_date.is_some();
        self.open += usize::from(!completed);
        self.overdue += usize::from(overdue);
        self.waiting += usize::from(waiting);
        match filter {
            Filter::All => true,
            Filter::Overdue => overdue,
            Filter::Waiting => waiting,
        }
    }

    fn count(&self, filter: Filter) -> usize {
        match filter {
            Filter::All => self.open,
            Filter::Overdue => self.overdue,
            Filter::Waiting => self.waiting,
        }
    }
}
#[derive(Clone)]
pub(crate) enum Edit {
    Midnight,
    Remove(Remove),
    AddProject,
    Scope(u64),
    PickProject(Picker),
    ClosePicker,
    Assign(u64),
    View(Filter),
    Mode(TaskViewMode),
    OpenMode,
    ChooseMode(u64, Option<TaskViewMode>),
    New(Status, Key),
    Field(form::Field),
    Detail(details::Change),
    Date(due::Command),
    Create,
    Filter(String),
    HideDone,
    Select(u64),
    Source(source::Change),
    Reveal(u64),
    Set(u64, Status),
    Drop(u64, Status),
    Handoff(handoff::Change),
}

fn edit(value: Edit) -> Action {
    action(Event::Task(value))
}

#[derive(Default)]
pub(crate) struct Board {
    keys: Keys,
    source: Option<Arc<source::Preview>>,
    source_loading: bool,
    confirmation: Option<Confirmation>,
    planning: Option<planning::Sheet>,
    next_dependency: u64,
    menu: Option<panel::OpenMenu>,
    mode_menu: Option<(u64, Option<Rect>)>,
    compact_mode: bool,
    title_width: u16,
    day: Option<bruhs_ui::calendar::Date>,
    row_palette: Option<bruhs_ui::tokens::Palette>,
    docked: bool,
    detail_only: bool,
    inline_planning: bool,
    pub items: Arc<Vec<Arc<Task>>>,
    rows: Rows,
    title_rows: Rows,
    columns: Option<[Rows; 4]>,
    projects: Projects,
    form: Option<form::Form>,
    date: Option<due::Picker>,
    editor_id: u64,
    filter: String,
    view: Filter,
    hide_done: bool,
    counts: Counts,
    selected: Option<u64>,
    pub(crate) handoff: handoff::Handoff,
    handoff_room: bool,
    panel_width: u16,
    handoff_fit: Option<(u64, u64, f64)>,
}

const SIDEBAR_ICON_GAP: u16 = 6;
const PROJECTS_HEADING: u16 = 32;
const HEADING_DROP: u16 = if cfg!(target_os = "macos") { 0 } else { 9 };
const EMPTY_ACTION_GAP: u16 = 6;
const EMPTY_COLUMN_DROP: u16 = 27;
const EMPTY_COLUMN_GAP: u16 = 5;
const CARDS_DROP: u16 = 7;
const MODES_WIDTH: u16 = 130;
const HIDE_WIDTH: u16 = 96;

fn sidebar_item(
    key: Key,
    title: impl Into<peel::Caption>,
    icon: &str,
    action: Action,
    selected: bool,
) -> View<Action> {
    let theme = appearance::theme();
    appearance::controls()
        .sidebar_action(key, title, icon, action, selected)
        .control_style(ControlStyle {
            text: theme.body,
            leading: true,
            svg: Some(appearance::icon(icon, "").bytes),
            svg_spacing: SIDEBAR_ICON_GAP,
            text_padding: Some((8, 0)),
            ..Default::default()
        })
}

fn counted_item(
    (key, title, icon): (Key, &str, &str),
    action: Action,
    selected: bool,
    count: usize,
) -> View<Action> {
    let appkit = cfg!(target_os = "macos");
    if count == 0 {
        return sidebar_item(key, title, icon, action, selected);
    }
    let shown = if appkit {
        title.to_owned()
    } else {
        format!("{title}  {count}")
    };
    let theme = appearance::theme();
    let caption = peel::TextStyle {
        size: 12,
        foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[3])),
        ..theme.body
    };
    sidebar_item(key, shown, icon, action, selected).control_style(ControlStyle {
        text: theme.body,
        leading: true,
        svg: Some(appearance::icon(icon, "").bytes),
        svg_spacing: SIDEBAR_ICON_GAP,
        text_padding: Some((8, 0)),
        accessibility_label: Some(format!("{title}, {count}")),
        trailing_caption: appkit.then(|| (count.to_string(), caption)),
        ..Default::default()
    })
}

const NEW_KEYS: [Key; 4] = [
    "board-new-backlog",
    "board-new-todo",
    "board-new-progress",
    "board-new-done",
];
const EMPTY_KEYS: [Key; 4] = [
    "empty-backlog",
    "empty-todo",
    "empty-progress",
    "empty-done",
];
const COLUMN_KEYS: [Key; 4] = [
    "board-backlog",
    "board-todo",
    "board-progress",
    "board-done",
];
const HEADINGS: [Key; 4] = [
    "board-backlog-title",
    "board-todo-title",
    "board-progress-title",
    "board-done-title",
];

impl Board {
    pub(crate) fn calendar_open(&self) -> bool {
        self.date.is_some()
    }

    pub(super) fn editing(&self) -> bool {
        self.date.is_some()
            || self.mode_menu.is_some()
            || self.planning.is_some()
            || self.form.is_some()
            || self.projects.picker.is_some()
            || self.confirmation.is_some()
            || (self.menu.is_some()
                && self
                    .selected
                    .and_then(|key| self.keys.index(key))
                    .and_then(|index| self.items.get(index))
                    .is_some())
    }
    pub fn saved_projects(&self) -> Arc<Vec<Project>> {
        self.projects.records.clone()
    }
    pub fn load(
        &mut self,
        checkouts: Arc<CheckoutList>,
        projects: Arc<Vec<Project>>,
        items: Arc<Vec<Arc<Task>>>,
        mode: TaskViewMode,
    ) -> std::io::Result<()> {
        let mut ids = std::collections::HashSet::new();
        for id in projects.iter().map(|p| &p.id) {
            if id.trim().is_empty() || !ids.insert(id) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Invalid task project ID",
                ));
            }
        }
        ids.clear();
        for task in items.iter() {
            if task.id.trim().is_empty() || !ids.insert(&task.id) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Invalid task ID",
                ));
            }
        }
        self.projects.linked_ids = checkouts
            .entries
            .iter()
            .map(|e| e.project_id.clone())
            .collect();
        self.projects.checkouts = checkouts;
        self.projects.records = projects;
        self.items = items;
        self.projects.refresh(&self.items);
        self.set_mode(mode);
        Ok(())
    }
    pub fn mode(&self) -> TaskViewMode {
        if self.columns.is_some() {
            TaskViewMode::Board
        } else {
            TaskViewMode::List
        }
    }
    fn set_mode(&mut self, mode: TaskViewMode) {
        self.columns = (mode == TaskViewMode::Board).then(Default::default);
        self.refresh();
    }
    fn visible_in(&self, key: u64) -> Option<Key> {
        if let Some(columns) = &self.columns {
            let index = columns
                .iter()
                .position(|column| column.position(key).is_some())?;
            Some(COLUMN_KEYS[index])
        } else {
            self.rows.position(key).map(|_| "task-list")
        }
    }

    fn target(&self) -> Key {
        let Some(columns) = &self.columns else {
            return "task-list";
        };
        self.selected
            .and_then(|id| columns.iter().position(|c| c.position(id).is_some()))
            .or_else(|| columns.iter().position(|c| !c.items().is_empty()))
            .map_or("board-todo", |i| COLUMN_KEYS[i])
    }

    pub(super) fn reveal(&mut self, index: u64, cx: &mut Context<Action>) {
        let index = usize::try_from(index).expect("task index");
        self.filter.clear();
        self.view = Filter::All;
        self.hide_done = false;
        self.projects.selected = self.items[index].project_id.clone();
        self.refresh();
        let key = self.keys.values[index];
        self.selected = Some(key);
        if self.columns.is_some() && self.items[index].status() == Status::Canceled {
            cx.focus("task-todo");
            return;
        }
        let target = self.target();
        cx.select(target, key);
        cx.focus(target);
    }

    pub(crate) fn sidebar(&self) -> View<Action> {
        let theme = appearance::theme();
        let mut body = vec![];
        for (key, filter, path) in [
            ("task-all", Filter::All, icons::LIST_CHECKS),
            ("task-overdue", Filter::Overdue, icons::ALERT_TRIANGLE),
            ("task-waiting", Filter::Waiting, icons::CLOCK),
        ] {
            body.push(counted_item(
                (key, filter.name(), path),
                edit(Edit::View(filter)),
                filter == self.view && self.projects.selected.is_none(),
                self.counts.count(filter),
            ));
        }
        body.push(spacer().height(8));
        body.push(
            row([
                spacer().width(5),
                row([
                    column([
                        spacer().height(HEADING_DROP),
                        label("task-projects-heading", "Projects")
                            .control_style(ControlStyle {
                                text: appearance::small_label(),
                                line_height: cfg!(target_os = "macos")
                                    .then_some(f64::from(PROJECTS_HEADING)),
                                ..Default::default()
                            })
                            .height(PROJECTS_HEADING - HEADING_DROP),
                    ])
                    .gap(0)
                    .height(PROJECTS_HEADING)
                    .width(64),
                    spacer().height(1).background(appearance::overlay(
                        appearance::sidebar(),
                        peel::Rgb::from_hex(appearance::prose().palette.surface[2]),
                        80,
                    )),
                ])
                .center_items()
                .gap(8),
            ])
            .gap(0)
            .center_items()
            .height(PROJECTS_HEADING),
        );
        let count = self.projects.records.len();
        if count > 0 {
            let list = self.projects.list();
            body.push(if count <= 3 {
                list.height(36 * u16::try_from(count).expect("short project list"))
            } else {
                list
            });
        }
        body.push(sidebar_item(
            "task-folder",
            "Choose project folder…",
            icons::FOLDER,
            Action::Projects,
            false,
        ));
        body.push(
            button("task-new-project", "New project", edit(Edit::AddProject))
                .height(32)
                .control_style(ControlStyle {
                    leading: true,
                    svg: Some(appearance::icon(icons::PLUS, "").bytes),
                    svg_spacing: SIDEBAR_ICON_GAP,
                    text: peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[3])),
                        ..theme.body
                    },
                    text_padding: Some((8, 0)),
                    ..Default::default()
                }),
        );
        if count <= 3 {
            body.push(spacer());
        }
        if self.projects.picker.is_none() {
            body.push(
                sidebar_item(
                    "tasks-chat",
                    "Chat",
                    icons::MESSAGE_SQUARE,
                    action(Event::Chat),
                    false,
                )
                .height(30),
            );
        }
        column(body).gap(2)
    }
    pub(super) fn refresh(&mut self) {
        if cfg!(target_os = "macos") {
            self.row_palette = Some(appearance::prose().palette);
        }
        let day = self.today();
        let today = day.to_string();
        let mut counts = Counts::default();
        let query = self.filter.trim().to_lowercase();
        self.keys.extend(self.items.len());
        let mut groups: Option<[Vec<Item>; 4]> = self.columns.as_ref().map(|_| Default::default());
        let rows = self
            .keys
            .values
            .iter()
            .copied()
            .zip(self.items.iter())
            .filter_map(|(id, task)| {
                let status = task.status();
                if !counts.record(task, status.is_completed(), &today, self.view)
                    || self.projects.selected.is_some() && task.project_id != self.projects.selected
                    || (self.hide_done && status.is_completed())
                    || (!query.is_empty()
                        && !task.title.to_lowercase().contains(&query)
                        && !task
                            .description
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&query))
                {
                    return None;
                }
                let mut detail = status.label().to_owned();
                if let Some(due) = &task.due_date {
                    detail.push_str(", due ");
                    detail.push_str(due);
                }
                let mut row = Item::new(id, task.title.as_str())
                    .checked(status.is_completed())
                    .detail(detail);
                let priority = task.priority.parse::<Priority>().unwrap_or(Priority::None);
                if let Some(groups) = &mut groups {
                    if let Some(i) = Status::board_columns().iter().position(|s| *s == status) {
                        groups[i].push(cards::card(&row, priority, task.due_date.as_deref()));
                    }
                }
                if priority != Priority::None {
                    row = row.trailing(priority.label());
                }
                if cfg!(target_os = "macos") && groups.is_none() {
                    row.check_label = Some(row.display_text(", ").as_ref().into());
                    row.detail = task.due_date.as_deref().map(Into::into);
                    row = row.indent(cards::CHECK_INDENT);
                }
                Some(row)
            });
        let rows = Rows::new(rows).expect("distinct task indices");
        self.rows = if cfg!(target_os = "macos") && self.columns.is_none() {
            let desktop = appearance::Desktop::current();
            self.title_rows = rows
                .clone()
                .with_cells(cards::ROW_HEIGHT, move |item, theme| {
                    let _appearance = desktop.enter();
                    cards::title_row(item, theme)
                })
                .with_selection(cards::selection(appearance::theme()));
            rows.with_cells(cards::ROW_HEIGHT, move |item, theme| {
                let _appearance = desktop.enter();
                cards::list_row(item, theme, day)
            })
            .with_selection(cards::selection(appearance::theme()))
        } else {
            self.title_rows = Rows::default();
            rows
        };
        self.counts = counts;
        self.columns =
            groups.map(|g| g.map(|items| cards::column_rows(items, self.title_width, day)));
        self.selected = self.selected.filter(|id| self.keys.index(*id).is_some());
    }
}

impl Sidebar {
    pub(crate) fn open_task_create(&mut self, cx: &mut Context<Action>) {
        if self.dock.open() {
            return;
        }
        self.show_tasks(cx);
        self.edit_task(Edit::New(Status::Backlog, "task-new"), cx);
    }

    pub(super) fn open_project_record(
        &mut self,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        let projects = &self.dock.board.projects;
        let mut choices = projects
            .records
            .iter()
            .zip(&projects.keys.values)
            .filter(|(project, _)| project.id == id);
        let (_, &key) = choices
            .next()
            .ok_or("This project is no longer available.")?;
        if choices.next().is_some() {
            return Err("Multiple projects have this ID.".into());
        }
        self.show_tasks(cx);
        self.edit_task(Edit::Scope(key), cx);
        Ok(())
    }

    pub(super) fn open_task_record(
        &mut self,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        if self.dock.open() {
            return Err("Finish the current edit before opening a task.".into());
        }
        let mut matches = self
            .dock
            .board
            .items
            .iter()
            .enumerate()
            .filter(|(_, task)| task.id == id);
        let (index, _) = matches.next().ok_or("This task is no longer available.")?;
        if matches.next().is_some() {
            return Err("Multiple tasks have this ID. Open Tasks to choose one.".into());
        }
        self.show_task_by_index(u64::try_from(index).expect("task index"), cx);
        cx.focus("task-detail-title");
        Ok(())
    }

    pub(super) fn edit_task(&mut self, event: Edit, cx: &mut Context<Action>) {
        if self.dock.page != Page::Tasks && !matches!(event, Edit::Handoff(_)) {
            return;
        }
        let board = &mut self.dock.board;
        if board.mode_menu.is_some() && !matches!(event, Edit::ChooseMode(..) | Edit::Midnight) {
            return;
        }
        let start = board.items.len();
        let dragged = match &event {
            Edit::Drop(key, _) => Some(*key),
            _ => None,
        };
        let from = match event {
            Edit::Midnight => return self.arm_task_dates(cx),
            Edit::Handoff(change) => return self.handoff(change, cx),
            Edit::Date(cmd) => return self.due_date(cmd, cx),
            Edit::Detail(change) => return self.change_task(change, cx),
            Edit::Remove(action) => return self.remove_work(action, cx),
            Edit::OpenMode => {
                if board.compact_mode && !board.editing() {
                    board.editor_id += 1;
                    board.mode_menu = Some((board.editor_id, cx.button_anchor()));
                    cx.focus("task-mode-options");
                }
                return;
            }
            Edit::ChooseMode(revision, choice) => {
                if board
                    .mode_menu
                    .is_none_or(|(current, _)| current != revision)
                {
                    return;
                }
                board.mode_menu = None;
                cx.focus(if board.compact_mode {
                    "task-mode-menu"
                } else if choice.unwrap_or_else(|| board.mode()) == TaskViewMode::List {
                    "task-mode-list"
                } else {
                    "task-mode-board"
                });
                if let Some(mode) = choice {
                    self.edit_task(Edit::Mode(mode), cx);
                }
                return;
            }
            Edit::Mode(mode) => {
                if board.mode() != mode {
                    board.set_mode(mode);
                    if let Some(copy) = &mut self.workspace_copy {
                        copy.save_task_mode(mode, cx);
                    }
                    self.schedule_checkpoint(cx, false);
                }
                return;
            }
            Edit::PickProject(picker) => {
                board.projects.picker = Some(picker);
                cx.focus(match picker {
                    Picker::Scope => "task-all",
                    _ => "task-project-options",
                });
                return;
            }
            Edit::ClosePicker => {
                board.close_picker(cx);
                return;
            }
            Edit::Assign(option) => {
                let project_id = if option == 0 {
                    None
                } else {
                    let Some(id) = board.projects.id(option - 1) else {
                        return;
                    };
                    Some(id.to_owned())
                };
                let picker = board.projects.picker;
                board.close_picker(cx);
                match picker {
                    Some(Picker::New) => {
                        if let Some(form) = board.form.as_mut() {
                            form.project_id = project_id;
                        }
                        return;
                    }
                    Some(Picker::Detail(key)) if board.selected == Some(key) => {
                        let i = board.keys.index(key).expect("selected task");
                        if board.items[i].project_id == project_id {
                            return;
                        }
                        let task = Arc::make_mut(&mut Arc::make_mut(&mut board.items)[i]);
                        task.project_id = project_id;
                        task.updated_at = EpochMs::now();
                        i
                    }
                    _ => return,
                }
            }
            Edit::AddProject | Edit::Scope(_) | Edit::View(_) => {
                let (view, project) = match event {
                    Edit::AddProject => {
                        let id = Uuid::new_v4().to_string();
                        let projects = Arc::make_mut(&mut board.projects.records);
                        let project = Project {
                            id: id.clone(),
                            name: format!("Project {}", projects.len() + 1),
                        };
                        if let Some(copy) = &mut self.workspace_copy {
                            copy.add_task_project(projects.len(), project.clone());
                        }
                        projects.push(project);
                        board.projects.refresh(&board.items);
                        (Filter::All, Some(id))
                    }
                    Edit::Scope(key) => {
                        let Some(id) = board.projects.id(key) else {
                            return;
                        };
                        (Filter::All, Some(id.to_owned()))
                    }
                    Edit::View(view) => (view, None),
                    _ => unreachable!(),
                };
                board.close_picker(cx);
                if let Some(copy) = &mut self.workspace_copy {
                    copy.save_task_project(
                        project.clone(),
                        board.folder_for(project.as_deref()),
                        cx,
                    );
                }
                board.projects.selected = project;
                board.view = view;
                board.filter.clear();
                board.refresh();
                if matches!(event, Edit::AddProject) {
                    self.schedule_checkpoint(cx, false);
                }
                return;
            }
            Edit::New(status, origin) => {
                if !board.editing() {
                    board.editor_id += 1;
                    board.form = Some(form::Form::new(
                        status,
                        origin,
                        board.projects.selected.clone(),
                    ));
                    cx.focus("task-title");
                }
                return;
            }
            Edit::Field(change) => {
                board.update_form(change, cx);
                return;
            }
            Edit::Filter(query) => {
                board.filter = query;
                board.refresh();
                return;
            }
            Edit::HideDone => {
                board.hide_done = !board.hide_done;
                board.refresh();
                return;
            }
            Edit::Reveal(key) => return self.reveal_open_task(key, cx),
            Edit::Source(change) => return self.task_source(change, cx),
            Edit::Select(key) => {
                if board.rows.position(key).is_some() {
                    board.selected = if board.selected == Some(key) {
                        None
                    } else {
                        Some(key)
                    };
                    self.read_task_source(cx);
                }
                return;
            }
            Edit::Create => {
                let Some(form) = &mut board.form else { return };
                let Some(task) = form.task() else {
                    cx.focus("task-title");
                    return;
                };
                Arc::make_mut(&mut board.items).push(Arc::new(task));
                board.form = None;
                board.filter.clear();
                cx.focus("task-new");
                start
            }
            Edit::Set(key, status) | Edit::Drop(key, status) => {
                if board.visible_in(key).is_none()
                    && (dragged.is_some() || board.selected != Some(key))
                {
                    return;
                }
                let i = board.keys.index(key).expect("visible or selected task");
                if board.items[i].status() == status {
                    return;
                }
                let items = Arc::make_mut(&mut board.items);
                let task = Arc::make_mut(&mut items[i]);
                task.updated_at = EpochMs::now();
                task.status = status.as_str().into();
                if dragged.is_none() && status == Status::Done {
                    if let Some(next) = task.next() {
                        items.push(Arc::new(next));
                    }
                }
                i
            }
        };
        let dated = board.counts.dated;
        board.projects.refresh(&board.items);
        board.refresh();
        if let Some(key) = board.selected {
            if let Some(target) = board.visible_in(key) {
                cx.select(target, key);
                if cfg!(target_os = "macos") && dragged == Some(key) {
                    cx.focus(target);
                }
            }
        }
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_tasks(from, start, &board.items, cx);
        }
        if dated != board.counts.dated {
            self.arm_task_dates(cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}
