use super::*;
use bruhs_models::{
    environment_parity::{
        DeviceAccessPolicy, SimlockHostSpec, SimlockPoolSnapshot, SimlockProbeResult,
    },
    local_tools::{
        Device, DeviceAction, DeviceCommand, DeviceInventory, DevicePlatform, GrantRequest,
        LocalToolsSnapshot, Principal, ToolGrant, ToolScope,
    },
    logic::keybindings::{Delivery, EnvironmentReply, PendingEdit},
    Uuid,
};
use std::sync::Weak;

mod view;
pub use crate::projects::links;

const READ: Key = "settings-device-read";
const WRITE: Key = "settings-device-change";
const ACCESS: Key = "settings-agent-device-access";
const SCAN: Key = "device-settings-scan";
const LIST: Key = "device-list";
const POOL: Key = "device-simlock-list";
const POLICY: Key = "settings-device-policy";
const STALE: &str = "Device access or configuration changed. Refresh and review again.";

/// A user-reviewed action on the active computer's Simlock pool.
#[derive(Clone)]
pub enum Remote {
    Policy(DeviceAccessPolicy),
    Add(SimlockHostSpec),
    Remove(Uuid),
    Probe(Uuid),
    Release(Uuid),
}

/// Desktop host for active-thread permissions and simulator controls. All calls run on a worker.
pub trait Host: Send + Sync {
    fn linked_sources(&self) -> Arc<[links::Source]> {
        Arc::default()
    }
    fn read_link(&self, _: Uuid, _: links::Request) -> Result<links::Content, String> {
        Err("Linked projects are unavailable.".into())
    }
    fn can_reconnect(&self, _: Uuid) -> bool {
        false
    }
    fn reconnect_link(&self, _: Uuid, _: std::sync::Weak<()>) -> Result<(), String> {
        Err("Reconnecting this environment is unavailable.".into())
    }
    fn project_link(
        &self,
        _: Uuid,
        _: links::Operation,
        _: Weak<()>,
    ) -> Result<links::Update, String> {
        Err("Project thread actions are unavailable.".into())
    }
    fn reply_link(&self, _: Uuid, _: links::Reply, _: std::sync::Weak<()>) -> Result<Uuid, String> {
        Err("Reply access is unavailable.".into())
    }
    /// Check a Projects access token with its computer and keep it in the OS credential store.
    /// The caller saves the returned record. Nothing is kept once `pending` is dropped.
    fn link_projects(&self, _: links::LinkRequest, _: Weak<()>) -> Result<links::Linked, String> {
        Err("Linking projects is unavailable.".into())
    }
    /// Forget a linked computer and its access token.
    fn unlink_projects(&self, _: Uuid) -> Result<(), String> {
        Err("Linking projects is unavailable.".into())
    }
    /// Computers whose keyboard shortcuts are shown and edited here.
    fn shortcut_sources(&self) -> Arc<[links::Source]> {
        Arc::default()
    }
    /// The same as [`Host::link_projects`], for a shortcut access token.
    fn link_shortcuts(&self, _: links::LinkRequest, _: Weak<()>) -> Result<links::Linked, String> {
        Err("Linking keyboard shortcuts is unavailable.".into())
    }
    /// Forget a computer linked for its shortcuts and its access token.
    fn unlink_shortcuts(&self, _: Uuid) -> Result<(), String> {
        Err("Linking keyboard shortcuts is unavailable.".into())
    }
    /// Read every linked computer's shortcuts. `manual` asks the credential
    /// store again for a token it refused before.
    fn read_shortcuts(&self, _manual: bool) -> Vec<EnvironmentReply> {
        Vec::new()
    }
    /// Send one edit to the computers in `pending.targets` that are still linked.
    fn send_shortcut(&self, pending: PendingEdit) -> Delivery {
        Delivery {
            pending,
            replies: Vec::new(),
            error: Some("Linking keyboard shortcuts is unavailable.".into()),
        }
    }
    /// Open `keybindings.json` in the editor of a linked computer.
    fn open_shortcut_file(&self, _: Uuid) -> Result<(), String> {
        Err("Linking keyboard shortcuts is unavailable.".into())
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String>;
    fn set_grant(&self, request: GrantRequest, revoke: Option<&str>) -> Result<(), String>;
    fn inventory(&self, grant: &str) -> Result<DeviceInventory, String>;
    fn power(&self, cmd: DeviceCommand) -> Result<(), String>;
    fn pool(&self) -> Result<SimlockPoolSnapshot, String>;
    fn remote(&self, change: Remote) -> Result<Option<SimlockProbeResult>, String>;
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_devices(mut self, host: impl Host + 'static) -> Self {
        self.devices = Some(Arc::new(host));
        self
    }
}

impl Dock {
    pub(crate) fn install_system_settings(
        &mut self,
        maintenance: Option<Arc<dyn maintenance::MaintenanceHost>>,
        devices: Option<Arc<dyn Host>>,
        owner: OwnerServices,
    ) {
        self.maintenance.host = maintenance;
        self.devices = devices;
        self.environments.host = owner.environments;
        self.backup.host = owner.backup;
        self.vault.host = owner.vault;
        self.vault.accounts = owner.accounts;
        self.diagnostics.attach(owner.receivers);
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Grant,
    Scan,
    Choose(u64),
    Power,
    Manage,
    Policy,
    SelectPolicy(u64),
    Add,
    Label(String),
    Origin(String),
    Save,
    Probe,
    Remove,
    Release,
    Confirm,
    Back,
    Loaded(Weak<()>, Result<Arc<Loaded>, String>),
}
fn action_for(event: Change) -> Action {
    edit(Edit::Devices(event))
}

pub(crate) struct Loaded {
    grant: Option<ToolGrant>,
    inventory: Option<DeviceInventory>,
    pool: Result<SimlockPoolSnapshot, String>,
    message: Option<String>,
}

#[derive(Clone)]
enum Operation {
    Load,
    Grant,
    Scan,
    Power(Device),
    Remote(Remote),
}
struct Job {
    principal: String,
    operation: Operation,
    expected: Option<ToolGrant>,
    pool: Option<SimlockPoolSnapshot>,
}

fn grant(host: &dyn Host, principal: &str) -> Result<Option<ToolGrant>, String> {
    let mut grants = host
        .tools()?
        .grants
        .into_iter()
        .filter(|g| g.scope == ToolScope::Devices && g.principal == principal);
    let result = grants.next();
    if grants.next().is_some() || result.as_ref().is_some_and(|g| g.id.is_empty()) {
        return Err(STALE.into());
    }
    Ok(result)
}

fn power(d: &Device) -> Option<(&'static str, DeviceAction)> {
    match (d.platform, d.state.as_str()) {
        (DevicePlatform::Ios, "Booted") => Some(("Stop", DeviceAction::Shutdown)),
        (DevicePlatform::Ios, "Shutdown") => Some(("Start", DeviceAction::Boot)),
        (DevicePlatform::Android, "device") if d.id.starts_with("emulator-") => {
            Some(("Stop", DeviceAction::Shutdown))
        }
        _ => None,
    }
}
fn valid_spec(spec: &SimlockHostSpec) -> Result<(), String> {
    spec.validate()?;
    let url = url::Url::parse(&spec.origin).map_err(|_| "Check the gateway origin.")?;
    if url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.origin().ascii_serialization() != spec.origin.trim_end_matches('/')
    {
        return Err(
            "Use the gateway origin without a path, credentials, query or fragment.".into(),
        );
    }
    Ok(())
}

fn checked_inventory(host: &dyn Host, id: &str) -> Result<DeviceInventory, String> {
    let inventory = host.inventory(id)?;
    let mut ids = std::collections::HashSet::new();
    if inventory
        .devices
        .iter()
        .any(|d| d.id.is_empty() || !ids.insert((d.platform as u8, d.id.as_str())))
    {
        return Err("The device list is ambiguous. Scan again.".into());
    }
    Ok(inventory)
}

impl Job {
    fn run(self, host: &dyn Host, active: &Weak<()>) -> Result<Loaded, String> {
        let check = || {
            if active.upgrade().is_some() {
                Ok(())
            } else {
                Err(STALE)
            }
        };
        check()?;
        let principal = self.principal;
        let mut current = grant(host, &principal)?;
        let mut message = None;
        let mut inventory = None;
        if !matches!(self.operation, Operation::Load) && self.expected != current {
            return Err(STALE.into());
        }
        check()?;
        match self.operation {
            Operation::Load => {}
            Operation::Grant => {
                let revoke = current.as_ref().map(|g| g.id.as_str());
                host.set_grant(
                    GrantRequest {
                        principal: principal.clone(),
                        scope: ToolScope::Devices,
                    },
                    revoke,
                )?;
                let next = grant(host, &principal)?;
                if current.is_some() == next.is_some() {
                    return Err(STALE.into());
                }
                current = next;
                message = Some(
                    if current.is_some() {
                        "Device access enabled for this thread."
                    } else {
                        "Device access revoked for this thread."
                    }
                    .into(),
                );
            }
            op @ (Operation::Scan | Operation::Power(_)) => {
                let id = &current.as_ref().ok_or(STALE)?.id;
                if let Operation::Power(target) = op {
                    let fresh = checked_inventory(host, id)?;
                    let found = fresh
                        .devices
                        .iter()
                        .find(|d| {
                            d.id == target.id
                                && d.name == target.name
                                && d.platform == target.platform
                                && d.state == target.state
                        })
                        .ok_or(STALE)?;
                    let (_, command) = power(found).ok_or(STALE)?;
                    if grant(host, &principal)? != current {
                        return Err(STALE.into());
                    }
                    check()?;
                    host.power(DeviceCommand {
                        grant_id: id.clone(),
                        device_id: target.id,
                        platform: target.platform,
                        command,
                    })?;
                    message = Some("Power command accepted. Scan again to check progress.".into());
                }
                check()?;
                inventory = Some(checked_inventory(host, id)?);
                if grant(host, &principal)? != current {
                    return Err(STALE.into());
                }
            }
            Operation::Remote(change) => {
                let pool = host.pool()?;
                if Some(&pool) != self.pool.as_ref() {
                    return Err(STALE.into());
                }
                let host_id = match &change {
                    Remote::Probe(id) | Remote::Remove(id) => Some(*id),
                    Remote::Add(spec) => {
                        valid_spec(spec)?;
                        if pool
                            .hosts
                            .iter()
                            .any(|h| h.id == spec.id || h.origin == spec.origin)
                        {
                            return Err("This host is already configured.".into());
                        }
                        None
                    }
                    Remote::Release(id) => {
                        if pool
                            .active_leases
                            .iter()
                            .filter(|l| l.lease_id == *id)
                            .count()
                            != 1
                        {
                            return Err(STALE.into());
                        }
                        None
                    }
                    Remote::Policy(_) => None,
                };
                if let Some(id) = host_id {
                    let mut matches = pool.hosts.iter().filter(|h| h.id == id);
                    let target = matches.next().ok_or(STALE)?;
                    if matches.next().is_some() {
                        return Err(STALE.into());
                    }
                    if matches!(change, Remote::Probe(_)) {
                        valid_spec(target)?;
                    }
                }
                let probe = matches!(change, Remote::Probe(_));
                check()?;
                let reply = host.remote(change)?;
                message = Some(
                    match reply {
                        Some(r) if probe && Some(r.host_id) == host_id => {
                            if r.reachable {
                                "Gateway reachable."
                            } else {
                                "Gateway unavailable."
                            }
                        }
                        None if !probe => "Simlock configuration refreshed.",
                        _ => return Err(STALE.into()),
                    }
                    .into(),
                );
            }
        }
        check()?;
        Ok(Loaded {
            grant: current,
            inventory,
            pool: host.pool(),
            message,
        })
    }
}

#[derive(Default)]
enum Screen {
    #[default]
    Local,
    Remote,
    Policy,
    Add,
}

#[derive(Default)]
pub(in crate::dock) struct Page {
    links: Option<Box<links::Page>>,
    principal: String,
    thread: u64,
    loaded: Option<Arc<Loaded>>,
    pending: Option<Arc<()>>,
    screen: Screen,
    plan: Option<(Operation, String)>,
    label: String,
    origin: String,
    selection: Option<usize>,
    rows: Rows,
    first: u64,
    error: Option<String>,
}

impl Page {
    pub(super) fn review_navigation(&mut self, next: Action, cx: &mut Context<Action>) -> bool {
        self.links
            .as_deref_mut()
            .is_some_and(|page| page.review_navigation(next, cx))
    }
    pub(super) fn back(&self) -> Option<Action> {
        if self.links.is_some() {
            return Some(links::back());
        }
        (self.pending.is_none() && (self.plan.is_some() || !matches!(self.screen, Screen::Local)))
            .then(|| action_for(Change::Back))
    }
    fn pool(&self) -> Option<&SimlockPoolSnapshot> {
        self.loaded.as_deref()?.pool.as_ref().ok()
    }
    fn grant(&self) -> Option<&ToolGrant> {
        self.loaded.as_deref()?.grant.as_ref()
    }
    fn inventory(&self) -> Option<&DeviceInventory> {
        self.loaded.as_deref()?.inventory.as_ref()
    }
    fn remote_enabled(&self, labs: bool) -> bool {
        labs || self.pool().is_some_and(|p| {
            p.policy != DeviceAccessPolicy::Ask
                || !p.hosts.is_empty()
                || !p.active_leases.is_empty()
        })
    }
    fn allowed(&self, sidebar: &Sidebar) -> bool {
        self.principal == sidebar.current
            && sidebar
                .threads
                .get(&self.principal)
                .is_some_and(|t| t.key == self.thread)
            && !self.principal.is_empty()
            && matches!(Principal::parse(&self.principal), Principal::Thread(_))
            && sidebar.live.as_ref().is_some_and(|l| !l.read_only_store())
            && (!sidebar.dock.library.available() || sidebar.dock.library.writable)
    }
    fn request(&mut self, op: Operation, host: Arc<dyn Host>, cx: &mut Context<Action>) {
        let write = !matches!(op, Operation::Load | Operation::Scan);
        let job = Job {
            principal: self.principal.clone(),
            expected: self.grant().cloned(),
            pool: self.pool().cloned(),
            operation: op,
        };
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        self.pending = Some(owner);
        self.error = None;
        let work = move || {
            let result = job.run(&*host, &pending).map(Arc::new);
            action_for(Change::Loaded(pending, result))
        };
        if write {
            if !cx.submit(WRITE, work) {
                self.pending = None;
                self.error = Some("A change is still in progress. Refresh in a moment.".into());
            }
        } else {
            cx.latest(READ, work);
        }
    }
    fn review(&mut self, op: Operation, description: String, cx: &mut Context<Action>) {
        self.plan = Some((op, description));
        cx.focus("device-back");
    }
    fn pick(&self, key: u64) -> Option<usize> {
        let i = usize::try_from(key.checked_sub(self.first)?).ok()?;
        (i < self.rows.items().len()).then_some(i)
    }
    fn input(
        &mut self,
        change: Change,
        writable: bool,
        labs: bool,
        title: &str,
        cx: &mut Context<Action>,
    ) -> Option<Operation> {
        if let Change::Loaded(weak, result) = change {
            if self
                .pending
                .as_ref()
                .is_some_and(|owner| Weak::ptr_eq(&weak, &Arc::downgrade(owner)))
            {
                self.pending = None;
                self.loaded = None;
                match result {
                    Ok(value) => {
                        self.loaded = Some(value);
                        if !matches!(self.screen, Screen::Local)
                            && self.remote_enabled(labs)
                            && self.pool().is_some()
                        {
                            self.screen = Screen::Remote;
                        } else {
                            self.screen = Screen::Local;
                        }
                        self.label.clear();
                        self.origin.clear();
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.screen = Screen::Local;
                    }
                }
                self.rebuild(cx);
            }
            return None;
        }
        if self.pending.is_some() {
            return None;
        }
        self.error = None;
        if self.plan.is_some() {
            if matches!(change, Change::Back) {
                self.plan = None;
                self.rebuild(cx);
            } else if writable && matches!(change, Change::Confirm) {
                return self.plan.take().map(|p| p.0);
            }
            return None;
        }
        if matches!(change, Change::Refresh) {
            return Some(Operation::Load);
        }
        if matches!(change, Change::Back) {
            self.screen = if matches!(self.screen, Screen::Policy | Screen::Add) {
                Screen::Remote
            } else {
                Screen::Local
            };
            self.rebuild(cx);
            return None;
        }
        self.loaded.as_ref()?;
        match (&self.screen, change) {
            (Screen::Local, Change::Manage)
                if self.remote_enabled(labs) && self.pool().is_some() =>
            {
                self.screen = Screen::Remote;
                self.rebuild(cx);
            }
            (_, Change::Choose(id)) => {
                self.selection = self.pick(id);
            }
            _ if !writable => {}
            (Screen::Local, Change::Grant) => {
                let wording = if self.grant().is_some() {
                    "Revoke device access"
                } else {
                    "Allow device inspection and control until you revoke access or restart the host"
                };
                self.review(Operation::Grant, format!("{wording} for “{title}”?"), cx);
            }
            (Screen::Local, Change::Scan) if self.grant().is_some() => {
                return Some(Operation::Scan)
            }
            (Screen::Local, Change::Power) => {
                let d = self.inventory()?.devices.get(self.selection?)?.clone();
                let (verb, _) = power(&d)?;
                let message = format!("{verb} “{}” ({})?", d.name, d.id);
                self.review(Operation::Power(d), message, cx);
            }
            (Screen::Remote, Change::Policy) => {
                self.screen = Screen::Policy;
                self.rebuild(cx);
            }
            (Screen::Remote, Change::Add) => {
                self.screen = Screen::Add;
                cx.focus("device-label");
            }
            (Screen::Add, Change::Label(text)) => self.label = text,
            (Screen::Add, Change::Origin(text)) => self.origin = text,
            (Screen::Add, Change::Save) => {
                let spec = SimlockHostSpec {
                    label: self.label.trim().into(),
                    origin: self.origin.trim().trim_end_matches('/').into(),
                    ..Default::default()
                };
                if let Err(e) = valid_spec(&spec) {
                    self.error = Some(e);
                    return None;
                }
                let message = format!(
                    "Add “{}” at {} for up to two devices with 30-minute leases?",
                    spec.label, spec.origin
                );
                self.review(Operation::Remote(Remote::Add(spec)), message, cx);
            }
            (Screen::Policy, Change::SelectPolicy(id)) => {
                let (key, name) = DeviceAccessPolicy::CHOICES.get(self.pick(id)?)?;
                let policy = DeviceAccessPolicy::from_key(key)?;
                let note = if policy == DeviceAccessPolicy::Off {
                    " This releases active leases."
                } else {
                    ""
                };
                self.review(
                    Operation::Remote(Remote::Policy(policy)),
                    format!("Set Simlock access to “{name}”?{note}"),
                    cx,
                );
            }
            (Screen::Remote, choice @ (Change::Probe | Change::Remove | Change::Release)) => {
                let index = self.selection?;
                let pool = self.pool()?;
                let (action, message) = if matches!(choice, Change::Release) {
                    let lease = pool
                        .active_leases
                        .get(index.checked_sub(pool.hosts.len())?)?;
                    (
                        Remote::Release(lease.lease_id),
                        format!("Release {} on “{}”?", lease.device_id, lease.host_label),
                    )
                } else {
                    let h = pool.hosts.get(index)?;
                    if matches!(choice, Change::Probe) {
                        (
                            Remote::Probe(h.id),
                            format!("Test the connection to “{}” at {}?", h.label, h.origin),
                        )
                    } else {
                        (
                            Remote::Remove(h.id),
                            format!(
                                "Remove “{}” ({}) and release its active leases?",
                                h.label, h.origin
                            ),
                        )
                    }
                };
                self.review(Operation::Remote(action), message, cx);
            }
            _ => {}
        }
        None
    }
}

impl Sidebar {
    pub(crate) fn linked_devices_page(&self) -> Option<&links::Page> {
        if !matches!(self.dock.overlay, Overlay::Settings(_)) {
            return None;
        }
        self.dock.settings.devices.as_deref()?.links.as_deref()
    }

