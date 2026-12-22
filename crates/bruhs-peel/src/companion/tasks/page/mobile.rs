use super::*;
use crate::{
    appearance::{overlay, small_action_width, wrapped_lines},
    companion::phone::display,
};
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::tokens::{ThemeMode, PANDAN_400_DARK};
use peel::{
    button, column, heading, label, list_box, row, spacer, ControlStyle, Key, Raster, Rgb,
    TextStyle,
};

use super::super::style::Style;

impl Style {
    fn header(&self, board: &Board, title: &str, root: bool) -> View<Action> {
        let icon = |key, name: &'static str, art, edit| {
            button(key, name, action(edit))
                .height(44)
                .width(44)
                .enabled(board.foreground && !board.busy())
                .control_style(ControlStyle {
                    text: self.muted,
                    image: Some(art),
                    svg_size: Some(display(16)),
                    icon_only: true,
                    ..Default::default()
                })
        };
        let left = if root {
            icon("tasks-back", "Connections", asset!("monitor"), Edit::Back)
        } else {
            icon("tasks-back", "Back", asset!("chevron-left"), Edit::Back)
        };
        let mut size = if self.compact {
            18
        } else {
            display(if root { 20 } else { 18 })
        };
        while size > 14 && small_action_width(title, size) > self.width.saturating_sub(104) {
            size -= 1;
        }
        let mut lines = vec![heading("tasks-header", title)
            .height(size * 3 / 2)
            .control_style(ControlStyle {
                text: TextStyle {
                    size,
                    ..self.strong
                },
                ..Default::default()
            })];
        if root {
            let dot = if !board.online {
                self.muted.foreground.unwrap_or(self.divider)
            } else if self.theme.dark {
                Rgb::from_hex(PANDAN_400_DARK)
            } else {
                Rgb::from_hex(0x235820)
            };
            let side = if self.compact { 14 } else { display(19) };
            lines.push(
                row([
                    spacer().width(6).height(6).corner_radius(3).background(dot),
                    label("tasks-host", &board.name)
                        .height(side)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                size: side * 2 / 3,
                                ..self.muted
                            },
                            ..Default::default()
                        }),
                ])
                .height(side)
                .gap(8)
                .center_items(),
            );
        }
        let labels = column(lines).gap(0);
        let h = labels.natural_height().to_u16_saturating().max(44);
        row([
            left,
            labels.height(h),
            icon(
                "tasks-refresh",
                "Refresh",
                asset!("refresh-cw"),
                Edit::Refresh,
            )
            .enabled(board.foreground && board.job.is_none()),
        ])
        .gap(8)
        .center_items()
        .height(if self.compact { h } else { h + 12 })
    }

    pub(super) fn feedback(&self, key: Key, text: String, accepted: bool) -> View<Action> {
        let ink = Rgb::from_hex(match (accepted, self.theme.dark) {
            (true, true) => PANDAN_400_DARK,
            (true, false) => 0x235820,
            (false, true) => 0xf6ca72,
            (false, false) => 0x704400,
        });
        let side = display(16);
        let text_style = TextStyle {
            foreground: Some(ink),
            ..self.muted
        };
        let lines = wrapped_lines(
            &text,
            f64::from(self.width.saturating_sub(side + 36)),
            f64::from(text_style.size) * 0.61,
        );
        let height = lines.saturating_mul(display(20)).saturating_add(24);
        row([
            label(
                if accepted {
                    "task-accepted-icon"
                } else {
                    "task-warning-icon"
                },
                "",
            )
            .height(side)
            .width(side)
            .control_style(ControlStyle {
                image: Some(if accepted {
                    asset!("check")
                } else {
                    asset!("triangle-alert")
                }),
                text: text_style,
                ..Default::default()
            }),
            label(key, text).height(height).control_style(ControlStyle {
                text: text_style,
                wrap_label: true,
                cell_lines: Some(u8::MAX),
                ..Default::default()
            }),
        ])
        .gap(10)
        .padding_xy(12, 0)
        .height(height)
        .center_items()
        .background(overlay(self.theme.window, ink, 12))
        .corner_radius(12)
    }
}

