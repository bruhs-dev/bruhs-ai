use super::Conversation;
use bruhs_models::{agent::AgentProvider, agent_extensions::acp_session_matches_model};

pub(super) struct Route {
    pub(super) provider: AgentProvider,
    pub(super) session: Option<String>,
    pub(super) fresh: bool,
    pub(super) carry: bool,
}

impl Conversation {
    pub(super) fn route(&self, model: &str) -> Route {
        let provider = AgentProvider::for_model(model);
        let started_over = self.import_history || self.desktop_history;
        let other_instance = provider == AgentProvider::Acp
            && self.session_provider == Some(provider)
            && self
                .session
                .as_deref()
                .is_some_and(|id| !acp_session_matches_model(id, model));
        let other_provider =
            !started_over && self.session.is_some() && self.session_provider != Some(provider);
        let fresh = started_over || other_instance;
        let session = self
            .session
            .clone()
            .filter(|id| !fresh && !id.is_empty() && self.session_provider == Some(provider));
        Route {
            provider,
            session,
            fresh,
            carry: other_provider || (!started_over && other_instance),
        }
    }

    pub(super) fn record_session(&mut self, session: Option<String>) {
        if session.is_some() {
            self.import_history = false;
            self.inherited = None;
            self.role.session_started();
        }
        self.session_provider = session.as_ref().and(self.turn_provider);
        self.session = session;
    }
}

impl crate::Sidebar {
    pub(crate) fn resume_command(&self) -> Option<String> {
        let thread = &self.threads[&self.current];
        let live = self.live.as_ref()?;
        let route = live.conversations.get(&thread.key)?.route(&thread.model.id);
        let session = route.session?;
        let cwd = thread.project.map(|_| thread.reply.project_path());
        if live.missing_project(thread)
            || route.provider == AgentProvider::Acp
            || session.trim().is_empty()
            || session.starts_with('-')
            || session.contains(char::is_control)
            || cwd.is_some_and(|dir| dir.starts_with('-') || dir.contains(char::is_control))
        {
            return None;
        }
        Some(bruhs_models::logic::portable::resume_command(
            route.provider,
            &session,
            cwd,
        ))
    }
}

#[cfg(test)]
mod tests;
