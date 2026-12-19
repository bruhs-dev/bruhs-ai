use bruhs_models::{agent::AgentProvider, logic::cli_login::SwitchAlternative};
use std::{path::Path, sync::Arc};

/// Host commands the setup banner's Install and Open Terminal buttons type
/// into a new terminal tab.
pub trait SetupHost: Send + Sync {
    /// The one-line command that installs `provider`, or signs in to it when
    /// `sign_in` is set. Runs on a worker and may search `PATH`.
    fn terminal_command(&self, provider: AgentProvider, sign_in: bool) -> Option<String>;
    /// ACP agents that are ready in `project`, to offer when the thread's
    /// runtime needs setup and no built-in runtime is ready: each
    /// instance's first model, named by the instance. Runs on a worker and
    /// may probe each agent.
    fn ready_agents(&self, _project: &Path) -> Vec<SwitchAlternative> {
        Vec::new()
    }
}

impl crate::chat::DesktopServices {
    /// Offer Install and Open Terminal on the setup banner. Without it, or
    /// without a terminal, the banner shows the command to copy instead.
    #[must_use]
    pub fn with_setup(mut self, host: impl SetupHost + 'static) -> Self {
        self.setup = Some(Arc::new(host));
        self
    }
}
