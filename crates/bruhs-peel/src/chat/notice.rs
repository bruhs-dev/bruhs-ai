use super::*;
use peel::{button, label};

impl Live {
    pub fn alert(&self, thread: &Thread) -> bool {
        self.failed_save()
            || self.missing_project(thread)
            || self.command_notice(thread).is_some()
            || invalid(thread).is_some()
            || self
                .conversations
                .get(&thread.key)
                .is_some_and(|c| c.missing_retry_file || c.steer_error().is_some())
    }

    pub fn notice(&self, thread: &Thread) -> View<Action> {
        if self.failed_save() {
            return button("retry-save", "Chat save failed, retry", Action::RetrySave);
        }
        if self.missing_project(thread) {
            let running = self
                .conversations
                .get(&thread.key)
                .is_some_and(|c| c.running.is_some());
            return label(
                "notice",
                if self.can_change_project(thread.key) {
                    "Folder unavailable. Choose a project folder to continue."
                } else if !self.switchable {
                    "Folder unavailable. Restore the folder to continue."
                } else if running {
                    "Folder unavailable. Interrupt the reply to change folders."
                } else {
                    "Folder unavailable. Remove queued messages to change folders."
                },
            );
        }
        if let Some(message) = self.command_notice(thread).or_else(|| invalid(thread)) {
            return label("notice", message);
        }
        if let Some(message) = self.role_notice(thread.key) {
            return label("notice", message);
        }
        let state = self.conversations.get(&thread.key);
        if let Some(error) = state.and_then(Conversation::steer_error) {
            return label("notice", error.to_owned());
        }
        if state.is_some_and(|c| c.missing_retry_file) {
            return label(
                "notice",
                "Copy unavailable. Attach the file again and resend.",
            );
        }
        let queued = state.map_or(0, |c| c.queue.len());
        let status = if self.needs_answer(thread.key) {
            "Needs an answer"
        } else if state.is_some_and(|c| !c.reviews.is_empty()) {
            "Needs approval"
        } else if self.secret_pending(thread.key) {
            "Needs input"
        } else if self.working(thread.key) {
            "Working"
        } else if queued > 0 {
            "Queue paused"
        } else if state.is_some_and(|c| c.desktop_history) {
            "Imported history. Replies start a new session"
        } else {
            self.storage_status()
        };
        let suffix = if queued > 0 {
            format!(", {queued} queued")
        } else {
            String::new()
        };
        let mode = self
            .access_for(thread)
            .notice(AgentProvider::for_model(&thread.model.id));
        label(
            "notice",
            format!("{}, {mode}, {status}{suffix}", thread.model.label()),
        )
    }
}
