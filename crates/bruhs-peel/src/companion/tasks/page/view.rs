use super::*;
use bruhs_models::secrets::review_text;
use peel::{
    button, column, document, editor, heading, label, list_box, row, ControlStyle, Item, Rows,
    TextBuffer,
};

fn status(state: TaskState) -> &'static str {
    match state {
        TaskState::Ready => "Ready",
        TaskState::Running => "Running",
        TaskState::WaitingApproval => "Needs approval",
        TaskState::WaitingChild => "Waiting for a subtask",
        TaskState::Completed => "Completed",
        TaskState::Failed => "Failed",
        TaskState::Cancelled => "Cancelled",
        TaskState::Interrupted => "Interrupted",
        TaskState::Limited => "Limit reached",
    }
}

fn notice(key: peel::Key, message: impl Into<peel::Caption>) -> View<Action> {
    label(key, message).height(60).control_style(ControlStyle {
        wrap_label: true,
        cell_lines: Some(3),
        ..Default::default()
    })
}

impl Board {
    #[cfg(test)]
    pub(crate) fn view(&self, bounds: Rect) -> View<Action> {
        self.view_for_mode(bounds, Default::default())
    }

    pub(crate) fn view_for_mode(
        &self,
        bounds: Rect,
        mode: bruhs_ui::tokens::ThemeMode,
    ) -> View<Action> {
        let root = self.selected.is_none() && self.form.is_none();
        let title = if root {
            "Tasks"
        } else if self.review.is_some() {
            "Approval"
        } else if self.form.is_some() {
            "New task"
        } else {
            "Task"
        };
        if cfg!(target_os = "ios") || bounds.height < 400. {
            return self.mobile(bounds, mode, title, root);
        }
        let idle = self.foreground && !self.busy();
        let mut body = vec![row([
            button(
                "tasks-back",
                if root { "Connections" } else { "Back" },
                action(Edit::Back),
            )
            .enabled(idle)
            .width(if root { 108 } else { 64 }),
            heading("tasks-header", title),
            button("tasks-refresh", "Refresh", action(Edit::Refresh))
                .enabled(idle)
                .width(80),
        ])
        .height(44)
        .center_items()
        .gap(4)];
        if self.busy() {
            body.push(label("task-busy", "Working…").height(26));
        }
        if let Some(message) = self
            .notice
            .or((!self.online).then_some("Task host unavailable. Refresh before continuing."))
        {
            body.push(notice("task-notice", message));
        }
        if let Some(pending) = &self.state.pending {
            let help = if self.checked {
                "Review the current state before continuing."
            } else {
                "Refresh and review the host before continuing."
            };
            body.push(notice(
                "task-pending",
                format!("{} may have reached the host. {help}", pending.description),
            ));
            body.push(
                button(
                    "task-ack",
                    "I checked the host",
                    action(Edit::Acknowledge(pending.id)),
                )
                .height(44)
                .enabled(idle && self.checked && self.online),
            );
        }
        if let Some(form) = &self.form {
            body.push(form.view(self.writable() && self.state.snapshot.can_control));
        } else if let Some(task) = self.task() {
            if let Some(index) = self.review {
                body.push(self.approval(task, index));
            } else {
                body.push(self.detail(task, bounds));
            }
        } else {
            body.push(label("tasks-host", &self.name).height(28));
            let snapshot = &self.state.snapshot;
            if snapshot.can_control {
                body.push(
                    button("task-new", "New task", action(Edit::New))
                        .enabled(self.writable())
                        .height(44),
                );
            }
            if snapshot.tasks.is_empty() {
                body.push(label("empty-tasks", "No tasks"));
            } else {
                let rows = self.rows();
                body.push(
                    list_box("tasks-list", "Tasks", rows, |index| {
                        action(Edit::Open(index))
                    })
                    .without_default_selection(),
                );
            }
        }
        column(body).gap(6).padding(12)
    }

    pub(super) fn rows(&self) -> Rows {
        Rows::new(
            self.state
                .snapshot
                .tasks
                .iter()
                .enumerate()
                .map(|(index, task)| {
                    Item::new(self.row_base.wrapping_add(index as u64), &*task.title)
                        .detail(status(task.state))
                }),
        )
        .expect("distinct task rows")
    }

    fn control(
        &self,
        task: &Task,
        key: peel::Key,
        title: &'static str,
        op: Operation,
        ready: bool,
    ) -> View<Action> {
        let submit = Submission {
            snapshot: self.state.snapshot.clone(),
            id: task.id.clone(),
            operation: op,
        };
        let control = button(key, title, action(Edit::Submit(submit)))
            .height(44)
            .enabled(ready && self.writable());
        if let Operation::Decide(index, _) = op {
            let tool = review_text(&task.approvals[index].tool);
            control.control_style(ControlStyle {
                accessibility_label: Some(format!(
                    "{title} {tool}, request {} of {}",
                    index + 1,
                    task.approvals.len()
                )),
                ..Default::default()
            })
        } else {
            control
        }
    }

