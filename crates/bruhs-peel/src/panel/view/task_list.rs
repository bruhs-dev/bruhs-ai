use super::*;
use crate::panel::Snapshot;

impl Panel {
    pub(super) fn task_list(&self) -> View<Action> {
        let Some(snapshot) = &self.tasks else {
            return label("panel-loading", "Loading tasks…");
        };
        if snapshot.tasks.is_empty() {
            let theme = appearance::theme();
            let outline = appearance::outline(&theme, theme.window);
            let action = panel_button("panel-start", "Start conversation", Event::StartChat)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: theme.body.foreground,
                        ..appearance::small_action()
                    },
                    ..Default::default()
                })
                .background(theme.window)
                .corner_radius(7);
            column([
                spacer(),
                label("panel-no-tasks", "No background tasks")
                    .height(18)
                    .control_style(ControlStyle {
                        centered: true,
                        text: TextStyle {
                            font: appearance::prose().strong,
                            ..theme.body
                        },
                        ..Default::default()
                    }),
                column([action])
                    .padding(1)
                    .height(28)
                    .width(156)
                    .background(outline.border.unwrap_or(theme.surface))
                    .corner_radius(8),
                spacer(),
            ])
            .gap(8)
            .center_items()
            .padding(2)
        } else {
            self.task_rows(snapshot)
        }
    }

    fn task_rows(&self, snapshot: &Snapshot) -> View<Action> {
        let mut body = vec![list_box(
            "panel-task-list",
            "Background tasks",
            self.rows.clone(),
            |id| Action::Panel(Event::Expand(id)),
        )
        .on_context_menu(|row, key| Action::Panel(Event::TaskCommand(row, key)))];
        if let Some(error) = &self.error {
            body.push(label("panel-error", error).height(36));
        }
        if let Some((log, task)) = self.log.as_ref().zip(
            self.expanded
                .as_ref()
                .and_then(|id| snapshot.tasks.iter().find(|t| &t.id == id)),
        ) {
            body.push(
                document("panel-log", "Task log", log.snapshot().start_at_top(true)).height(128),
            );
            body.push(if task.running {
                panel_button("panel-stop", "Stop", Event::Stop(task.id.clone()))
                    .accessibility(format!("Stop {}", task.label))
            } else {
                panel_button("panel-dismiss", "Dismiss", Event::Dismiss(task.id.clone()))
                    .accessibility(format!("Dismiss {}", task.label))
            });
        }
        column(body).gap(4).padding_xy(
            if cfg!(target_os = "macos") && self.width < 360 {
                0
            } else {
                8
            },
            if cfg!(target_os = "macos") { 10 } else { 8 },
        )
    }
}
