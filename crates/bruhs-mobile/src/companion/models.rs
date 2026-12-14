//! The paired host owns model discovery and validates every thread change.
use super::creation::SourceChoice;
use super::pages::muted;
use super::render::{activate_control, button};
use super::*;
use bruhs_models::{agent::AgentProvider, runtime_models::ModelChoice};
use bruhs_ui::{composer::provider_logo_path, icons, touch::choice_row};

impl Companion {
    pub(super) fn load_models(&mut self, cx: &mut Context<'_, Self>) {
        self.pages.models = None;
        self.pages.model_load = None;
        let thread = self.thread.as_ref().map(|t| t.thread.id.clone());
        let project = match &self.source {
            SourceChoice::Project(p) if self.creating => Some(p.id),
            _ => None,
        };
        if !self.online || (thread.is_some() && !self.has_scope(MobileScope::Prompt)) {
            return;
        }
        let Some(client) = self.client() else { return };
        let job = self
            .runtime
            .spawn(async move { client.models(thread.as_deref(), project).await });
        self.pages.model_load = Some(cx.spawn(async move |view, cx| {
            let result = job.await.unwrap_or_else(|_| {
                Err(Failure::new(
                    FailureKind::Network,
                    "The request was interrupted.",
                ))
            });
            let _ = view.update(cx, |s, cx| {
                s.pages.model_load = None;
                s.pages.models = Some(result);
                cx.notify();
            });
        }));
    }

    fn choose_model(
        &mut self,
        choice: Option<ModelChoice>,
        w: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.access {
            self.edit_workspace(|ws| ws.default_model = choice, cx);
        } else if self.creating {
            self.new_model = choice;
        } else if let (Some(thread), Some(choice)) = (&self.thread, choice) {
            if thread.model != choice.id {
                let action = MobileAction::SetModel {
                    thread_id: thread.thread.id.clone(),
                    expected_model: thread.model.clone(),
                    model: choice.id,
                };
                self.send(action, cx);
            }
        }
        self.back(w, cx);
    }

    pub(super) fn model_picker(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        let current = if let Some(t) = &self.thread {
            if !self.has_scope(MobileScope::Prompt) {
                return pane.child(muted(
                    "Changing models requires Send prompts and replies access.",
                ));
            }
            if t.thread.state != MobileThreadState::Idle {
                return pane.child(muted("You can change models when this thread is idle."));
            }
            if !self.allowed(MobileScope::Prompt) {
                return pane.child(muted(
                    "Wait for the computer to reconnect and finish pending changes.",
                ));
            }
            Some(t.model.as_str())
        } else {
            let choice = if self.access {
                pane = pane.child(muted(
                    "Applies to new threads on this phone for the selected computer.",
                ));
                &self.workspace.default_model
            } else {
                &self.new_model
            };
            choice.as_ref().map(|m| m.id.as_str())
        };
        let mut choices = Vec::new();
        if self.thread.is_none() {
            choices.push(None);
        }
        let notice = match &self.pages.models {
            Some(Ok(rows)) if !rows.is_empty() => {
                choices.extend(rows.iter().cloned().map(Some));
                None
            }
            Some(Ok(_)) => Some("No models available for this project."),
            Some(Err(_)) => {
                // Older hosts can still resolve provider-only new thread requests.
                if self.creating {
                    choices.extend(AgentProvider::ALL.into_iter().map(|provider| {
                        Some(ModelChoice {
                            id: String::new(),
                            label: provider.label().into(),
                            provider,
                        })
                    }));
                }
                Some("Couldn’t load models. Check the connection and update Bruhs on the computer.")
            }
            None if self.pages.model_load.is_some() => Some("Loading models…"),
            None => Some("Connect to the computer to see available models."),
        };
        if let Some(message) = notice {
            pane = pane.child(muted(message));
            if self.online && self.pages.model_load.is_none() {
                pane = pane.child(button("Reload models", false, true, cx, |s, _, cx| {
                    s.load_models(cx);
                    cx.notify();
                }));
            }
        }
        for (index, choice) in choices.into_iter().enumerate() {
            let selected = current == choice.as_ref().map(|m| m.id.as_str())
                && choice
                    .as_ref()
                    .is_none_or(|m| !m.id.is_empty() || self.new_model.as_ref() == Some(m));
            let (name, detail, logo) =
                choice
                    .as_ref()
                    .map_or(("Computer default", "", icons::MONITOR), |m| {
                        (
                            m.label.as_str(),
                            if m.id.is_empty() {
                                ""
                            } else {
                                m.provider.label()
                            },
                            provider_logo_path(m.provider),
                        )
                    });
            let row = choice_row(("choose-model", index), name, detail, Some(logo), selected)
                .aria_label(if detail.is_empty() {
                    format!("Use {name}")
                } else {
                    format!("Use {name}, {detail}")
                });
            pane = pane.child(activate_control(row, true, cx, move |s, w, cx| {
                s.choose_model(choice.clone(), w, cx)
            }));
        }
        pane
    }
}
