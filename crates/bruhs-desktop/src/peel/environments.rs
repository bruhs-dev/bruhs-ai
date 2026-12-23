use super::{open_browser, server_client::ServerClient, Handle};
use bruhs_models::remote_hosts::{RemoteHostCommand, RemoteHostSnapshot};

pub(super) struct Host(pub(super) Handle);
impl bruhs_peel::EnvironmentHost for Host {
    fn environments(
        &self,
        command: Option<&RemoteHostCommand>,
    ) -> Result<RemoteHostSnapshot, String> {
        let client = ServerClient::workbench_client()
            .local_owner_client()
            .map_err(|_| "Open Environments on the local owner computer.")?;
        self.0.block_on(client.remote_hosts(command)).map_err(|_| "Couldn’t reach the owner service or confirm the change. Check this computer and refresh.".into())
    }
    fn open_forward(&self, local_port: u16) -> Result<(), String> {
        self.0
            .block_on(open_browser(&format!("http://127.0.0.1:{local_port}/")))
            .then_some(())
            .ok_or_else(|| "Couldn’t open this environment in the browser.".into())
    }
    fn manages_access(&self) -> bool {
        ServerClient::workbench_client()
            .shortcut_access_url()
            .is_ok()
    }
    fn open_access(&self) -> Result<(), String> {
        let url = ServerClient::workbench_client()
            .shortcut_access_url()
            .map_err(|_| "Manage access on the local owner computer.")?;
        self.0
            .block_on(open_browser(url.as_str()))
            .then_some(())
            .ok_or_else(|| "Couldn’t open access settings in the browser.".into())
    }
}
