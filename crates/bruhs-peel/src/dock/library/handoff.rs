use super::*;

#[cfg(test)]
mod tests;

impl Sidebar {
    pub(in crate::dock) fn can_append_workspace_prompt(&self) -> bool {
        self.threads.get(&self.current).is_some_and(|thread| {
            self.live
                .as_ref()
                .is_none_or(|live| live.can_archive(thread.key))
        }) && self
            .dictation()
            .is_none_or(|dictation| !dictation.visible())
    }

    pub(super) fn ask_knowledge(&mut self, cx: &mut Context<Action>) {
        if !self.can_append_workspace_prompt() {
            return;
        }
        let Some(prompt) = self.dock.library.knowledge.agent_prompt() else {
            return;
        };
        self.append_workspace_prompt(&prompt, cx);
    }

    pub(in crate::dock) fn append_workspace_prompt(
        &mut self,
        prompt: &str,
        cx: &mut Context<Action>,
    ) {
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        if thread.draft.is_empty() {
            prompt.clone_into(&mut thread.draft);
        } else {
            thread.draft.push_str("\n\n");
            thread.draft.push_str(prompt);
        }
        self.workspace_action(Event::Chat, cx);
        self.schedule_checkpoint(cx, false);
    }
}
