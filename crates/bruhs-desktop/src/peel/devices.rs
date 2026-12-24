#[path = "devices/links.rs"]
mod links;
use super::automations::owner;
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::{DeviceCommand, DeviceInventory, GrantRequest, LocalToolsSnapshot},
    logic::keybindings::{Delivery, EnvironmentReply, PendingEdit},
};
use bruhs_peel::chat::devices::{self, Remote};

const UNAVAILABLE: &str = "Couldn’t read device access. Check the local service and refresh.";
const CHANGED: &str = "Couldn’t confirm this change. Refresh before trying again.";
#[derive(Default)]
pub(super) struct Links {
    pub(super) projects: Option<serde_json::Value>,
    pub(super) shortcuts: Option<serde_json::Value>,
}

pub(super) struct Host(tokio::runtime::Handle, links::Sources, links::Shortcuts);
impl Host {
    pub(super) fn new(runtime: tokio::runtime::Handle, links: Links) -> Self {
        Self(
            runtime,
            links::Sources::restore(links.projects),
            links::Shortcuts::restore(links.shortcuts),
        )
    }
}

impl devices::Host for Host {
    fn linked_sources(&self) -> std::sync::Arc<[devices::links::Source]> {
        self.1.displayed()
    }
    fn read_link(
        &self,
        id: bruhs_models::Uuid,
        request: devices::links::Request,
    ) -> Result<devices::links::Content, String> {
        self.1.read(&self.0, id, request)
    }
    fn link_projects(
        &self,
        request: devices::links::LinkRequest,
        pending: std::sync::Weak<()>,
    ) -> Result<devices::links::Linked, String> {
        self.1.link(&self.0, request, pending)
    }
    fn unlink_projects(&self, id: bruhs_models::Uuid) -> Result<(), String> {
        self.1.unlink(id)
    }
    fn shortcut_sources(&self) -> std::sync::Arc<[devices::links::Source]> {
        self.2.displayed()
    }
    fn link_shortcuts(
        &self,
        request: devices::links::LinkRequest,
        pending: std::sync::Weak<()>,
    ) -> Result<devices::links::Linked, String> {
        self.2.link(&self.0, request, pending)
    }
    fn unlink_shortcuts(&self, id: bruhs_models::Uuid) -> Result<(), String> {
        self.2.unlink(id)
    }
    fn read_shortcuts(&self, manual: bool) -> Vec<EnvironmentReply> {
        self.2.read(&self.0, manual)
    }
    fn send_shortcut(&self, pending: PendingEdit) -> Delivery {
        self.2.send(&self.0, pending)
    }
    fn open_shortcut_file(&self, id: bruhs_models::Uuid) -> Result<(), String> {
        self.2.open_file(&self.0, id)
    }
    fn can_reconnect(&self, id: bruhs_models::Uuid) -> bool {
        self.1.can_reconnect(id)
    }
    fn reconnect_link(
        &self,
        id: bruhs_models::Uuid,
        pending: std::sync::Weak<()>,
    ) -> Result<(), String> {
        self.1.reconnect(&self.0, id, pending)
    }
    fn project_link(
        &self,
        id: bruhs_models::Uuid,
        operation: devices::links::Operation,
        pending: std::sync::Weak<()>,
    ) -> Result<devices::links::Update, String> {
        self.1.project(&self.0, id, operation, pending)
    }
    fn reply_link(
        &self,
        id: bruhs_models::Uuid,
        reply: devices::links::Reply,
        pending: std::sync::Weak<()>,
    ) -> Result<bruhs_models::Uuid, String> {
        self.1.reply(&self.0, id, reply, pending)
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        self.0
            .block_on(owner()?.tool_snapshot())
            .map_err(|_| UNAVAILABLE.into())
    }
    fn set_grant(&self, request: GrantRequest, revoke: Option<&str>) -> Result<(), String> {
        self.0
            .block_on(owner()?.set_tool_grant(&request, revoke))
            .map_err(|_| CHANGED.into())
    }
    fn inventory(&self, grant: &str) -> Result<DeviceInventory, String> {
        self.0
            .block_on(owner()?.device_inventory(grant))
            .map_err(|_| "Couldn’t scan local devices. Check this thread’s access.".into())
    }
    fn power(&self, cmd: DeviceCommand) -> Result<(), String> {
        self.0
            .block_on(owner()?.device_power(&cmd))
            .map_err(|_| CHANGED.into())
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        self.0.block_on(owner()?.simlock_snapshot()).map_err(|_| {
            "The Simlock pool is unavailable. Check the local service and refresh.".into()
        })
    }
    fn remote(&self, change: Remote) -> Result<Option<SimlockProbeResult>, String> {
        let client = owner()?;
        self.0
            .block_on(async {
                match change {
                    Remote::Policy(p) => client.simlock_set_policy(p).await.map(|_| None),
                    Remote::Add(spec) => client.simlock_upsert_host(&spec).await.map(|_| None),
                    Remote::Remove(id) => client.simlock_remove_host(id).await.map(|_| None),
                    Remote::Probe(id) => client.simlock_probe_host(id).await.map(Some),
                    Remote::Release(id) => client.simlock_release_lease(id).await.map(|()| None),
                }
            })
            .map_err(|_| CHANGED.into())
    }
}