    pub(crate) fn linked_devices_slot(&mut self) -> Option<&mut Option<Box<links::Page>>> {
        if !matches!(self.dock.overlay, Overlay::Settings(_)) {
            return None;
        }
        let page = self.dock.settings.devices.as_deref_mut()?;
        if page.plan.is_some() || page.pending.is_some() || !matches!(page.screen, Screen::Local) {
            return None;
        }
        Some(&mut page.links)
    }
    pub(crate) fn devices_available(&self) -> bool {
        Offered::of(&self.dock).has(DEVICES)
    }
    pub(super) fn open_simlock_settings(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.open_device_settings(origin, cx);
        if let Some(page) = self.dock.settings.devices.as_deref_mut() {
            page.screen = Screen::Remote;
        }
    }
    pub(super) fn open_device_settings(&mut self, origin: Key, cx: &mut Context<Action>) {
        let Some(host) = self
            .dock
            .devices
            .clone()
            .filter(|_| self.devices_available())
        else {
            return;
        };
        let mut page = Box::new(Page {
            principal: self.current.clone(),
            thread: self.threads[&self.current].key,
            ..Page::default()
        });
        page.request(Operation::Load, host, cx);
        self.dock.settings = Settings {
            devices: Some(page),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        cx.focus("settings-devices");
    }
    pub(super) fn edit_devices(&mut self, change: Change, cx: &mut Context<Action>) {
        if !matches!(self.dock.overlay, Overlay::Settings(_)) {
            return;
        }
        let Some(host) = self.dock.devices.clone() else {
            return;
        };
        let Some(page) = self.dock.settings.devices.as_deref() else {
            return;
        };
        if page.principal != self.current || self.threads[&self.current].key != page.thread {
            return;
        }
        let writable = page.allowed(self);
        let title = &self.threads[&self.current].title;
        let Some(page) = self.dock.settings.devices.as_deref_mut() else {
            return;
        };
        if let Some(op) = page.input(change, writable, self.dock.simlock_hosts, title, cx) {
            page.request(op, host, cx);
        }
        if let Some(pool) = page.pool() {
            self.dock.simlock_configured = !pool.hosts.is_empty();
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