    pub(super) fn approval(&self, task: &Task, index: usize) -> View<Action> {
        let approval = &task.approvals[index];
        let count = task.approvals.len();
        let mut text = TextBuffer::default();
        text.push(&review_text(&approval.tool));
        text.push("\n\n");
        for line in serde_json::to_string_pretty(&approval.input)
            .expect("JSON approval")
            .lines()
        {
            text.push(&review_text(line));
            text.push("\n");
        }
        let valid = self.state.snapshot.can_control
            && !approval.id.is_empty()
            && task
                .approvals
                .iter()
                .filter(|a| a.id == approval.id)
                .count()
                == 1;
        let mut controls = vec![
            heading("task-title", &task.title).height(32),
            label(
                "task-request-count",
                format!("Request {} of {count}", index + 1),
            )
            .height(24),
            document("task-request", "Tool and input", text.snapshot()),
        ];
        if count > 1 {
            controls.push(
                row([
                    button(
                        "task-previous-approval",
                        "Previous",
                        action(Edit::Review(index.saturating_sub(1))),
                    )
                    .enabled(index > 0 && !self.busy()),
                    button(
                        "task-next-approval",
                        "Next",
                        action(Edit::Review(index + 1)),
                    )
                    .enabled(index + 1 < count && !self.busy()),
                ])
                .height(44),
            );
        }
        if valid {
            controls.push(
                row([
                    self.control(
                        task,
                        "task-deny",
                        "Deny",
                        Operation::Decide(index, false),
                        true,
                    ),
                    self.control(
                        task,
                        "task-approve",
                        "Approve",
                        Operation::Decide(index, true),
                        true,
                    ),
                ])
                .height(44),
            );
        } else {
            controls.push(notice(
                "task-request-error",
                "This request is ambiguous. Review it on the host.",
            ));
        }
        column(controls).gap(6).scroll_y("task-approval", 300)
    }

    pub(super) fn detail(&self, task: &Task, bounds: Rect) -> View<Action> {
        let owner = self.state.snapshot.can_control;
        let history = self.history.get_or_init(|| {
            let mut text = TextBuffer::default();
            for message in &task.messages {
                text.push(&review_text(&message.role));
                text.push("\n");
                text.push(&message.text);
                text.push("\n\n");
            }
            text.push(&task.live_output);
            if let Some(error) = &task.error {
                text.push("\n");
                text.push(error);
            }
            text.snapshot()
        });
        let mut controls = vec![
            heading("task-title", &task.title).height(32),
            label("task-status", status(task.state)).height(24),
        ];
        if owner && !task.approvals.is_empty() {
            controls.push(
                button(
                    "task-review",
                    format!("Review approvals ({})", task.approvals.len()),
                    action(Edit::Review(0)),
                )
                .height(44)
                .enabled(!self.busy()),
            );
        }
        controls.push(document("task-history", "Task history", history.clone()).flex_basis(148));
        let draft = self.draft(task);
        controls.push(if self.busy() || !self.foreground {
            label("task-current-draft", draft).height(76)
        } else {
            editor(
                "task-draft",
                if owner { "Message" } else { "Proposal" },
                self.document_id,
                draft,
                |text| action(Edit::Draft(text)),
            )
            .height(76)
        });
        let filled = !draft.trim().is_empty();
        if !owner {
            controls.push(self.control(
                task,
                "task-propose",
                "Submit proposal",
                Operation::Propose,
                filled,
            ));
        } else {
            controls.push(self.control(task, "task-send", "Send message", Operation::Send, filled));
            controls.push(self.control(
                task,
                "task-side",
                "Ask side question",
                Operation::Side,
                filled,
            ));
            controls.push(self.control(
                task,
                "task-verify",
                "Verify work",
                Operation::Verify,
                true,
            ));
            if active(task) {
                controls.push(self.control(
                    task,
                    "task-cancel",
                    "Stop task and children",
                    Operation::Cancel,
                    true,
                ));
            } else {
                controls.push(self.control(
                    task,
                    "task-resume",
                    "Resume at reported reset",
                    Operation::Resume,
                    true,
                ));
                if task.parent_id.is_some() {
                    controls.push(self.control(
                        task,
                        "task-bring-back",
                        "Bring back answer",
                        Operation::BringBack,
                        true,
                    ));
                }
            }
        }
        let min_height = if owner { 552 } else { 374 };
        let body = column(controls).gap(6);
        if bounds.height < f64::from(min_height + 180) || self.state.pending.is_some() {
            body.scroll_y("task-details", min_height)
        } else {
            body
        }
    }
}
