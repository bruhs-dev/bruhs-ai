use super::*;
use bruhs_ui::tokens::APP_INPUT_TEXT_SIZE;
use peel::{Rgb, TextStyle};

#[derive(Clone)]
pub(crate) enum Change {
    Title(String),
    Description(String),
    Due(String),
    Priority(Priority),
    Close,
    Plan(planning::Command),
    Menu(panel::Menu),
    Choose(u64),
    CloseMenu,
}

fn change(value: Change) -> Action {
    edit(Edit::Detail(value))
}

impl Sidebar {
    pub(super) fn reveal_open_task(&mut self, key: u64, cx: &mut Context<Action>) {
        let board = &mut self.dock.board;
        if board.selected != Some(key) || board.visible_in(key).is_some() || board.editing() {
            return;
        }
        let Some(index) = board.keys.index(key) else {
            return;
        };
        let task = &board.items[index];
        let status = task.status();
        if board.projects.selected.is_some() && board.projects.selected != task.project_id {
            board.projects.selected = task
                .project_id
                .clone()
                .filter(|id| board.projects.name(Some(id)).is_some());
            if let Some(copy) = &mut self.workspace_copy {
                copy.save_task_project(
                    board.projects.selected.clone(),
                    board.folder_for(board.projects.selected.as_deref()),
                    cx,
                );
            }
        }
        board.filter.clear();
        board.view = Filter::All;
        if status.is_completed() {
            board.hide_done = false;
        }
        let list = board.columns.is_some() && !Status::board_columns().contains(&status);
        if list {
            board.set_mode(TaskViewMode::List);
            if let Some(copy) = &mut self.workspace_copy {
                copy.save_task_mode(TaskViewMode::List, cx);
            }
        } else {
            board.refresh();
        }
        if let Some(target) = board.visible_in(key) {
            if board.detail_only {
                board.selected = None;
            }
            cx.select(target, key);
            cx.focus(target);
        }
        if list {
            self.schedule_checkpoint(cx, false);
        }
    }

