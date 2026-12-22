use super::*;
use crate::tokens;
use peel::{spacer, Dialog, Rect};

impl Page {
    pub(super) fn project_open(&self) -> bool {
        cfg!(target_os = "macos")
            && matches!(self.level, Level::History)
            && self.history.is_some()
            && matches!(
                self.projects[self.project].threads[self.thread],
                Thread::Project(_)
            )
    }

    pub(crate) fn workspace(&self, bounds: Rect, app: &Sidebar) -> Option<Dialog<Action>> {
        if !self.project_open() || self.draft.reviewing() || self.project_overlay().is_some() {
            return None;
        }
        let inset = app.title_inset;
        let shortcut = app.linked_send_shortcut();
        let sidebar = bounds.width >= 768.;
        let width = if sidebar {
            bounds.width - f64::from(tokens::SIDEBAR_WIDTH)
        } else {
            bounds.width
        };
        let compact = width < 580.;
        let theme = appearance::theme();
        let project = &self.projects[self.project];
        let host = &self.sources[self.source];
        let mut header = vec![button("linked-back", "Back", back())
            .width(62)
            .enabled(!self.draft.sending())];
        if compact {
            header.push(spacer());
        } else {
            header.push(heading(
                "linked-title",
                project.threads[self.thread].title(),
            ));
        }
        if self.reconnectable.contains(&host.id) {
            header.push(
                button("linked-reconnect", "Reconnect", act(Change::Reconnect))
                    .width(96)
                    .enabled(!self.draft.sending()),
            );
        }
        header.push(
            button("linked-refresh", "Refresh", act(Change::Refresh))
                .width(78)
                .enabled(!self.draft.sending()),
        );
        let permission = if self.draft.allowed() {
            "Replies enabled"
        } else {
            "Read only"
        };
        let mut controls = vec![row(header).height(36).gap(6).center_items()];
        if compact {
            controls.push(heading("linked-title", project.threads[self.thread].title()).height(24));
        }
        if !sidebar {
            let access = format!("{permission} · {}\n{}", host.title, host.address);
            controls.push(
                label("linked-address", access)
                    .height(40)
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        let mut messages = Vec::new();
        messages.push(self.project_document(self.history.as_ref()?.clone()));
        if let Some(t) = self.project_target() {
            let (bar, height) = self.project_toolbar(t, compact);
            messages.push(self.draft.workspace_composer(shortcut, bar, height));
        } else if self.draft.composing() {
            messages.push(self.draft.composer(shortcut));
        }
        let messages = column(messages).gap(8);
        let padding = if compact { 10 } else { 22 };
        let limit = app
            .layout
            .width
            .limit()
            .filter(|w| f64::from(*w + 2 * padding) < width);
        controls.push(if let Some(limit) = limit {
            row([spacer(), messages.width(limit), spacer()]).gap(0)
        } else {
            messages
        });
        let chat = column(controls)
            .gap(6)
            .padding_xy(padding, 8)
            .background(theme.window);
        let body = if sidebar {
            let list = list_box(
                "linked-workspace-threads",
                "Shared project conversations",
                self.rows.clone(),
                |id| act(Change::Switch(id)),
            )
            .active_row(self.first + self.thread as u64)
            .wrap_navigation();
            let side = column([
                row([
                    spacer().width(inset),
                    label("linked-address", host.title.as_str()),
                ])
                .height(32)
                .center_items(),
                label(
                    "linked-host-details",
                    format!("{permission}\n{}", host.address),
                )
                .height(40)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    wrap_label: true,
                    ..Default::default()
                }),
                heading("linked-project-name", project.title.as_str()).height(28),
                list,
            ])
            .gap(4);
            row([crate::framed_sidebar(side), chat]).gap(0)
        } else if inset > 0 {
            column([spacer().height(32), chat])
                .gap(0)
                .background(theme.window)
        } else {
            chat
        };
        Some(Dialog {
            bounds,
            body,
            dismiss: back(),
        })
    }

    pub(super) fn project_document(&self, history: TextSnapshot) -> View<Action> {
        document("linked-history", "Shared conversation", history)
            .text_actions(
                self.transcript
                    .as_ref()
                    .map(|t| t.actions.clone())
                    .unwrap_or_default(),
            )
            .fill_height()
            .flex_basis(120)
    }
}
