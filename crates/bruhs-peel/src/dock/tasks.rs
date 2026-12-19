use super::*;
mod cards;
mod checkout;
pub(crate) use checkout::{Checkout, CheckoutList};
mod details;
mod due;
mod form;
pub(crate) mod handoff;
mod panel;
mod planning;
mod projects;
#[cfg(test)]
mod records;
mod removal;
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
    source: Option<WorkItemSource>,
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

    fn status(&self) -> Status {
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
    overdue: usize,
    waiting: usize,
}

impl Counts {
    fn record(&mut self, task: &Task, completed: bool, today: &str, filter: Filter) -> bool {
        let overdue = bruhs_models::task_is_overdue(completed, task.due_date.as_deref(), today);
        let waiting = bruhs_models::task_is_waiting(completed, &task.planning);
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
    Remove(Remove),
    AddProject,
    Scope(u64),
    PickProject(Picker),
    ClosePicker,
    Assign(u64),
    View(Filter),
    Mode(TaskViewMode),
    New(Status, Key),
    Field(form::Field),
    Detail(details::Change),
    Date(due::Command),
    Create,
    Filter(String),
    HideDone,
    Select(u64),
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
    confirmation: Option<Confirmation>,
    planning: Option<planning::Sheet>,
    menu: Option<panel::OpenMenu>,
    docked: bool,
    inline_planning: bool,
    pub items: Arc<Vec<Arc<Task>>>,
    rows: Rows,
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
    handoff_fit: Option<(u64, u64, f64)>,
}

const SIDEBAR_ICON_GAP: u16 = 6;
const HEADING_DROP: u16 = 9;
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
                        label("task-projects-heading", "Projects").control_style(ControlStyle {
                            text: appearance::small_label(),
                            ..Default::default()
                        }),
                    ])
                    .gap(0)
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
            .height(32),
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
    fn refresh(&mut self) {
        let today = bruhs_ui::calendar::now().date().to_string();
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
            rows.with_cells(cards::ROW_HEIGHT, cards::list_row)
                .with_selection(cards::selection(appearance::theme()))
        } else {
            rows
        };
        self.counts = counts;
        self.columns = groups.map(|g| g.map(cards::column_rows));
        self.selected = self.selected.filter(|id| self.rows.position(*id).is_some());
    }
}

