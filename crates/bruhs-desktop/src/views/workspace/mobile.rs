//! Native session owner and narrow phone broker. Never reads companion-server threads.
mod controls;
mod linked_drafts;
#[cfg(test)]
mod tests;
use super::*;
use bruhs_core::mobile::{
    authority::{MobileAuthority, MobileLaunch, MobilePairingOffer},
    MobileError, MobileHost, MobileHostConfig, MobileIdentity, MobilePending, MobileQr,
    MobileResult, MobileTransport,
};
use bruhs_models::{mobile::*, num::ToFloatLossy};
use std::time::Duration;

#[cfg(test)]
use crate::views::usage::mobile::mobile_limits;

fn default_environment_icon() -> String {
    "laptop".into()
}

fn default_require_approval() -> bool {
    true
}

/// Persisted environment identity and device approval preferences for Settings → Access.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct AccessPreferences {
    #[serde(default = "default_environment_icon")]
    pub environment_icon: String,
    #[serde(default = "default_require_approval")]
    pub require_device_approval: bool,
    pub hold_webhooks_while_offline: bool,
    pub publish_agent_activity: bool,
    #[serde(default = "default_require_approval")]
    pub preview_tunnel: bool,
    pub relay_url: String,
}

impl Default for AccessPreferences {
    fn default() -> Self {
        Self {
            environment_icon: default_environment_icon(),
            require_device_approval: default_require_approval(),
            hold_webhooks_while_offline: false,
            publish_agent_activity: false,
            preview_tunnel: true,
            relay_url: String::new(),
        }
    }
}

impl AccessPreferences {
    pub(super) fn to_relay_config(&self) -> bruhs_models::environment_parity::RelayConfig {
        let url = self.relay_url.trim().to_owned();
        bruhs_models::environment_parity::RelayConfig {
            enabled: !url.is_empty(),
            relay_url: url,
            environment_label: self.environment_icon.clone(),
            publish_agent_activity: self.publish_agent_activity,
            preview_tunnel: self.preview_tunnel,
            require_device_approval: self.require_device_approval,
            hold_webhooks_while_offline: self.hold_webhooks_while_offline,
            max_hold_hours: 24,
        }
    }

    pub(super) const ICONS: &[(&str, &str)] = &[
        ("laptop", "Laptop"),
        ("desktop", "Desktop"),
        ("mac-mini", "Mac Mini"),
        ("studio", "Mac Studio"),
        ("server", "Server"),
        ("cloud", "Cloud / VM"),
        ("linux", "Linux"),
        ("terminal", "Terminal"),
    ];
}

enum Connection {
    Off,
    Starting(bruhs_models::Uuid),
    Connected {
        id: bruhs_models::Uuid,
        host: MobileHost,
    },
    Stopping(bruhs_models::Uuid),
}
/// How phones reach this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PhoneMode {
    /// Bruhs Connect: the phone pins this computer's key. No certificate or tunnel.
    SameNetwork,
    /// Separately paired phones can also reach the host through relay.bruhs.ai.
    Remote,
    /// A trusted HTTPS proxy (such as Tailscale Serve) forwards to a loopback listener.
    HttpsProxy,
    /// This computer serves a certificate the phone already trusts.
    DirectTls,
}
/// Device lifetimes offered when pairing. Each use renews the device for its lifetime.
const LIFETIMES: [(&str, &str, u64); 4] = [
    ("mobile-lifetime-hour", "1 hour", 60 * 60),
    ("mobile-lifetime-day", "1 day", 24 * 60 * 60),
    ("mobile-lifetime-week", "7 days", 7 * 24 * 60 * 60),
    ("mobile-lifetime-month", "30 days", 30 * 24 * 60 * 60),
];
/// Bruhs Connect keeps its own key and device list beside the other modes' list,
/// so trying another mode never signs out same-network phones.
fn connect_dir() -> MobileResult<PathBuf> {
    crate::paths::desktop_state_file()
        .and_then(|p| p.parent().map(|p| p.join("mobile/connect")))
        .ok_or_else(|| MobileError::Invalid("The private app data folder is unavailable.".into()))
}
fn load_bruhs_relay_token() -> MobileResult<String> {
    let unavailable = || {
        MobileError::Invalid(
        "Remote needs a private Bruhs relay token on this computer. Use Same network for local access.".into()
    )
    };
    let path = bruhs_os::BaseDirs::new()
        .ok_or_else(unavailable)?
        .data_dir()
        .join("Bruhs Connect/relay.bruhs.ai.token");
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| unavailable())?;
    if !metadata.is_file() || metadata.len() > 514 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(unavailable());
        }
    }
    let token = std::fs::read_to_string(path).map_err(|_| unavailable())?;
    Ok(token.trim_end().to_owned())
}

