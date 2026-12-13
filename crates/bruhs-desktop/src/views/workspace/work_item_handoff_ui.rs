use super::*;
use bruhs_models::workbench_handoff::WorkItemHandoffRequest;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct HandoffUi {
    pending: Option<String>,
    checking: bool,
    last_run: Option<(String, Option<bruhs_models::ids::ThreadId>, String)>,
    error: Option<(String, String)>,
    pub(super) open: Option<bruhs_models::ids::ThreadId>,
    #[cfg(test)]
    client: Option<ServerClient>,
}

impl Workspace {
    fn handoff_project_path<'a>(&'a self, item: &DesktopWorkItem) -> &'a str {
        match &item.project_id {
            Some(id) => self.project_list.project_path(id).unwrap_or_default(),
            None => self
                .active_project
                .as_ref()
                .map_or("", |project| project.path.as_str()),
        }
    }

    fn handoff_client(&self) -> ServerClient {
        #[cfg(test)]
        if let Some(client) = &self.work_item_handoff.client {
            return client.clone();
        }
        ServerClient::workbench_client()
    }

    fn check_task_run(&mut self, id: String, cx: &mut Context<'_, Self>) {
        if self.work_item_handoff.checking {
            return;
        }
        self.work_item_handoff.checking = true;
        self.work_item_handoff.last_run = None;
        let client = self.handoff_client();
        let source = id.clone();
        let lookup =
            crate::app_state::spawn_tokio(
                cx,
                async move { client.latest_work_item_run(&source).await },
            );
        cx.spawn(async move |this, cx| {
            let result = lookup.await;
            let _ = this.update(cx, |this, cx| {
                this.work_item_handoff.checking = false;
                let (run, label) = match result {
                    Ok(Some((run, label))) => (Some(run), label),
                    Ok(None) => (None, "No saved agent run for this task.".to_owned()),
                    Err(error) => (None, format!("Could not check agent work. {error}")),
                };
                this.work_item_handoff.last_run = Some((id, run, label));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn prepare_work_item_handoff(&mut self, id: &str, cx: &mut Context<'_, Self>) {
        if self.work_item_handoff.pending.is_some() || !self.save_status.is_saved() {
            return;
        }
        let Some(item) = self.work_items.iter().find(|item| item.id == id) else {
            return;
        };
        let request = WorkItemHandoffRequest {
            item: item.to_work_item(),
            project_path: self.handoff_project_path(item).to_owned(),
            model: self.current_model.clone(),
            effort: self
                .claude_effort
                .clone()
                .filter(|_| bruhs_models::coordination::task_effort_supported(&self.current_model)),
            permission_mode: self.permission_mode,
        };
        let source_id = id.to_owned();
        let reviewed_item = request.item.clone();
        self.work_item_handoff.pending = Some(source_id.clone());
        self.work_item_handoff.error = None;
        let client = self.handoff_client();
        self.work_item_handoff.last_run = None;
        let prepared = crate::app_state::spawn_tokio(cx, async move {
            client
                .prepare_work_item_handoff(&request)
                .await
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = prepared.await;
            let _ = this.update(cx, |this, cx| {
                this.work_item_handoff.pending = None;
                match result {
                    Ok(handoff) => {
                        if this.active_view == AppView::Tasks
                            && this.selected_work_item_id.as_deref() == Some(source_id.as_str())
                            && this.work_items.iter().any(|item| {
                                item.id == source_id
                                    && item.to_work_item() == reviewed_item
                                    && this.handoff_project_path(item)
                                        == handoff.request.project_path
                            })
                            && this.save_status.is_saved()
                        {
                            this.work_item_handoff.open = Some(handoff.id);
                            this.active_view = AppView::Workbench;
                            this.persist_and_notify(cx);
                        }
                    }
                    Err(error) => this.work_item_handoff.error = Some((source_id, error)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_work_item_handoff(
        &self,
        item: &DesktopWorkItem,
        cx: &Context<'_, Self>,
    ) -> Div {
        let id = item.id.clone();
        use bruhs_ui::press::Pressable;
        let check_id = id.clone();
        let enabled = self.work_item_handoff.pending.is_none() && self.save_status.is_saved();
        let last_run = self
            .work_item_handoff
            .last_run
            .as_ref()
            .filter(|(key, _, _)| key == &id);
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                web_button(
                    ("task-agent-review", element_key(&item.id)),
                    WebButtonVariant::Outline,
                    WebButtonSize::Small,
                    ButtonState::disabled_if(!enabled),
                )
                .debug_selector(|| "desktop-task-agent-review".into())
                .aria_label("Review agent work")
                .child("Review agent work")
                .activate(cx, move |this, _, cx| {
                    this.prepare_work_item_handoff(&id, cx)
                }),
            )
            .child(
                web_button(
                    "task-agent-status",
                    WebButtonVariant::Ghost,
                    WebButtonSize::Small,
                    ButtonState::disabled_if(self.work_item_handoff.checking),
                )
                .debug_selector(|| "desktop-task-agent-status".into())
                .aria_label("Check latest agent run")
                .child(if self.work_item_handoff.checking {
                    "Checking…"
                } else {
                    "Check latest agent run"
                })
                .activate(cx, move |this, _, cx| {
                    this.check_task_run(check_id.clone(), cx)
                }),
            )
            .when_some(last_run, |el, (_, run, label)| {
                el.child(div().text_size(px(12.0)).child(label.clone()))
                    .when_some(run.clone(), |el, run| {
                        el.child(
                            web_button(
                                "task-agent-result",
                                WebButtonVariant::Outline,
                                WebButtonSize::Small,
                                ButtonState::Enabled,
                            )
                            .debug_selector(|| "desktop-task-agent-result".into())
                            .aria_label("Open run in Workbench")
                            .child("Open run in Workbench")
                            .activate(cx, move |this, _, cx| {
                                this.work_item_handoff.open = Some(run.clone());
                                this.active_view = AppView::Workbench;
                                this.persist_and_notify(cx);
                            }),
                        )
                    })
            })
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::rambutan_400())
                    .child(if self.handoff_project_path(item).is_empty() {
                        "Choose a project, model and access in Workbench before starting."
                            .to_owned()
                    } else {
                        format!(
                            "Review the model and access in Workbench before starting in {}.",
                            self.handoff_project_path(item)
                        )
                    }),
            )
            .when(
                self.work_item_handoff.pending.as_deref() == Some(item.id.as_str()),
                |el| el.child(div().child("Preparing agent work…")),
            )
            .when(!self.save_status.is_saved(), |el| {
                el.child(div().child("Save task changes before preparing agent work."))
            })
            .when_some(
                self.work_item_handoff
                    .error
                    .as_ref()
                    .filter(|(id, _)| id == &item.id),
                |el, (_, error)| {
                    el.child(div().text_color(theme::lychee_300()).child(error.clone()))
                },
            )
    }
}