    pub(super) fn change_task(&mut self, change: Change, cx: &mut Context<Action>) {
        let b = &mut self.dock.board;
        let Some(key) = b.selected else { return };
        let Some(i) = b.keys.index(key) else { return };
        let change = match change {
            Change::Menu(menu) => {
                b.menu = Some(panel::OpenMenu {
                    menu,
                    anchor: cx.button_anchor(),
                });
                cx.focus("task-detail-menu");
                return;
            }
            Change::CloseMenu => {
                if let Some(open) = b.menu.take() {
                    cx.focus(open.menu.origin());
                }
                return;
            }
            Change::Choose(option) => {
                let Some(open) = b.menu.take() else { return };
                cx.focus(open.menu.origin());
                let Ok(option) = usize::try_from(option) else {
                    return;
                };
                match open.menu {
                    panel::Menu::Status => {
                        if let Some(&status) = Status::all().get(option) {
                            self.edit_task(Edit::Set(key, status), cx);
                        }
                        return;
                    }
                    panel::Menu::Priority => match Priority::all().get(option) {
                        Some(&priority) => Change::Priority(priority),
                        None => return,
                    },
                }
            }
            change => change,
        };
        let b = &mut self.dock.board;
        if matches!(change, Change::Close) {
            b.menu = None;
            let target = b.target();
            b.selected = None;
            cx.focus(if b.rows.items().is_empty() {
                "task-new"
            } else {
                target
            });
            return;
        }
        let refresh = match change {
            Change::Plan(cmd) => {
                let waiting = |task: &Task| {
                    bruhs_models::task_is_waiting(task.status().is_completed(), &task.planning)
                };
                let before =
                    matches!(cmd, planning::Command::Waiting(_)).then(|| waiting(&b.items[i]));
                if !b.plan(i, cmd, cx) {
                    return;
                }
                if let Some(old) = before {
                    let new = waiting(&b.items[i]);
                    b.counts.waiting = b.counts.waiting - usize::from(old) + usize::from(new);
                    old != new && matches!(b.view, Filter::Waiting)
                } else {
                    false
                }
            }
            _ => {
                let refresh =
                    !matches!(change, Change::Description(_)) || !b.filter.trim().is_empty();
                let task = Arc::make_mut(&mut Arc::make_mut(&mut b.items)[i]);
                let optional = |value: String| (!value.trim().is_empty()).then_some(value);
                let changed = match change {
                    Change::Title(title) => replace(&mut task.title, title),
                    Change::Description(value) => replace(&mut task.description, optional(value)),
                    Change::Due(value) => replace(&mut task.due_date, optional(value)),
                    Change::Priority(p) => replace(&mut task.priority, p.as_str().to_owned()),
                    _ => unreachable!(),
                };
                if !changed {
                    return;
                }
                refresh
            }
        };
        Arc::make_mut(&mut Arc::make_mut(&mut b.items)[i]).updated_at = EpochMs::now();
        let dated = b.counts.dated;
        if refresh {
            b.refresh();
        }
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_tasks(i, b.items.len(), &b.items, cx);
        }
        if dated != b.counts.dated {
            self.arm_task_dates(cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}

pub(super) fn replace<T: PartialEq>(field: &mut T, next: T) -> bool {
    if *field == next {
        return false;
    }
    *field = next;
    true
}

impl Board {
    pub(super) fn reveal_button(&self, key: u64, status: Status) -> View<Action> {
        if self.visible_in(key).is_some() {
            return spacer().width(0);
        }
        let (title, label) = if self.columns.is_some() && Status::board_columns().contains(&status)
        {
            ("Show on board", "Show this task on the board")
        } else {
            ("Show in list", "Show this task in the list")
        };
        button("task-reveal", title, edit(Edit::Reveal(key)))
            .width(112)
            .height(28)
            .control_style(ControlStyle {
                text: appearance::small_action(),
                accessibility_label: Some(label.into()),
                ..Default::default()
            })
    }
    pub(super) fn details(&self, key: u64, width: f64) -> View<Action> {
        #[cfg(target_os = "macos")]
        if self.detail_only {
            use bruhs_models::num::ToIntSaturating;
            let panel = self.panel(key, panel::WIDTH.min(width.to_u16_saturating()), None);
            return row([spacer(), panel, spacer()]).gap(0);
        }
        let task = &self.items[self.keys.index(key).expect("loaded task index")];
        let theme = appearance::theme();
        let prose = appearance::prose();
        let fill = Rgb::from_hex(prose.palette.surface[2]);
        let field_height = 30;
        let field = |multiline| {
            let mut style = appearance::field_style(multiline, Some(theme.surface));
            style.text.font = prose.code;
            style
        };
        let status = task.status();
        let set = |id, target: Status| {
            let active = status == target;
            let name = target.label();
            let color = if active { theme.selection } else { fill };
            let mut style = ControlStyle {
                text: TextStyle {
                    foreground: theme.heading.foreground,
                    ..appearance::small_action()
                },
                accessibility_label: Some(if active {
                    format!("Status, {name}, selected")
                } else {
                    format!("Set status to {name}")
                }),
                ..appearance::outline(&theme, color)
            };
            if active {
                style.border = Some(appearance::overlay(
                    color,
                    Rgb::from_hex(prose.palette.accent[3]),
                    30,
                ));
                style.svg = Some(appearance::icon(icons::CHECK, "").bytes);
                style.svg_size = Some(12);
                style.svg_spacing = 4;
            }
            button(id, name, edit(Edit::Set(key, target)))
                .enabled(!active)
                .background(color)
                .corner_radius(style.radius)
                .control_style(style)
        };
        let mut body = vec![
            row([
                label("task-detail-heading", "Task").control_style(ControlStyle {
                    text: TextStyle {
                        font: prose.strong,
                        size: APP_INPUT_TEXT_SIZE,
                        ..theme.body
                    },
                    ..Default::default()
                }),
                self.reveal_button(key, status),
                button("task-detail-close", "Close", change(Change::Close))
                    .width(60)
                    .height(28)
                    .icon(appearance::icon(icons::CLOSE, "").bytes),
            ])
            .height(30)
            .center_items(),
            row([
                set("task-backlog", Status::Backlog).flex_basis(24),
                set("task-todo", Status::Todo),
                set("task-progress", Status::InProgress).flex_basis(56),
            ])
            .gap(6)
            .height(28),
            row([
                set("task-done", Status::Done),
                set("task-cancel", Status::Canceled).flex_basis(24),
                spacer().flex_basis(56),
            ])
            .gap(6)
            .height(28),
        ];
        body.push(
            input("task-detail-title", "Task title", &task.title, |s| {
                change(Change::Title(s))
            })
            .height(field_height)
            .control_style(field(false))
            .on_cancel(change(Change::Close)),
        );
        if let Some(link) = self.source_button(task, key) {
            body.push(
                row([label("task-source-label", "Source").width(58), link])
                    .height(30)
                    .gap(4)
                    .center_items(),
            );
        }
        body.push(
            peel::editor(
                "task-body",
                "Task description",
                key,
                task.description.as_deref().unwrap_or_default(),
                |s| change(Change::Description(s)),
            )
            .flex_basis(54)
            .control_style(field(true)),
        );
        let mut meta = vec![self
            .projects
            .button(Picker::Detail(key), task.project_id.as_deref())];
        meta.push(due::Target::Detail(key).trigger());
        meta.push(
            input(
                "task-detail-due",
                "Due date",
                task.due_date.as_deref().unwrap_or_default(),
                |s| change(Change::Due(s)),
            )
            .height(field_height)
            .control_style(field(false))
            .on_cancel(change(Change::Close)),
        );
        body.push(row(meta).height(field_height).center_items().gap(6));
        let choices = [
            ("task-detail-none", Priority::None),
            ("task-detail-urgent", Priority::Urgent),
            ("task-detail-high", Priority::High),
            ("task-detail-medium", Priority::Medium),
            ("task-detail-low", Priority::Low),
        ];
        let controls = appearance::controls();
        for group in choices.chunks(if width < 370. { 3 } else { 5 }) {
            body.push(
                row(group.iter().map(|&(key, priority)| {
                    controls.choice(
                        ("task-detail-priority", "Priority"),
                        key,
                        priority.label(),
                        change(Change::Priority(priority)),
                        priority.as_str() == task.priority,
                    )
                }))
                .height(30)
                .gap(2),
            );
        }
        let delete = appearance::destructive(
            "task-delete",
            "Delete task",
            edit(Edit::Remove(Remove::Task(key))),
        );
        body.push(
            row([
                button(
                    "task-planning",
                    "Planning",
                    change(Change::Plan(planning::Command::Show)),
                ),
                delete.width(112),
            ])
            .height(30),
        );
        column(body).gap(4).padding(8).background(theme.surface)
    }
}

#[test]
fn task_detail_shows_current_status_above_the_editor() {
    use peel::{Input, Session};

    let mut ui = Session::new(Sidebar::fixture(), 1280., 800.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));

    for (width, height, selected) in [
        (1280., 800., "task-backlog"),
        (390., 740., "task-progress"),
        (1280., 620., "task-cancel"),
    ] {
        ui.resize(width, height);
        if selected != "task-backlog" {
            assert!(ui.input(selected, Input::Activate));
        }
        let title = ui.node("task-detail-title").unwrap().bounds;
        let close = ui.node("task-detail-close").unwrap().bounds;
        for id in [
            "task-backlog",
            "task-todo",
            "task-progress",
            "task-done",
            "task-cancel",
        ] {
            let node = ui.node(id).unwrap();
            assert!(
                node.bounds.y >= close.y + close.height
                    && node.bounds.y + node.bounds.height <= title.y,
                "status actions must sit between the header and title"
            );
            assert_eq!(
                node.control
                    .accessibility_label()
                    .unwrap()
                    .ends_with(", selected"),
                id == selected
            );
            assert_eq!(
                ui.backgrounds()
                    .iter()
                    .any(|fill| fill.bounds == node.bounds
                        && fill.color == appearance::theme().selection),
                id == selected
            );
        }
        assert!(ui.node("task-progress").unwrap().bounds.width >= 108.);
        let editor = ui.node("task-body").unwrap().bounds;
        let delete = ui.node("task-delete").unwrap().bounds;
        assert!(editor.height >= 44. && editor.y + editor.height < delete.y);
        ui.input(selected, Input::Activate);
        assert!(ui
            .node(selected)
            .unwrap()
            .control
            .accessibility_label()
            .unwrap()
            .ends_with(", selected"));
    }
    assert!(ui.input("task-detail-close", Input::Activate));
    assert!(ui.node("task-body").is_none());
}

#[test]
fn task_list_keeps_the_window_background_beside_the_detail_panel() {
    use peel::{Input, Session};
    let mut ui = Session::new(Sidebar::fixture(), 1280., 800.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    let theme = appearance::theme();
    let background = |ui: &Session<Sidebar>, key| {
        let b = ui.node(key).unwrap().bounds;
        ui.backgrounds()
            .iter()
            .rev()
            .find(|fill| {
                let r = fill.bounds;
                r.x <= b.x
                    && r.y <= b.y
                    && r.x + r.width >= b.x + b.width
                    && r.y + r.height >= b.y + b.height
            })
            .map(|fill| fill.color)
    };
    assert!(ui.input("task-list", Input::Open(0)));
    assert_eq!(
        background(&ui, "task-list"),
        Some(theme.window),
        "task list lost the window background"
    );
    assert_eq!(background(&ui, "task-body"), Some(theme.surface));
    assert!(ui.input("task-detail-close", Input::Activate));
    assert_eq!(background(&ui, "task-list"), Some(theme.window));
    assert!(ui.input("task-mode-board", Input::Activate));
    let board = background(&ui, "board-todo").expect("tinted board column");
    assert_ne!(board, theme.window);
    assert!(ui.input("task-mode-list", Input::Activate));
    assert_eq!(background(&ui, "task-list"), Some(theme.window));
}
