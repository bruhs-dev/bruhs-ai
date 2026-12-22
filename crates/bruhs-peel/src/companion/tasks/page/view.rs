use super::super::style::Style;
use super::*;
use crate::{appearance::wrapped_lines, companion::phone::display};
use bruhs_models::secrets::review_text;
use peel::TextStyle;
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
                .enabled(idle && self.job.is_none())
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
                body.push(self.approval(task, index, None));
            } else {
                body.push(self.detail(task, bounds, None));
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
        style: Option<&Style>,
    ) -> View<Action> {
        let submit = Submission {
            document_id: self.document_id,
            snapshot: self.state.snapshot.clone(),
            id: task.id.clone(),
            operation: op,
        };
        let control = button(key, title, action(Edit::Submit(submit)))
            .height(44)
            .enabled(ready && self.writable());
        let control = if let Some(s) = style {
            let primary = matches!(op, Operation::Send | Operation::Propose);
            let width = if matches!(op, Operation::Decide(..)) {
                (s.width / 2).saturating_sub(4)
            } else {
                s.width
            };
            s.action(control, title, primary, ready && self.writable(), width)
        } else {
            control
        };
        if let Operation::Decide(index, _) = op {
            let tool = review_text(&task.approvals[index].tool);
            control.accessibility(format!(
                "{title} {tool}, request {} of {}",
                index + 1,
                task.approvals.len()
            ))
        } else {
            control
        }
    }

    pub(super) fn approval(
        &self,
        task: &Task,
        index: usize,
        style: Option<&Style>,
    ) -> View<Action> {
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
        let height = display(32).max(44);
        let mut controls = vec![
            task_title(task, style),
            caption(
                "task-request-count",
                format!("Request {} of {count}", index + 1),
                style,
            ),
            document(
                "task-request",
                "Tool and input",
                text.snapshot().start_at_top(true),
            )
            .height(display(146)),
        ];
        if count > 1 {
            let step = |key, title: &'static str, next, allowed| {
                let enabled = allowed && !self.busy();
                let view = button(key, title, action(Edit::Review(next))).enabled(enabled);
                match style {
                    Some(s) => {
                        s.action(view, title, false, enabled, (s.width / 2).saturating_sub(4))
                    }
                    None => view,
                }
            };
            controls.push(
                row([
                    step(
                        "task-previous-approval",
                        "Previous",
                        index.saturating_sub(1),
                        index > 0,
                    ),
                    step("task-next-approval", "Next", index + 1, index + 1 < count),
                ])
                .gap(8)
                .height(height),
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
                        style,
                    ),
                    self.control(
                        task,
                        "task-approve",
                        "Approve",
                        Operation::Decide(index, true),
                        true,
                        style,
                    ),
                ])
                .gap(8)
                .height(height),
            );
        } else {
            controls.push(notice(
                "task-request-error",
                "This request is ambiguous. Review it on the host.",
            ));
        }
        column(controls)
            .gap(8)
            .scroll_y_fit("task-approval")
            .scroll_label("Review request")
    }

    pub(super) fn detail(&self, task: &Task, bounds: Rect, style: Option<&Style>) -> View<Action> {
        let owner = self.state.snapshot.can_control;
        let history = self.history.get_or_init(|| {
            let mut text = TextBuffer::default();
            for message in &task.messages {
                text.push(&review_text(&message.role));
                text.push("\n");
                if let Some(s) = style {
                    text.push_styled(
                        &message.text,
                        TextStyle {
                            font: s.body.font,
                            size: 15,
                            ..Default::default()
                        },
                    );
                } else {
                    text.push(&message.text);
                }
                text.push("\n\n");
            }
            text.push(&task.live_output);
            if let Some(error) = &task.error {
                text.push("\n");
                text.push(error);
            }
            text.snapshot().start_at_top(true)
        });
        let mut controls = vec![
            task_title(task, style),
            caption("task-status", status(task.state).into(), style),
        ];
        let review = || {
            let title = format!("Review approvals ({})", task.approvals.len());
            let view = button("task-review", title.as_str(), action(Edit::Review(0)))
                .height(44)
                .enabled(!self.busy());
            match style {
                Some(s) => s.action(view, &title, false, !self.busy(), s.width),
                None => view,
            }
        };
        let approvals = owner && !task.approvals.is_empty();
        if approvals && style.is_none() {
            controls.push(review());
        }
        let document = document("task-history", "Task history", history.clone());
        if let Some(s) = style {
            controls.push(
                document
                    .height(history_height(task, s.width))
                    .control_style(ControlStyle {
                        fill: Some(s.theme.window),
                        text_padding: Some((0, 0)),
                        ..Default::default()
                    }),
            );
        } else {
            controls.push(document.flex_basis(148));
        }
        let draft = self.draft(task);
        let field = if self.busy() || !self.foreground {
            label("task-current-draft", draft)
        } else {
            editor(
                "task-draft",
                if owner { "Message" } else { "Proposal" },
                self.document_id,
                draft,
                |text| action(Edit::Draft(text)),
            )
        };
        controls.push(if let Some(s) = style {
            field
                .height(draft_height(s, draft))
                .control_style(s.field())
        } else {
            field.height(76)
        });
        let filled = !draft.trim().is_empty();
        let command = |key, name, op, ready| self.control(task, key, name, op, ready, style);
        if !owner {
            controls.push(command(
                "task-propose",
                "Submit proposal",
                Operation::Propose,
                filled,
            ));
        } else {
            controls.push(command(
                "task-send",
                "Send message",
                Operation::Send,
                filled,
            ));
            if approvals && style.is_some() {
                controls.push(review());
            }
            let related = |controls: &mut Vec<_>| {
                controls.push(command(
                    "task-side",
                    "Ask side question",
                    Operation::Side,
                    filled,
                ));
                controls.push(command(
                    "task-verify",
                    "Verify work",
                    Operation::Verify,
                    true,
                ));
            };
            if style.is_none() {
                related(&mut controls);
            }
            if active(task) {
                controls.push(command(
                    "task-cancel",
                    "Stop task and children",
                    Operation::Cancel,
                    true,
                ));
            } else {
                controls.push(command(
                    "task-resume",
                    "Resume at reported reset",
                    Operation::Resume,
                    true,
                ));
                if task.parent_id.is_some() {
                    controls.push(command(
                        "task-bring-back",
                        "Bring back answer",
                        Operation::BringBack,
                        true,
                    ));
                }
            }
            if style.is_some() {
                related(&mut controls);
            }
        }
        if let Some(s) = style {
            if let Some(message) = self.confirmation() {
                controls.push(s.feedback("task-notice", message.into(), true));
            }
            return column(controls)
                .gap(12)
                .scroll_y_fit("task-details")
                .scroll_label("Task details");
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

fn draft_height(style: &Style, draft: &str) -> u16 {
    let width = f64::from(style.width.saturating_sub(20));
    let size = style.body.size;
    let lines = if draft.len() > 4096 {
        4
    } else {
        style
            .body
            .wrapped_lines(draft, width, 4)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or_else(|| crate::companion::conversation::review_lines(draft, width, size, 4))
    };
    (20 + lines * (size * 5).div_ceil(4))
        .max(display(32))
        .max(44)
}

fn task_title(task: &Task, style: Option<&Style>) -> View<Action> {
    let title = heading("task-title", &task.title);
    let Some(s) = style else {
        return title.height(32);
    };
    let size = display(22);
    let lines = wrapped_lines(&task.title, f64::from(s.width), f64::from(size) * 0.65).clamp(1, 4);
    title
        .height(lines * size * 3 / 2)
        .control_style(ControlStyle {
            text: TextStyle { size, ..s.strong },
            cell_lines: Some(4),
            wrap_label: true,
            ..Default::default()
        })
}
fn caption(key: peel::Key, value: String, style: Option<&Style>) -> View<Action> {
    let view = label(key, value);
    if let Some(s) = style {
        view.height(display(21)).control_style(ControlStyle {
            text: s.muted,
            ..Default::default()
        })
    } else {
        view.height(24)
    }
}
fn history_height(task: &Task, width: u16) -> u16 {
    let mut lines = 0u16;
    let count = |text: &str| {
        if text.len() > 1024 {
            return 14u16;
        }
        text.lines()
            .take(14)
            .map(|line| {
                wrapped_lines(
                    line,
                    f64::from(width.saturating_sub(8)),
                    f64::from(display(15)) * 0.61,
                )
            })
            .fold(0u16, u16::saturating_add)
    };
    for m in task.messages.iter().take(14) {
        lines = lines.saturating_add(2).saturating_add(count(&m.text));
    }
    lines = lines.saturating_add(count(&task.live_output));
    if let Some(error) = &task.error {
        lines = lines.saturating_add(count(error));
    }
    lines.clamp(2, 14) * display(19) + 4
}
