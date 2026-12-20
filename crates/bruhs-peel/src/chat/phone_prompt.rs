use super::*;
use crate::phone::{Dispatch, Outcome};
use bruhs_models::mobile::valid_mobile_prompt;

#[cfg(test)]
mod tests;

const UNAVAILABLE: &str = "This thread is unavailable. Check the project on your computer.";
const INVALID: &str = "Send a plain message of up to 32 KiB without desktop commands.";

impl Sidebar {
    #[cfg(test)]
    pub(crate) fn phone_prompt(
        &mut self,
        id: &str,
        text: &str,
        cx: &mut Context<Action>,
    ) -> Outcome {
        self.phone_prompt_for(id, text, cx, None)
    }

    pub(crate) fn phone_prompt_for(
        &mut self,
        id: &str,
        text: &str,
        cx: &mut Context<Action>,
        projects: Option<&crate::phone::Projects>,
    ) -> Outcome {
        if !self.phone_visible_for(id, projects) {
            return Err(UNAVAILABLE);
        }
        if !valid_mobile_prompt(text)
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(INVALID);
        }
        let live = self.live.as_mut().ok_or(UNAVAILABLE)?;
        let thread = self.threads.get_mut(id).ok_or(UNAVAILABLE)?;
        if !live.phone_ready(thread) {
            return Err("Check agent setup for this project on your computer.");
        }
        let text = text.trim();
        if classify_command(text, AgentProvider::for_model(&thread.model.id)) != CommandKind::Send {
            return Err(INVALID);
        }
        let state = live.conversations.entry(thread.key).or_default();
        if state.inherited.is_some() || (state.import_history && thread.reply.phone_len() != 0) {
            return Err("Start this conversation on your computer before replying here.");
        }
        let outcome = if state.running.is_some()
            || state.held
            || !state.queue.is_empty()
            || live.places.placing(thread.key)
        {
            let queued = state
                .queue
                .push(id, text, EpochMs::now().as_f64())
                .ok_or(INVALID)?;
            live.last_queue_key += 1;
            state.add_row(id, queued, live.last_queue_key);
            Dispatch::Queued
        } else {
            let settings = &self.dock.code.worktrees;
            live.place_and_launch(id, thread, text.to_owned(), Vec::new(), settings, cx);
            Dispatch::Applied
        };
        self.refresh_shelves();
        Ok(outcome)
    }
}