#[derive(Default, PartialEq, Eq)]
enum DeviceAction {
    #[default]
    List,
    Pair,
    Revoke(bruhs_models::Uuid),
}

pub(super) struct MobileUi {
    device_action: DeviceAction,
    show_address: bool,
    launch: MobileLaunch,
    mode: PhoneMode,
    lifetime: usize,
    connection: Connection,
    origin: Entity<InputState>,
    bind: Entity<InputState>,
    certificate: Entity<InputState>,
    key: Entity<InputState>,
    relay_url_input: Entity<InputState>,
    relay_notice: Option<String>,
    held_webhooks: usize,
    scopes: MobileScopes,
    offer: Option<(MobilePairingOffer, Arc<MobileQr>)>,
    error: Option<String>,
    worker: Option<Task<()>>,
    watcher: Option<Task<()>>,
    expiry: Option<Task<()>>,
    linked_drafts: BTreeMap<bruhs_models::Uuid, linked_drafts::LinkedDraft>,
    // Recent folders can predate the persisted project index. Issue opaque IDs
    // for the lifetime of this host, and recheck membership at creation time.
    project_ids: BTreeMap<String, bruhs_models::Uuid>,
    scratch_owners: BTreeMap<String, bruhs_models::Uuid>,
}
impl MobileUi {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        fn field(value: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
            cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_value(value, window, cx);
                input
            })
        }
        Self {
            launch: MobileLaunch::process_owner(),
            device_action: DeviceAction::List,
            show_address: false,
            connection: Connection::Off,
            origin: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://phone.example.com")),
            bind: field("127.0.0.1:7411", window, cx),
            certificate: field("", window, cx),
            key: field("", window, cx),
            relay_url_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("https://relay.example.com")),
            relay_notice: None,
            held_webhooks: 0,
            mode: PhoneMode::SameNetwork,
            lifetime: LIFETIMES.len() - 1,
            scopes: [MobileScope::Read].into(),
            offer: None,
            error: None,
            worker: None,
            watcher: None,
            expiry: None,
            linked_drafts: BTreeMap::new(),
            project_ids: BTreeMap::new(),
            scratch_owners: BTreeMap::new(),
        }
    }
    fn reset_permissions(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.retain(|scope| *scope == MobileScope::Read);
        }
    }
    fn host(&self) -> Option<&MobileHost> {
        if let Connection::Connected { host, .. } = &self.connection {
            Some(host)
        } else {
            None
        }
    }
    fn current(&self, id: bruhs_models::Uuid) -> bool {
        matches!(self.connection,Connection::Connected{id:current,..} if id==current)
    }
}
impl Workspace {
    pub(super) fn sync_mobile_offer(&mut self) {
        let pairing_visible = if self.settings_visible() {
            self.settings_section == SettingsSection::Access
        } else {
            self.active_view == AppView::Automations
        };
        let expired = self.mobile.offer.as_ref().is_some_and(|(offer, _)| {
            !pairing_visible
                || !self
                    .mobile
                    .host()
                    .is_some_and(|host| host.authority().pairing_pending(offer.id))
        });
        if !pairing_visible || expired {
            // Optional grants belong to this pairing, never the next phone.
            self.mobile.reset_permissions();
            self.mobile.device_action = DeviceAction::List;
            self.close_mobile_offer();
        }
    }
    fn close_mobile_offer(&mut self) {
        if let Some((offer, _)) = self.mobile.offer.take() {
            if let Some(host) = self.mobile.host() {
                host.authority().cancel_pairing(offer.id);
            }
        }
        self.mobile.expiry = None;
    }
    fn start_mobile(&mut self, cx: &mut Context<'_, Self>) {
        if !matches!(self.mobile.connection, Connection::Off) {
            return;
        }
        /// What to start; Bruhs Connect's key and address are resolved off the UI thread.
        enum Plan {
            Configured(MobileHostConfig, PathBuf, MobileLaunch),
            SameNetwork(PathBuf),
        }
        let remote = self.mobile.mode == PhoneMode::Remote;
        let result = (|| {
            if remote {
                // Separate keys and grants keep local-only pairings local.
                return Ok(Plan::SameNetwork(connect_dir()?.join("remote")));
            }
            if self.mobile.mode == PhoneMode::SameNetwork {
                return Ok(Plan::SameNetwork(connect_dir()?));
            }
            let bind = self.mobile.bind.read(cx).value().parse().map_err(|_| {
                MobileError::Invalid(
                    "Enter an IP address and port, for example 127.0.0.1:7411.".into(),
                )
            })?;
            let origin = self.mobile.origin.read(cx).value().parse().map_err(|_| {
                MobileError::Invalid("Enter an HTTPS address your phone trusts.".into())
            })?;
            let transport = if self.mobile.mode == PhoneMode::HttpsProxy {
                MobileTransport::HttpsProxy
            } else {
                MobileTransport::DirectTls {
                    certificate: PathBuf::from(self.mobile.certificate.read(cx).value().as_str()),
                    private_key: PathBuf::from(self.mobile.key.read(cx).value().as_str()),
                }
            };
            let path = crate::paths::desktop_state_file()
                .and_then(|p| p.parent().map(|p| p.join("mobile/devices.json")))
                .ok_or_else(|| {
                    MobileError::Invalid("The private app data folder is unavailable.".into())
                })?;
            Ok::<_, MobileError>(Plan::Configured(
                MobileHostConfig {
                    bind,
                    origin,
                    transport,
                },
                path,
                self.mobile.launch.clone(),
            ))
        })();
        let plan = match result {
            Ok(config) => config,
            Err(error) => {
                self.mobile.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let id = bruhs_models::Uuid::new_v4();
        self.mobile.connection = Connection::Starting(id);
        self.mobile.error = None;
        let (send, receive) = tokio::sync::oneshot::channel();
        cx.global::<DesktopState>().runtime.spawn(async move {
            let result = async {
                let (config, path, launch) = match plan {
                    Plan::Configured(config, path, launch) => (config, path, launch),
                    Plan::SameNetwork(dir) => {
                        let (identity, origin, dir) = tokio::task::spawn_blocking(move || {
                            let identity =
                                MobileIdentity::load_or_create(&dir.join("identity.json"))?;
                            let origin = bruhs_core::mobile::same_network_origin(
                                bruhs_core::mobile::CONNECT_PORT,
                            )?;
                            Ok::<_, MobileError>((identity, origin, dir))
                        })
                        .await
                        .map_err(|_| MobileError::Storage)??;
                        let launch = MobileLaunch::persistent(identity.owner());
                        (
                            MobileHostConfig {
                                bind: std::net::SocketAddr::from((
                                    std::net::Ipv6Addr::UNSPECIFIED,
                                    bruhs_core::mobile::CONNECT_PORT,
                                )),
                                origin,
                                transport: MobileTransport::Pinned(identity),
                            },
                            dir.join("devices.json"),
                            launch,
                        )
                    }
                };
                let token = if remote {
                    Some(
                        tokio::task::spawn_blocking(load_bruhs_relay_token)
                            .await
                            .map_err(|_| MobileError::Storage)??,
                    )
                } else {
                    None
                };
                let authority = MobileAuthority::open(path, launch).await?;
                let started = match token {
                    Some(token) => MobileHost::start_remote(config, authority.clone(), token).await,
                    None => MobileHost::start(config, authority.clone()).await,
                };
                match started {
                    Ok(host) => Ok(host),
                    Err(error) => {
                        authority.release().await;
                        Err(error)
                    }
                }
            }
            .await;
            if let Err(Ok((host, _))) = send.send(result) {
                host.shutdown().await;
            }
        });
        cx.spawn(async move|this,cx|{if let Ok(result)=receive.await{let _=this.update(cx,|this,cx|{
            if !matches!(this.mobile.connection,Connection::Starting(current) if id==current){return;}
            match result {Ok((host,requests))=>this.attach_mobile(id,host,requests,cx),Err(error)=>{this.mobile.connection=Connection::Off;this.mobile.error=Some(error.to_string());}}
            cx.notify();
        });}}).detach();
        cx.notify();
    }
    fn attach_mobile(
        &mut self,
        id: bruhs_models::Uuid,
        host: MobileHost,
        mut requests: tokio::sync::mpsc::Receiver<MobilePending>,
        cx: &mut Context<'_, Self>,
    ) {
        let mut changes = host.authority().changes();
        let mut failures = host.authority().failures();
        self.mobile.connection = Connection::Connected { id, host };
        self.mobile.linked_drafts.clear();
        self.mobile.project_ids.clear();
        self.mobile.scratch_owners.clear();
        self.mobile.worker = Some(cx.spawn(async move |this, cx| {
            while let Some(pending) = requests.recv().await {
                if pending.is_closed() {
                    continue;
                }
                if this
                    .update(cx, |this, cx| {
                        if this.mobile.current(id) {
                            this.handle_mobile(id, pending, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        self.mobile.watcher = Some(cx.spawn(async move |this, cx| loop {
            let changed = async {
                tokio::select! {r=changes.changed()=>r,r=failures.changed()=>r}
            };
            if changed.await.is_err() {
                break;
            }
            if this
                .update(cx, |this, cx| {
                    if !this.mobile.current(id) {
                        return false;
                    }
                    this.sync_mobile_offer();
                    if let Some(host) = this.mobile.host() {
                        if let Err(error) = host.authority().healthy() {
                            this.mobile.error = Some(error.to_string());
                        }
                    }
                    cx.notify();
                    true
                })
                .ok()
                != Some(true)
            {
                break;
            }
        }));
    }
    fn stop_mobile(&mut self, cx: &mut Context<'_, Self>) {
        self.close_mobile_offer();
        self.mobile.reset_permissions();
        self.mobile.device_action = DeviceAction::List;
        self.mobile.show_address = false;
        self.mobile.worker = None;
        self.mobile.watcher = None;
        let old = std::mem::replace(&mut self.mobile.connection, Connection::Off);
        if let Connection::Connected { id, host } = old {
            host.stop_now();
            self.mobile.connection = Connection::Stopping(id);
            let (send, receive) = tokio::sync::oneshot::channel();
            cx.global::<DesktopState>().runtime.spawn(async move {
                host.shutdown().await;
                let _ = send.send(());
            });
            cx.spawn(async move |this, cx| {
                let _ = receive.await;
                let _ = this.update(cx, |this, cx| {
                    if matches!(this.mobile.connection,Connection::Stopping(current) if current==id)
                    {
                        this.mobile.connection = Connection::Off;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }
    fn offer_mobile(&mut self, cx: &mut Context<'_, Self>) {
        self.close_mobile_offer();
        let result = (|| {
            let host = self.mobile.host().ok_or(MobileError::Disabled)?;
            let (_, _, seconds) = LIFETIMES
                .get(self.mobile.lifetime)
                .copied()
                .ok_or_else(|| MobileError::Invalid("Choose a device lifetime.".into()))?;
            let offer =
                host.begin_pairing(self.mobile.scopes.clone(), Duration::from_secs(seconds))?;
            match MobileQr::encode(&offer) {
                Ok(qr) => Ok((offer, Arc::new(qr))),
                Err(error) => {
                    host.authority().cancel_pairing(offer.id);
                    Err(error)
                }
            }
        })();
        match result {
            Ok(offer) => {
                let offer_id = offer.0.id;
                self.mobile.offer = Some(offer);
                self.mobile.error = None;
                self.mobile.expiry = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(bruhs_core::mobile::PAIRING_LIFETIME)
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if this
                            .mobile
                            .offer
                            .as_ref()
                            .is_some_and(|(o, _)| o.id == offer_id)
                        {
                            this.close_mobile_offer();
                            cx.notify();
                        }
                    });
                }));
            }
            Err(error) => self.mobile.error = Some(error.to_string()),
        }
        cx.notify();
    }
    pub(super) fn smoke_mobile_start(&mut self, cx: &mut Context<'_, Self>) {
        self.start_mobile(cx);
    }
    pub(super) fn smoke_mobile_pair(&mut self, cx: &mut Context<'_, Self>) {
        self.offer_mobile(cx);
    }
    /// Deletes the Bruhs Connect key; the next same-network start makes a new one,
    /// and its new owner id signs out every phone paired with the old key.
    fn reset_connect_key(&mut self, cx: &mut Context<'_, Self>) {
        if !matches!(self.mobile.connection, Connection::Off) {
            return;
        }
        self.mobile.error = connect_dir()
            .and_then(|dir| MobileIdentity::reset(&dir.join("identity.json")))
            .err()
            .map(|error| error.to_string());
        cx.notify();
    }
    fn revoke_mobile(&mut self, id: bruhs_models::Uuid, cx: &mut Context<'_, Self>) {
        let Some(host) = self.mobile.host() else {
            return;
        };
        let authority = host.authority();
        if let Err(error) = authority.revoke_now(id) {
            self.mobile.error = Some(error.to_string());
            cx.notify();
            return;
        }
        let (send, receive) = tokio::sync::oneshot::channel();
        cx.global::<DesktopState>().runtime.spawn(async move {
            let _ = send.send(authority.persist_revocation().await);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(error)) = receive.await {
                let _ = this.update(cx, |this, cx| {
                    this.mobile.error = Some(error.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }
    fn mobile_thread_visible(
        &self,
        thread: &DesktopThread,
        device: bruhs_models::Uuid,
        cx: &App,
    ) -> bool {
        thread.chat.read(cx).project_scoped
            || self.mobile.scratch_owners.get(&thread.id) == Some(&device)
    }

    fn mobile_thread<'a>(
        &'a self,
        id: &str,
        device: bruhs_models::Uuid,
        cx: &App,
    ) -> MobileResult<&'a DesktopThread> {
        self.threads
            .iter()
            .find(|thread| thread.id == id && self.mobile_thread_visible(thread, device, cx))
            .ok_or_else(|| {
                MobileError::Conflict(
                    "This project thread is no longer available. Reload the thread list.".into(),
                )
            })
    }
    fn mobile_summary(thread: &DesktopThread, cx: &App) -> MobileThread {
        let chat = thread.chat.read(cx);
        MobileThread {
            context: chat.latest_context_reading(),
            last_turn: chat.mobile_last_turn(),
            model: crate::views::chat::mobile_label(&chat.model_id, 256),
            branch: crate::views::chat::mobile_label(
                thread.branch.as_deref().unwrap_or_default(),
                256,
            ),
            id: thread.id.clone(),
            title: crate::views::chat::mobile_label(&chat.thread_title, 512),
            project: crate::views::chat::mobile_label(&thread.project_name, 512),
            updated_at_ms: thread.updated_at_ms.as_millis(),
            state: chat.mobile_state(),
            needs_answer: chat.mobile_needs_answer(),
        }
    }
    fn mobile_projects(&mut self, device: bruhs_models::Uuid, cx: &App) -> Vec<MobileProject> {
        let mut previous = std::mem::take(&mut self.mobile.project_ids);
        self.listed_projects()
            .into_iter()
            .map(|project| {
                let id = previous
                    .remove(&project.path)
                    .unwrap_or_else(bruhs_models::Uuid::new_v4);
                let current = self.active_thread().is_some_and(|t| {
                    t.project_path == project.path && self.mobile_thread_visible(t, device, cx)
                });
                let branch = self
                    .threads
                    .iter()
                    .filter(|t| {
                        t.project_path == project.path
                            && t.branch.is_some()
                            && self.mobile_thread_visible(t, device, cx)
                            && t.chat.read(cx).worktree_path.is_none()
                    })
                    .max_by_key(|t| t.updated_at_ms)
                    .and_then(|t| t.branch.as_deref())
                    .map(|name| crate::views::chat::mobile_label(name, 96));
                self.mobile.project_ids.insert(project.path, id);
                MobileProject {
                    current,
                    branch,
                    id,
                    name: crate::views::chat::mobile_label(&project.name, 128),
                }
            })
            .collect()
    }

    fn mobile_models(
        &self,
        thread_id: Option<&str>,
        project_id: Option<bruhs_models::Uuid>,
        device: bruhs_models::Uuid,
        cx: &App,
    ) -> MobileResult<Vec<bruhs_models::runtime_models::ModelChoice>> {
        use bruhs_models::runtime_models::ModelChoice;
        let mut choices = Vec::new();
        let path = if let Some(id) = thread_id {
            let chat = self.mobile_thread(id, device, cx)?.chat.read(cx);
            choices = chat.available_picker_models();
            chat.settings_project_path().to_owned()
        } else if let Some(id) = project_id {
            self.listed_projects()
                .into_iter()
                .find(|p| self.mobile.project_ids.get(&p.path) == Some(&id))
                .ok_or_else(|| MobileError::Conflict("Choose the project again.".into()))?
                .path
        } else {
            String::new()
        };
        let prefs =
            bruhs_core::agent_extensions::availability::ProviderAvailability::load_for_project(
                Path::new(&path),
            )
            .map_err(|_| MobileError::Unavailable)?;
        // New drafts resolve against the workspace catalog. A chat can also
        // have runtime-discovered models from its own desktop picker.
        choices.extend(self.thread_catalog.models.iter().map(|m| ModelChoice {
            id: m.id.clone(),
            label: m.label.clone(),
            provider: m.provider,
        }));
        let mut seen = std::collections::BTreeSet::new();
        let mut remaining = 31 * 1024;
        choices.retain_mut(|m| {
            if !prefs.enabled(m.provider)
                || m.id.is_empty()
                || m.id.len() > 256
                || m.id.chars().any(|ch| {
                    ch.is_control()
                        || ch.is_whitespace()
                        || bruhs_models::imports::is_hidden_char(ch)
                })
                || !seen.insert(m.id.clone())
            {
                return false;
            }
            m.label = crate::views::chat::mobile_label(&m.label, 128);
            let size = serde_json::to_vec(m).map_or(usize::MAX, |bytes| bytes.len() + 1);
            if size > remaining {
                return false;
            }
            remaining -= size;
            true
        });
        Ok(choices)
    }

    fn read_mobile(
        &mut self,
        read: &MobileRead,
        device: bruhs_models::Uuid,
        cx: &App,
    ) -> MobileResult<MobileReadReply> {
        match read {
            MobileRead::Console => Ok(MobileReadReply::Console(
                self.terminal_panel
                    .read(cx)
                    .active_session(cx)
                    .and_then(|view| {
                        let view = view.read(cx);
                        Some(MobileConsole {
                            session: view.info.id.parse().ok()?,
                            text: view.shared_screen()?,
                        })
                    }),
            )),
            MobileRead::Terminal => Ok(MobileReadReply::Terminal(
                self.terminal_panel
                    .read(cx)
                    .active_session(cx)
                    .and_then(|view| view.read(cx).shared_screen()),
            )),
            MobileRead::Models {
                thread_id,
                project_id,
            } => self
                .mobile_models(thread_id.as_deref(), *project_id, device, cx)
                .map(MobileReadReply::Models),
            MobileRead::Projects => Ok(MobileReadReply::Projects(self.mobile_projects(device, cx))),
            MobileRead::Limits { .. } | MobileRead::History(_) => Err(MobileError::Unavailable),
            MobileRead::LinkedDraft { link_id } => self.mobile_link_status(device, *link_id),
            MobileRead::Threads { offset } => {
                let mut threads = Vec::new();
                let mut used = 128;
                let mut count = 0;
                let mut more = false;
                for thread in self
                    .threads
                    .iter()
                    .filter(|thread| self.mobile_thread_visible(thread, device, cx))
                    .skip(*offset)
                {
                    let row = Self::mobile_summary(thread, cx);
                    let bytes = serde_json::to_vec(&row)
                        .map_err(|_| MobileError::Unavailable)?
                        .len()
                        + 1;
                    if threads.is_empty() && used + bytes > RESPONSE_BYTES {
                        return Err(MobileError::Invalid("A desktop thread identifier is too large for mobile preview. Review or reimport that thread on the laptop.".into()));
                    }
                    if count >= PAGE_SIZE || used + bytes > RESPONSE_BYTES {
                        more = true;
                        break;
                    }
                    used += bytes;
                    count += 1;
                    threads.push(row);
                }
                Ok(MobileReadReply::Threads(MobileThreadPage {
                    threads,
                    next_offset: more.then_some(offset + count),
                }))
            }
            MobileRead::Thread { thread_id, before } => {
                let thread = self.mobile_thread(thread_id, device, cx)?;
                Ok(MobileReadReply::Thread(Box::new(
                    thread
                        .chat
                        .read(cx)
                        .mobile_snapshot(Self::mobile_summary(thread, cx), *before)?,
                )))
            }
            MobileRead::Message {
                thread_id,
                index,
                reference,
                offset,
                revision,
            } => {
                let thread = self.mobile_thread(thread_id, device, cx)?;
                Ok(MobileReadReply::Text(thread.chat.read(cx).mobile_message(
                    *index,
                    reference,
                    *offset,
                    revision.as_deref(),
                )?))
            }
            MobileRead::Diff { .. } | MobileRead::QuestionLink(_) => Err(MobileError::Invalid(
                "Project reads must resolve the native working folder first.".into(),
            )),
        }
    }

    fn mobile_project_source(
        &self,
        read: &MobileRead,
        device: bruhs_models::Uuid,
        cx: &App,
    ) -> MobileResult<(PathBuf, Option<MobileProjectLink>)> {
        match read {
            MobileRead::Diff { thread_id, .. } => {
                let chat = self.mobile_thread(thread_id, device, cx)?.chat.read(cx);
                Ok((PathBuf::from(&chat.project_path), None))
            }
            MobileRead::QuestionLink(read) => {
                let chat = self
                    .mobile_thread(&read.thread_id, device, cx)?
                    .chat
                    .read(cx);
                Ok((
                    PathBuf::from(&chat.project_path),
                    Some(chat.mobile_question_link(read)?),
                ))
            }
            _ => Err(MobileError::Unavailable),
        }
    }
    fn handle_mobile(
        &mut self,
        id: bruhs_models::Uuid,
        pending: MobilePending,
        cx: &mut Context<'_, Self>,
    ) {
        if pending.is_closed() {
            return;
        }
        match pending {
            MobilePending::Command {
                lease,
                ticket,
                respond,
            } => {
                let device = lease.id();
                let mut link_work = None;
                let mut model_change = None;
                let result = lease.authority().commit(&lease, &ticket, |action| {
                    let thread_id = match action {
                        MobileAction::TerminalInput { session, input } => {
                            let active =
                                self.terminal_panel.read(cx).active_session(cx).ok_or_else(
                                    || MobileError::Conflict("No terminal is active.".into()),
                                )?;
                            active.read(cx).remote_input(*session, input)?;
                            return Ok(MobileCommandOutcome::Accepted { queued: true });
                        }
                        MobileAction::SetModel {
                            thread_id, model, ..
                        } => {
                            if !self
                                .mobile_models(Some(thread_id), None, device, cx)?
                                .iter()
                                .any(|choice| choice.id == *model)
                            {
                                return Err(MobileError::Conflict(
                                    "This model is no longer available. Choose another model."
                                        .into(),
                                ));
                            }
                            model_change = Some((thread_id.clone(), model.clone()));
                            thread_id
                        }
                        MobileAction::Prompt { thread_id, .. }
                        | MobileAction::Permission { thread_id, .. }
                        | MobileAction::AnswerQuestion { thread_id, .. } => thread_id,
                        MobileAction::OpenLinkedDraft { .. }
                        | MobileAction::ContinueLinkedDraft { .. } => {
                            link_work =
                                Some(self.reserve_mobile_link(device, ticket.id(), action)?);
                            return Ok(MobileCommandOutcome::Accepted { queued: true });
                        }
                    };
                    let chat = self.mobile_thread(thread_id, device, cx)?.chat.clone();
                    chat.update(cx, |chat, cx| chat.mobile_action(action, device, cx))
                });
                let accepted = result.as_ref().is_ok_and(|receipt| {
                    matches!(receipt.outcome, MobileCommandOutcome::Accepted { .. })
                });
                if let Some((id, model)) = model_change.filter(|_| accepted) {
                    if let Some(thread) = self.threads.iter_mut().find(|thread| thread.id == id) {
                        thread.model_id = model;
                    }
                    self.persist_and_notify(cx);
                }
                let _ = respond.send(result);
                if let Some(work) = link_work.filter(|_| accepted) {
                    self.start_mobile_link(id, lease, work, cx);
                }
            }
            MobilePending::QuestionFile {
                lease,
                file,
                respond,
            } => {
                let device = lease.id();
                let result = lease
                    .with_scope(MobileScope::Prompt, || {
                        self.mobile_thread(file.upload.thread_id.as_str(), device, cx)?
                            .chat
                            .read(cx)
                            .check_mobile_question_file(&file)
                    })
                    .and_then(|result| result);
                if let Err(error) = result {
                    let _ = respond.send(Err(error));
                    return;
                }
                let desktop = cx.global::<DesktopState>();
                let app = Arc::clone(&desktop.app);
                desktop.runtime.spawn(async move {
                    let mut file = file;
                    let result = app
                        .stage_device_question_file(file.upload.clone(), file.bytes.take(), device)
                        .await
                        .map_err(|error| match error {
                            bruhs_core::PermissionResolveError::UnknownRequest => {
                                MobileError::Conflict(
                                    "This question has changed. Reload it on the phone.".into(),
                                )
                            }
                            bruhs_core::PermissionResolveError::Question(message) => {
                                MobileError::Invalid(message.into())
                            }
                            _ => MobileError::Unavailable,
                        });
                    let result = if let Err(error) = lease.check(MobileScope::Prompt) {
                        if result.is_ok() {
                            let _ = app
                                .stage_device_question_file(file.upload.clone(), None, device)
                                .await;
                        }
                        Err(error)
                    } else {
                        result
                    };
                    drop(file);
                    let _ = respond.send(result);
                });
            }
            MobilePending::Read {
                lease,
                read: request @ (MobileRead::Limits { .. } | MobileRead::History(_)),
                respond,
            } => {
                cx.global::<DesktopState>().runtime.spawn(async move {
                    let result = async {
                        lease.check(MobileScope::Usage)?;
                        let reply = crate::views::usage::mobile::read(request).await?;
                        lease.check(MobileScope::Usage)?;
                        Ok(reply)
                    }
                    .await;
                    let _ = respond.send(result);
                });
            }
            MobilePending::Read {
                lease,
                read: read @ (MobileRead::Diff { .. } | MobileRead::QuestionLink(_)),
                respond,
            } => {
                let scope = read.scope();
                let source = lease
                    .with_scope(scope, || self.mobile_project_source(&read, lease.id(), cx))
                    .and_then(|result| result);
                let source = match source {
                    Ok(source) => source,
                    Err(error) => {
                        let _ = respond.send(Err(error));
                        return;
                    }
                };
                let (root, link) = source.clone();
                let request = read.clone();
                let (send, receive) = tokio::sync::oneshot::channel();
                cx.global::<DesktopState>().runtime.spawn(async move {
                    let result = match (request, link) {
                        (
                            MobileRead::Diff {
                                offset, revision, ..
                            },
                            _,
                        ) => {
                            bruhs_core::mobile::diff::read(&root, offset, revision.as_deref()).await
                        }
                        (MobileRead::QuestionLink(read), Some(link)) => {
                            bruhs_core::mobile::question_link::read(
                                root,
                                link,
                                read.offset,
                                read.revision,
                            )
                            .await
                        }
                        _ => Err(MobileError::Unavailable),
                    };
                    let _ = send.send(result);
                });
                cx.spawn(async move |this, cx| {
                    let result = receive.await.unwrap_or(Err(MobileError::Unavailable));
                    let _ = this.update(cx, |this, cx| {
                        if respond.is_closed() {
                            return;
                        }
                        let result = if !this.mobile.current(id) {
                            Err(MobileError::Disabled)
                        } else {
                            lease
                                .with_scope(scope, || {
                                    if this.mobile_project_source(&read, lease.id(), cx)? != source
                                    {
                                        return Err(MobileError::Conflict(
                                            "The thread changed while loading this page. Reload it."
                                                .into(),
                                        ));
                                    }
                                    result.map(MobileReadReply::Text)
                                })
                                .and_then(|r| r)
                        };
                        let _ = respond.send(result);
                    });
                })
                .detach();
            }
            MobilePending::Read {
                lease,
                read,
                mut respond,
            } => {
                let result = lease
                    .with_scope(read.scope(), || self.read_mobile(&read, lease.id(), cx))
                    .and_then(|r| r);
                if matches!(read, MobileRead::Terminal | MobileRead::Console) && result.is_ok() {
                    if let Some(changes) = respond.take_changes() {
                        let panel = self.terminal_panel.clone();
                        let signal = changes.clone();
                        let tab = cx.observe(&panel, move |_, _, _| {
                            signal.send_replace(());
                        });
                        let signal = changes.clone();
                        let screen = panel.read(cx).active_session(cx).map(|view| {
                            cx.observe(&view, move |_, _, _| {
                                signal.send_replace(());
                            })
                        });
                        cx.spawn(async move |_, _| {
                            changes.closed().await;
                            drop((tab, screen));
                        })
                        .detach();
                    }
                }
                if let (Ok(_), MobileRead::Thread { thread_id, .. }, Some(changes)) =
                    (&result, &read, respond.take_changes())
                {
                    if let Ok(thread) = self.mobile_thread(thread_id, lease.id(), cx) {
                        let chat = thread.chat.clone();
                        let signal = changes.clone();
                        let observer = cx.observe(&chat, move |_, _, _| {
                            signal.send_replace(());
                        });
                        cx.spawn(async move |_, _| {
                            changes.closed().await;
                            drop(observer);
                        })
                        .detach();
                    }
                }
                let _ = respond.send(result);
            }
        }
    }
}
