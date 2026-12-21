use super::*;
use bruhs_models::logic::prompt_suggestion::{
    default_suggestion_model, PromptSuggestion, SuggestionKey, SuggestionReply, SuggestionRequest,
};
use std::{path::Path, sync::Arc};

const JOB: &str = "next-prompt";
type Predict = Arc<dyn Fn(SuggestionRequest, &Path) -> Option<SuggestionReply> + Send + Sync>;

pub(super) struct Engine {
    host: Predict,
    completion: PromptSuggestion,
    current: Option<SuggestionKey>,
}

impl DesktopServices {
    #[must_use]
    pub fn with_prompt_suggestions(
        mut self,
        host: impl Fn(SuggestionRequest, &Path) -> Option<SuggestionReply> + Send + Sync + 'static,
    ) -> Self {
        self.predictions = Some(Box::new(Engine {
            host: Arc::new(host),
            completion: PromptSuggestion::default(),
            current: None,
        }));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Cancel,
    Ready(SuggestionKey, Option<SuggestionReply>),
}

fn action(event: Change) -> Action {
    Action::Prediction(Box::new(event))
}

impl Sidebar {
    fn suggestion_identity(&self) -> Option<(&str, u64)> {
        let live = self.live.as_ref()?;
        let thread = self.threads.get(&self.current)?;
        let state = live.conversations.get(&thread.key)?;
        if self.dock.labs.suggestions != Some(true)
            || live.predictions.is_none()
            || state.running.is_some()
            || state.editing()
            || !state.queue.is_empty()
            || !thread.files.is_empty()
            || !thread.chips.is_empty()
            || live.capturing
            || live.upload_busy
            || !live.can_send(thread)
            || live.read_only_store()
            || self.mention_cancel("draft").is_some()
            || self.slash_cancel("draft").is_some()
        {
            return None;
        }
        let model = self
            .dock
            .labs
            .suggestion_model
            .as_deref()
            .unwrap_or_else(|| {
                default_suggestion_model(AgentProvider::for_model(&thread.model.id))
            });
        (!model.is_empty()).then_some((model, state.generation))
    }

    pub(super) fn request_prediction(&mut self, cx: &mut Context<Action>) {
        let Some((model, generation)) = self.suggestion_identity() else {
            return;
        };
        let thread = &self.threads[&self.current];
        if !thread.draft.is_empty() {
            return;
        }
        let request = SuggestionRequest {
            model: model.to_string(),
            messages: thread.reply.prediction_context(),
        };
        if !request.is_valid() {
            return;
        }
        let key = SuggestionKey {
            thread: self.current.clone(),
            turn: generation.to_string(),
            model: request.model.clone(),
        };
        let root = thread.reply.project_path();
        let project = if root.is_empty() {
            self.working_directory(thread.project).unwrap_or_default()
        } else {
            root.to_owned()
        };
        let Some(engine) = self.live.as_mut().and_then(|l| l.predictions.as_mut()) else {
            return;
        };
        if !engine.completion.begin(key.clone()) {
            return;
        }
        engine.current = Some(key.clone());
        let host = engine.host.clone();
        cx.latest(JOB, move || {
            let reply = host(request, Path::new(&project));
            action(Change::Ready(key, reply))
        });
    }

    fn prediction_current(&self, key: &SuggestionKey) -> bool {
        self.current == key.thread
            && self
                .suggestion_identity()
                .is_some_and(|(model, generation)| {
                    model == key.model && key.turn.parse::<u64>() == Ok(generation)
                })
    }

    pub(crate) fn apply_prediction(&mut self, event: Change, cx: &mut Context<Action>) {
        match event {
            Change::Cancel => self.dismiss_prediction(cx),
            Change::Ready(key, reply) => {
                let valid = self.prediction_current(&key);
                let Some(engine) = self.live.as_mut().and_then(|l| l.predictions.as_mut()) else {
                    return;
                };
                if engine.current.as_ref() != Some(&key) {
                    return;
                }
                if let Some(reply) = reply.filter(|_| valid) {
                    engine.completion.finish(&key, reply);
                } else {
                    engine.completion.dismiss();
                }
            }
        }
    }

    pub(crate) fn dismiss_prediction(&mut self, cx: &mut Context<Action>) {
        if let Some(engine) = self.live.as_mut().and_then(|l| l.predictions.as_mut()) {
            engine.current = None;
            engine.completion.dismiss();
            cx.cancel(JOB);
        }
    }

    pub(super) fn prediction_edited(&mut self, cx: &mut Context<Action>) {
        let Some(engine) = self.live.as_ref().and_then(|l| l.predictions.as_ref()) else {
            return;
        };
        if let Some(full) = engine.completion.suffix("", 0..0) {
            let draft = &self.threads[&self.current].draft;
            if full == draft || !full.starts_with(draft) {
                self.dismiss_prediction(cx);
            }
        }
    }

    pub(crate) fn prompt_completion(&self) -> Option<String> {
        let engine = self.live.as_ref()?.predictions.as_ref()?;
        if !self.prediction_current(engine.current.as_ref()?) {
            return None;
        }
        let draft = &self.threads[&self.current].draft;
        let suffix = engine.completion.suffix(draft, draft.len()..draft.len())?;
        Some(format!("{draft}{suffix}"))
    }

    pub(crate) fn cancel_chat_input(&self, focus: peel::Key) -> Option<Action> {
        self.mention_cancel(focus)
            .or_else(|| self.slash_cancel(focus))
            .or_else(|| {
                (focus == "draft" && self.prompt_completion().is_some())
                    .then(|| action(Change::Cancel))
            })
            .or_else(|| self.queue_cancel(focus))
            .or_else(|| self.placement_cancel(focus))
            .or_else(|| self.panel.cancel_find(focus))
    }
}