impl Board {
    pub(super) fn confirmation(&self) -> Option<&'static str> {
        self.notice.filter(|text| {
            self.review.is_none()
                && self.selected.is_some()
                && matches!(*text, MESSAGE_ACCEPTED | PROPOSAL_ACCEPTED)
        })
    }

    pub(super) fn mobile(
        &self,
        bounds: Rect,
        mode: ThemeMode,
        title: &str,
        root: bool,
    ) -> View<Action> {
        let s = Style::new(bounds, mode);
        let header = s.header(self, title, root);
        let gap = if s.compact { 4 } else { 12 };
        let height = display(32).max(44);
        let mut actions = vec![];
        if self.busy() {
            actions.push(label("task-busy", "Working…").height(display(22)));
        }
        if let Some(message) = self
            .notice
            .filter(|_| self.confirmation().is_none())
            .or((!self.online).then_some("Task host unavailable. Refresh before continuing."))
        {
            let lines = wrapped_lines(message, f64::from(s.width), f64::from(s.body.size) * 0.63);
            actions.push(
                label("task-notice", message)
                    .height(lines.saturating_mul(display(22)))
                    .control_style(ControlStyle {
                        text: s.body,
                        wrap_label: true,
                        cell_lines: Some(u8::MAX),
                        ..Default::default()
                    }),
            );
        }
        if let Some(pending) = &self.state.pending {
            let help = if self.checked {
                "Review its current state before continuing."
            } else {
                "Refresh and review the host before continuing."
            };
            actions.push(s.feedback(
                "task-pending",
                format!("{} may have reached the host. {help}", pending.description),
                false,
            ));
            let checked = self.foreground && self.online && !self.busy() && self.checked;
            let mut ack = s.command(false, checked);
            ack.text.size = ack.text.size.min(24);
            actions.push(
                button(
                    "task-ack",
                    "I checked the host",
                    action(Edit::Acknowledge(pending.id)),
                )
                .height(height)
                .control_style(ack)
                .enabled(checked),
            );
        }
        let content = if let Some(form) = &self.form {
            form.styled_view(self.writable() && self.state.snapshot.can_control, Some(&s))
        } else if let Some(task) = self.task() {
            if let Some(index) = self.review {
                self.approval(task, index, Some(&s))
            } else {
                self.detail(task, bounds, Some(&s))
            }
        } else {
            if self.state.snapshot.can_control {
                actions.push(
                    button("task-new", "New task", action(Edit::New))
                        .height(height)
                        .enabled(self.writable())
                        .control_style(s.command(true, self.writable())),
                );
            }
            if self.state.snapshot.tasks.is_empty() {
                label("empty-tasks", "No tasks").fill_height()
            } else {
                let rows = paired::task_rows(
                    mode,
                    Rect {
                        width: f64::from(s.width) + 32.,
                        ..bounds
                    },
                    self.rows(),
                );
                list_box("tasks-list", "Tasks", rows, |key| action(Edit::Open(key)))
                    .without_default_selection()
            }
        };
        let mut body = vec![];
        if !actions.is_empty() {
            let controls = column(actions).gap(gap);
            let available =
                (bounds.height - header.natural_height() - 1. - f64::from(gap) * 3.).max(0.);
            let cap = (available - 88.).max(available / 2.).to_u16_saturating();
            let natural = controls.natural_height().to_u16_saturating();
            body.push(if natural > cap {
                controls
                    .scroll_y_fit("task-actions")
                    .scroll_label("Task updates and actions")
                    .height(cap)
            } else {
                controls.height(natural)
            });
        }
        body.push(content);
        let width = s.width + 32;
        column([
            header.width(s.width),
            spacer().height(1).background(s.divider),
            column(body).width(width).gap(gap).padding_xy(16, gap),
        ])
        .gap(0)
        .center_items()
    }
}
