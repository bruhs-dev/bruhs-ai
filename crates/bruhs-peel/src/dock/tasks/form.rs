use super::*;

#[derive(Clone)]
pub(crate) enum Field {
    Title(String),
    Description(String),
    Due(String),
    Priority(Priority),
    Status(Status),
    Cancel,
}

fn field(value: Field) -> Action {
    edit(Edit::Field(value))
}

pub(super) struct Form {
    title: String,
    description: String,
    pub(super) due: String,
    priority: Priority,
    status: Status,
    error: bool,
    origin: Key,
    pub(super) project_id: Option<String>,
}

impl Form {
    pub(super) fn new(status: Status, origin: Key, project_id: Option<String>) -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            due: String::new(),
            status,
            priority: Priority::None,
            error: false,
            origin,
            project_id,
        }
    }
    pub(super) fn task(&mut self) -> Option<Task> {
        let title = self.title.trim();
        if title.is_empty() {
            self.error = true;
            return None;
        }
        let optional = |s: &str| (!s.trim().is_empty()).then(|| s.to_owned());
        Some(Task {
            id: Uuid::new_v4().to_string(),
            title: title.to_owned(),
            status: self.status.as_str().into(),
            priority: self.priority.as_str().into(),
            description: optional(&self.description),
            project_id: self.project_id.clone(),
            source: None,
            due_date: optional(&self.due),
            planning: Default::default(),
            updated_at: EpochMs::now(),
        })
    }
}

impl Board {
    pub(super) fn update_form(&mut self, change: Field, cx: &mut Context<Action>) {
        let Some(f) = self.form.as_mut() else { return };
        match change {
            Field::Title(title) => {
                f.title = title;
                f.error = false;
            }
            Field::Description(value) => f.description = value,
            Field::Due(value) => f.due = value,
            Field::Priority(value) => f.priority = value,
            Field::Status(value) => f.status = value,
            Field::Cancel => {
                cx.focus(f.origin);
                self.form = None;
            }
        }
    }

    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if let Some((revision, anchor)) = self.mode_menu {
            return Some(self.mode_dialog(revision, anchor, bounds));
        }
        if let Some(picker) = &self.date {
            return Some(picker.dialog(bounds, self.docked.then_some(self.panel_width)));
        }
        if let Some(c) = &self.confirmation {
            return Some(c.dialog(bounds));
        }
        if let Some(picker) = self.projects.picker {
            return Some(self.picker_dialog(picker, bounds));
        }
        if let Some(dialog) = self
            .menu
            .as_ref()
            .and_then(|open| self.menu_dialog(open, bounds))
        {
            return Some(dialog);
        }
        if self.planning.is_some() {
            return self.planning_dialog(bounds);
        }
        let f = self.form.as_ref()?;
        let dismiss = field(Field::Cancel);
        let mut body = vec![
            heading("new-task-heading", "New task"),
            input("task-title", "Task title", &f.title, |s| {
                field(Field::Title(s))
            })
            .height(34)
            .on_submit(edit(Edit::Create)),
        ];
        if f.error {
            body.push(label("task-error", "Title is required."));
        }
        body.push(peel::editor(
            "task-description",
            "Description",
            self.editor_id,
            &f.description,
            |s| field(Field::Description(s)),
        ));
        body.push(
            row([
                label("task-due-label", "Due date").width(82),
                due::Target::New.trigger(),
                input("task-due", "YYYY-MM-DD", &f.due, |s| field(Field::Due(s)))
                    .on_submit(edit(Edit::Create)),
            ])
            .center_items()
            .height(34),
        );
        if !self.projects.records.is_empty() {
            body.push(self.projects.button(Picker::New, f.project_id.as_deref()));
        }
        let width = (bounds.width - 24.).clamp(0., 576.);
        let controls = appearance::controls();
        body.push(label("task-status-label", "Status"));
        let statuses = [
            ("new-backlog", Status::Backlog),
            ("new-todo", Status::Todo),
            ("new-progress", Status::InProgress),
            ("new-done", Status::Done),
            ("new-cancelled", Status::Canceled),
        ];
        for group in statuses.chunks(if width < 480. { 3 } else { 5 }) {
            body.push(
                row(group.iter().map(|&(key, s)| {
                    controls.choice(
                        ("new-task-status", "Status"),
                        key,
                        s.label(),
                        field(Field::Status(s)),
                        s == f.status,
                    )
                }))
                .gap(2)
                .height(30),
            );
        }
        body.push(label("task-priority-label", "Priority"));
        let priorities = [
            ("task-priority-none", Priority::None),
            ("task-priority-urgent", Priority::Urgent),
            ("task-priority-high", Priority::High),
            ("task-priority-medium", Priority::Medium),
            ("task-priority-low", Priority::Low),
        ];
        for group in priorities.chunks(if width < 400. { 3 } else { 5 }) {
            body.push(
                row(group.iter().map(|&(key, p)| {
                    controls.choice(
                        ("new-task-priority", "Priority"),
                        key,
                        p.label(),
                        field(Field::Priority(p)),
                        p == f.priority,
                    )
                }))
                .gap(2)
                .height(30),
            );
        }
        body.push(
            row([
                controls.button(
                    "task-form-cancel",
                    "Cancel",
                    dismiss.clone(),
                    bruhs_ui::controls::ButtonStyle::Ghost,
                    controls.modal_surface(),
                ),
                controls.button(
                    "task-create",
                    "Create task",
                    edit(Edit::Create),
                    bruhs_ui::controls::ButtonStyle::Soft,
                    controls.modal_surface(),
                ),
            ])
            .height(34),
        );
        let height = (bounds.height - 24.).clamp(
            0.,
            if self.projects.records.is_empty() {
                510.
            } else {
                546.
            },
        );
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: appearance::modal_panel(column(body).gap(6).padding(15)),
            dismiss,
        })
    }
}
