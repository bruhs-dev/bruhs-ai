use super::History;
impl History {
    pub(crate) fn prediction_context(
        &self,
    ) -> Vec<bruhs_models::logic::prompt_suggestion::PromptLine> {
        use bruhs_models::{
            agent::Role as AgentRole,
            logic::prompt_suggestion::{recent_context, PromptLine},
        };
        if !self.messages.last().is_some_and(|m| {
            m.role == "assistant"
                && !m.content.trim().is_empty()
                && !m.local_only
                && !m.streaming
                && !m.stopped
                && m.error.is_none()
        }) {
            return Vec::new();
        }
        recent_context(self.messages.iter().filter_map(|m| {
            if m.local_only || m.streaming || m.stopped || m.error.is_some() {
                return None;
            }
            let role = match m.role.as_str() {
                "user" => AgentRole::User,
                "assistant" => AgentRole::Assistant,
                _ => return None,
            };
            Some(PromptLine {
                role,
                text: m.content.clone(),
            })
        }))
    }
}
