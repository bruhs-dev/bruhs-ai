use super::super::open_browser;
use super::Handle;
use bruhs_core::connections::Connections;
use bruhs_models::connections::{ConnectionAttempt, ServiceConnection, ServiceProvider};

pub(in super::super) struct Host {
    pub(in super::super) runtime: Handle,
    pub(in super::super) connections: Connections,
}

impl bruhs_peel::AccountHost for Host {
    fn list(&self) -> Result<Vec<ServiceConnection>, String> {
        self.runtime
            .block_on(self.connections.list())
            .map_err(|error| error.to_string())
    }
    fn sign_in(&self, provider: ServiceProvider, account: Option<&str>) -> Result<String, String> {
        self.runtime.block_on(async {
            let started = match account {
                Some(id) => self.connections.reconnect(provider, id).await,
                None => self.connections.start(provider).await,
            }
            .map_err(|error| error.to_string())?;
            if started.auth_url.starts_with("https://") && open_browser(&started.auth_url).await {
                return Ok(started.id);
            }
            self.connections.cancel(&started.id);
            Err("Couldn’t open the login in your browser.".into())
        })
    }
    fn attempt(&self, id: &str) -> Result<ConnectionAttempt, String> {
        self.connections
            .attempt(id)
            .map_err(|error| error.to_string())
    }
    fn cancel(&self, id: &str) {
        self.connections.cancel(id);
    }
    fn disconnect(&self, provider: ServiceProvider, id: &str) -> Result<(), String> {
        self.runtime
            .block_on(self.connections.disconnect(provider, id))
            .map_err(|error| error.to_string())
    }
}
