use super::*;

#[derive(Clone)]
pub(crate) enum Change {
    Title(String),
    Description(String),
    Due(String),
    Priority(Priority),
    Close,
    Plan(planning::Command),
}

fn change(value: Change) -> Action {
    edit(Edit::Detail(value))
}

impl Sidebar {
    pub(super) fn change_task(&mut self, change: Change, cx: &mut Context<Action>) {
        let b = &mut self.dock.board;
        let Some(key) = b.selected else { return };
        let Some(i) = b.keys.index(key) else { return };
        if matches!(change, Change::Close) {
            b.selected = None;
            cx.focus(if b.rows.items().is_empty() {
                "task-new"
            } else {
                b.target()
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
        if refresh {
            b.refresh();
            b.selected = Some(key);
        }
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_tasks(i, b.items.len(), &b.items, cx);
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
    pub(super) fn details(&self, key: u64, width: f64, stacked: bool) -> View<Action> {
        let task = &self.items[self.keys.index(key).expect("loaded task index")];
        let theme = appearance::theme();
        let caption = |key: Key, text: &str| {
            label(key, text).height(18).control_style(ControlStyle {
                text: appearance::small_label(),
                ..Default::default()
            })
        };
        let mut body = vec![row([
            label("task-detail-heading", "Task").control_style(ControlStyle {
                text: theme.body,
                ..Default::default()
            }),
            button("task-detail-close", "Close", change(Change::Close)).width(68),
        ])
        .height(30)
        .center_items()];
        if !stacked {
            body.push(caption("task-detail-title-label", "Title"));
        }
        body.push(
            input("task-detail-title", "Task title", &task.title, |s| {
                change(Change::Title(s))
            })
            .on_cancel(change(Change::Close)),
        );
        if !stacked {
            body.push(caption("task-detail-description-label", "Description"));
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
            .control_style(ControlStyle {
                fill: Some(peel::Rgb::from_hex(appearance::prose().palette.surface[2])),
                radius: 6,
                text: theme.body,
                text_padding: Some((10, 8)),
                ..Default::default()
            }),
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
            .on_cancel(change(Change::Close)),
        );
        body.push(row(meta).height(30).gap(6));
        if !stacked {
            body.push(caption("task-detail-priority-label", "Priority"));
        }
        let choices = [
            ("task-detail-none", Priority::None),
            ("task-detail-urgent", Priority::Urgent),
            ("task-detail-high", Priority::High),
            ("task-detail-medium", Priority::Medium),
            ("task-detail-low", Priority::Low),
        ];
        for group in choices.chunks(if width < 370. { 3 } else { 5 }) {
            body.push(
                row(group.iter().map(|&(key, p)| {
                    let active = p.as_str() == task.priority;
                    let name = p.label();
                    let b = button(key, name, change(Change::Priority(p))).control_style(
                        ControlStyle {
                            text: appearance::small_action(),
                            accessibility_label: Some(format!(
                                "Priority, {name}{}",
                                if active { ", selected" } else { "" }
                            )),
                            ..Default::default()
                        },
                    );
                    if active {
                        b.background(theme.selection).corner_radius(6)
                    } else {
                        b
                    }
                }))
                .height(30)
                .gap(2),
            );
        }
        if stacked {
            body.push(
                button(
                    "task-planning",
                    "Planning",
                    change(Change::Plan(planning::Command::Show)),
                )
                .height(30),
            );
        } else {
            body.push(caption("task-planning-label", "Planning"));
            body.push(planning::fields(&task.planning));
        }
        let status = task.status();
        let set = |id, name: &str, target| {
            button(id, name, edit(Edit::Set(key, target))).enabled(status != target)
        };
        body.extend([
            row([
                set("task-todo", "Todo", Status::Todo),
                set("task-progress", "In Progress", Status::InProgress),
                set("task-done", "Done", Status::Done),
            ])
            .height(32),
            row([
                set("task-backlog", "Backlog", Status::Backlog),
                set("task-cancel", "Canceled", Status::Canceled),
                appearance::destructive(
                    "task-delete",
                    "Delete task",
                    edit(Edit::Remove(Remove::Task(key))),
                ),
            ])
            .height(32),
        ]);
        column(body).gap(4).padding(8).background(theme.surface)
    }
}