impl Sidebar {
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
        self.show_tasks(cx);
        self.dock
            .board
            .reveal(u64::try_from(index).expect("task index"), cx);
        cx.focus("task-detail-title");
        Ok(())
    }

    pub(super) fn edit_task(&mut self, event: Edit, cx: &mut Context<Action>) {
        if self.dock.page != Page::Tasks && !matches!(event, Edit::Handoff(_)) {
            return;
        }
        let board = &mut self.dock.board;
        let start = board.items.len();
        let mut filtered_detail = None;
        let dragged = matches!(event, Edit::Drop(..));
        let from = match event {
            Edit::Handoff(change) => return self.handoff(change, cx),
            Edit::Date(cmd) => return self.due_date(cmd, cx),
            Edit::Detail(change) => return self.change_task(change, cx),
            Edit::Remove(action) => return self.remove_work(action, cx),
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
                        if board.projects.selected.is_some() {
                            cx.focus("task-new");
                        }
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
            Edit::Select(key) => {
                if board.rows.position(key).is_some() {
                    board.selected = if board.selected == Some(key) {
                        None
                    } else {
                        Some(key)
                    };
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
                if board.rows.position(key).is_none() {
                    if dragged || board.selected != Some(key) {
                        return;
                    }
                    filtered_detail = Some(key);
                }
                let i = board.keys.index(key).expect("visible or selected task");
                if board.items[i].status() == status {
                    return;
                }
                let items = Arc::make_mut(&mut board.items);
                let task = Arc::make_mut(&mut items[i]);
                task.updated_at = EpochMs::now();
                task.status = status.as_str().into();
                if !dragged && status == Status::Done {
                    if let Some(next) = task.next() {
                        items.push(Arc::new(next));
                    }
                }
                i
            }
        };
        board.projects.refresh(&board.items);
        board.refresh();
        if let Some(key) = filtered_detail {
            board.selected = Some(key);
        } else if let Some(key) = board.selected {
            if board.columns.is_none()
                || board.items[board.keys.index(key).expect("task index")].status()
                    != Status::Canceled
            {
                cx.select(board.target(), key);
            }
        }
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_tasks(from, start, &board.items, cx);
        }
        self.schedule_checkpoint(cx, false);
    }

    fn task_pane_width(&self, bounds: Rect) -> f64 {
        if self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT {
            bounds.width - f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
        } else {
            bounds.width
        }
    }

    pub(crate) fn prepare_tasks(&mut self, bounds: Rect) {
        let wide = self.task_pane_width(bounds) >= 820.;
        let height = bounds.height.to_bits();
        let selected = self.dock.board.selected;
        let section = match (selected, self.dock.board.handoff_fit) {
            (Some(key), Some((fit, fit_height, section))) if key == fit && height == fit_height => {
                section
            }
            _ => selected
                .and_then(|key| self.handoff_section(key, panel::CONTENT))
                .map_or(0., |(_, height)| f64::from(height + panel::SECTION_GAP)),
        };
        let board = &mut self.dock.board;
        board.handoff_fit = selected.map(|key| (key, height, section));
        let fit = panel::fit(panel::SCROLLS, wide, bounds.height, section);
        board.docked = fit.docked;
        board.handoff_room = fit.handoff;
        board.inline_planning = fit.inline_planning;
    }

    pub(crate) fn tasks_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let board = &self.dock.board;
        let width = self.task_pane_width(bounds);
        let narrow = width < 820.;
        let modes = if width < 435. {
            let (key, mode) = if board.columns.is_some() {
                ("task-mode-list", TaskViewMode::List)
            } else {
                ("task-mode-board", TaskViewMode::Board)
            };
            button(key, mode.label(), edit(Edit::Mode(mode))).width(64)
        } else {
            appearance::controls()
                .segmented_fit(
                    "task-modes",
                    appearance::theme().window,
                    [
                        ("task-mode-list", TaskViewMode::List),
                        ("task-mode-board", TaskViewMode::Board),
                    ]
                    .map(|(key, mode)| {
                        (
                            key,
                            mode.label(),
                            edit(Edit::Mode(mode)),
                            board.mode() == mode,
                        )
                    }),
                )
                .width(MODES_WIDTH)
        };
        let theme = appearance::theme();
        let components = appearance::controls();
        use bruhs_ui::controls::ButtonStyle;
        let create = |key: Key, status: Status, ink: peel::Rgb| {
            button(key, "Create task", edit(Edit::New(status, key))).control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(ink),
                    ..appearance::small_action()
                },
                accessibility_label: Some(format!("Create {} task", status.label())),
                ..Default::default()
            })
        };
        let hide = button("task-hide", "Open only", edit(Edit::HideDone))
            .width(if width < 350. { 84 } else { 92 })
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: theme.heading.foreground,
                    ..appearance::small_action()
                },
                accessibility_label: Some(format!(
                    "Open only, {}",
                    if board.hide_done { "on" } else { "off" }
                )),
                ..Default::default()
            });
        let hide = if board.hide_done {
            hide.background(theme.selection).corner_radius(6)
        } else {
            hide
        };
        let mut bar = vec![
            self.dock_back(compact),
            column([
                spacer().height(9),
                heading("tasks-heading", board.title()).control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: components.prose.heading,
                        size: 15,
                        foreground: Some(peel::Rgb::from_hex(components.prose.palette.text[0])),
                        ..theme.body
                    },
                    ..Default::default()
                }),
            ])
            .gap(0)
            .padding_xy(if narrow { 1 } else { 0 }, 0),
        ];
        let wide_controls = width >= 700.;
        let mut controls = if wide_controls {
            vec![row([modes, hide.width(HIDE_WIDTH)])
                .gap(0)
                .width(MODES_WIDTH + HIDE_WIDTH)]
        } else {
            vec![modes, hide]
        };
        if !self.visible || compact {
            controls.push(
                button(
                    "task-project-menu",
                    "Projects",
                    edit(Edit::PickProject(Picker::Scope)),
                )
                .width(78),
            );
            controls.push(
                button("tasks-chat", "Chat", action(Event::Chat)).width(if width < 350. {
                    48
                } else {
                    58
                }),
            );
        }
        let mut body = Vec::new();
        let search = || {
            input("task-search", "Search tasks", &board.filter, |s| {
                edit(Edit::Filter(s))
            })
            .navigates(board.target())
        };
        let inline_search = !narrow;
        if inline_search && !board.items.is_empty() {
            bar.push(search().width(148).height(28));
        }
        if wide_controls {
            bar.append(&mut controls);
        }
        let palette = components.prose.palette;
        let tint = appearance::overlay(
            theme.window,
            peel::Rgb::from_hex(palette.accent[4]),
            if theme.dark { 16 } else { 14 },
        );
        bar.push(
            button(
                "task-new",
                "+ New task",
                edit(Edit::New(Status::Backlog, "task-new")),
            )
            .background(tint)
            .corner_radius(8)
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(palette.accent[1])),
                    ..appearance::small_action()
                },
                border: Some(appearance::overlay(
                    tint,
                    peel::Rgb::from_hex(palette.accent[3]),
                    20,
                )),
                radius: 8,
                ..Default::default()
            })
            .width(98)
            .height(28),
        );
        body.push(row(bar).gap(4).height(32).center_items());
        if !controls.is_empty() {
            body.push(row(controls).gap(2).height(32).center_items());
        }
        if !board.items.is_empty() && !inline_search {
            body.push(search().height(34));
        }
        let list = |key, name: &str, rows: &Rows| {
            let list = list_box(key, name, rows.clone(), |key| edit(Edit::Select(key)));
            let list = if board.columns.is_some() {
                list.without_default_selection()
            } else {
                list.on_check(|key, done| {
                    edit(Edit::Set(
                        key,
                        if done { Status::Done } else { Status::Todo },
                    ))
                })
            };
            if let Some(id) = board.selected {
                list.active_row(id)
            } else {
                list
            }
        };
        let list = if let Some(columns) = &board.columns {
            let mut cards = Status::board_columns()
                .iter()
                .enumerate()
                .filter(|(_, status)| !board.hide_done || !status.is_completed())
                .map(|(i, status)| {
                    let rows = &columns[i];
                    let name = status.label();
                    let heading = cards::heading(i, *status, rows.items().len());
                    let mut card =
                        vec![heading.height(if narrow { 24 } else { cards::HEADING_HEIGHT })];
                    if rows.items().is_empty() {
                        if !narrow {
                            card.push(spacer().height(EMPTY_COLUMN_DROP));
                        }
                        let ink = cards::column_ink(*status, palette.text[0]);
                        let note = label(EMPTY_KEYS[i], "No tasks").control_style(ControlStyle {
                            centered: true,
                            text: peel::TextStyle {
                                font: components.prose.strong,
                                foreground: Some(ink),
                                ..components.prose.body
                            },
                            ..Default::default()
                        });
                        let action = create(NEW_KEYS[i], *status, ink).height(28);
                        card.push(
                            column([note.height(20), action])
                                .gap(EMPTY_COLUMN_GAP)
                                .center_items()
                                .height(20 + EMPTY_COLUMN_GAP + 28),
                        );
                    } else if !narrow {
                        card.push(spacer().height(CARDS_DROP));
                    }
                    card.push(list(COLUMN_KEYS[i], name, rows).on_row_drop(
                        "tasks",
                        |id, target| {
                            let index = COLUMN_KEYS
                                .iter()
                                .position(|key| *key == target)
                                .expect("mounted board column");
                            edit(Edit::Drop(id, Status::board_columns()[index]))
                        },
                    ));
                    column(card)
                        .drop_zone(COLUMN_KEYS[i])
                        .padding(8)
                        .gap(4)
                        .background(cards::column_fill(*status))
                        .corner_radius(8)
                });
            if narrow {
                column([row(cards.by_ref().take(2)), row(cards)])
            } else {
                column([spacer().height(16), row(cards).gap(12), spacer().height(10)]).gap(0)
            }
        } else if board.rows.items().is_empty() {
            let message = if !board.filter.trim().is_empty() || board.hide_done {
                "No matching tasks"
            } else {
                match board.view {
                    Filter::Overdue => bruhs_models::planning_copy::OVERDUE_EMPTY,
                    Filter::Waiting => bruhs_models::planning_copy::WAITING_ON_EMPTY,
                    Filter::All => "No tasks yet",
                }
            };
            let invite = board.items.is_empty() && board.view == Filter::All;
            let empty = components.empty_state(
                ("task-empty", message),
                invite.then_some((
                    "tasks-empty-description",
                    "Tasks you or your agents create show here.",
                )),
                None,
            );
            let mut parts = vec![
                spacer().height(bruhs_ui::tokens::EMPTY_STATE_PADDING_Y + u16::from(!narrow) * 3),
                empty.height(if invite { 48 } else { 20 }),
            ];
            if invite {
                parts.push(spacer().height(EMPTY_ACTION_GAP));
                parts.push(
                    row([
                        spacer(),
                        components
                            .button(
                                "task-empty-new",
                                "Create task",
                                edit(Edit::New(Status::Backlog, "task-empty-new")),
                                ButtonStyle::Outline,
                                theme.window,
                            )
                            .width(102)
                            .height(28),
                        spacer(),
                    ])
                    .gap(0)
                    .height(28),
                );
            }
            parts.push(spacer());
            column(parts).gap(0)
        } else {
            list("task-list", board.title(), &board.rows).background(theme.window)
        };
        let list = if cfg!(target_os = "macos") && board.columns.is_none() && !narrow {
            column([cards::list_header(), list]).gap(4)
        } else {
            list
        };
        let docked = board.selected.filter(|_| !narrow && board.docked);
        body.push(match board.selected {
            Some(key) if narrow => {
                let detail = board.details(key, width - 32.);
                if bounds.height < 560. {
                    detail
                } else {
                    column([list, detail.height(350)])
                }
            }
            Some(key) if docked.is_none() => {
                row([list, board.details(key, 384.).width(384)]).gap(10)
            }
            _ => list,
        });
        let bleed = cfg!(target_os = "macos") && !narrow && board.columns.is_none();
        if let Some(copy) = &self.workspace_copy {
            let notice = copy.notice().height(32);
            body.push(if bleed {
                column([notice]).padding_xy(16, 0).height(32)
            } else {
                notice
            });
        }
        let pane = if narrow {
            column(body).padding_xy(16, 6)
        } else {
            let mut body = body.into_iter();
            let bar = body.next().expect("tasks bar");
            let top = column([
                spacer().height(6),
                row([spacer().width(10), bar, spacer().width(18)]).gap(0),
                spacer().height(5),
                spacer()
                    .height(1)
                    .background(appearance::pane_border(theme.window)),
            ])
            .gap(0)
            .height(44);
            let content = column(body).padding_xy(if bleed { 0 } else { 16 }, 0);
            column([
                top,
                match docked {
                    Some(key) => row([
                        content,
                        board.panel(
                            key,
                            board
                                .handoff_room
                                .then(|| self.handoff_section(key, panel::CONTENT))
                                .flatten(),
                        ),
                    ])
                    .gap(0),
                    None => column([content, spacer().height(6)]).gap(0),
                },
            ])
            .gap(0)
        };
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}
