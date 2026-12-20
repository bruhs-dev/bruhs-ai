use bruhs_core::mobile::{
    authority::{MobileAuthority, MobileDispatch, MobileLaunch, MobilePairingOffer},
    same_network_origin, MobileError, MobileHost, MobileHostConfig, MobileIdentity, MobilePending,
    MobileResult, MobileTransport, CONNECT_PORT, PAIRING_LIFETIME,
};
use bruhs_desktop::phone_access::{load_bruhs_relay_token, RELAY_UNAVAILABLE};
use bruhs_models::mobile::{MobileAction, MobileRead, MobileScope, MobileScopes};
use bruhs_peel::phone::{Command, Dispatch, Host, Lifetime, Projects, Status, Workspace};

use std::{
    future::Future,
    net::{Ipv6Addr, SocketAddr},
    path::PathBuf,
    pin::Pin,
    task::{ready, Context, Poll},
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, watch},
    task::JoinHandle,
};

#[path = "phone/catalog.rs"]
mod catalog;
#[path = "phone/diffs.rs"]
mod diffs;
#[path = "phone/scratch.rs"]
mod scratch;
#[cfg(test)]
#[path = "phone/tests.rs"]
mod tests;

pub(super) fn factory(runtime: Handle) -> impl FnOnce(PathBuf) -> Box<dyn Host> {
    move |directory| Box::new(Desktop::new(runtime, directory))
}

type RelayToken = fn() -> MobileResult<String>;

struct Desktop {
    lifetime: Lifetime,
    remote: bool,
    relay_token: RelayToken,
    runtime: Handle,
    directory: PathBuf,
    endpoint: fn() -> MobileResult<(SocketAddr, reqwest::Url)>,
    phase: Phase,
    error: Option<&'static str>,
}

enum Phase {
    Off,
    Starting(JoinHandle<MobileResult<Online>>),
    Running(Box<Online>),
    Stopping(JoinHandle<()>),
}

type Watch = Pin<Box<dyn Future<Output = ()> + Send>>;

struct Offer {
    link: MobilePairingOffer,
    deadline: Pin<Box<tokio::time::Sleep>>,
    scopes: MobileScopes,
}

struct Online {
    host: MobileHost,
    requests: mpsc::Receiver<MobilePending>,
    pending: Option<MobilePending>,
    changes: Watch,
    offer: Option<Offer>,
    models: catalog::Models,
    scratch: scratch::Folders,
    projects: std::collections::HashMap<bruhs_models::Uuid, Projects>,
    diffs: diffs::Diffs,
    observers: Vec<watch::Sender<()>>,
    terminals: Vec<watch::Sender<()>>,
    revocation: Option<JoinHandle<MobileResult<()>>>,
}

fn watch_devices(authority: &MobileAuthority) -> Watch {
    let mut devices = authority.changes();
    let mut failures = authority.failures();
    Box::pin(async move {
        tokio::select! {
            _ = devices.changed() => {},
            _ = failures.changed() => {},
        }
    })
}

impl Online {
    async fn start(
        directory: PathBuf,
        endpoint: fn() -> MobileResult<(SocketAddr, reqwest::Url)>,
        relay: Option<RelayToken>,
    ) -> MobileResult<Self> {
        let (identity, (bind, origin), directory) = tokio::task::spawn_blocking(move || {
            let directory = if relay.is_some() {
                directory.join("remote")
            } else {
                directory
            };
            let identity = MobileIdentity::load_or_create(&directory.join("identity.json"))?;
            Ok::<_, MobileError>((identity, endpoint()?, directory))
        })
        .await
        .map_err(|_| MobileError::Storage)??;
        let launch = MobileLaunch::persistent(identity.owner());
        let config = MobileHostConfig {
            bind,
            origin,
            transport: MobileTransport::Pinned(identity),
        };
        let authority = MobileAuthority::open(directory.join("devices.json"), launch).await?;
        let started = async {
            match relay {
                None => MobileHost::start(config, authority.clone()).await,
                Some(load) => {
                    let token = tokio::task::spawn_blocking(load)
                        .await
                        .map_err(|_| MobileError::Storage)??;
                    MobileHost::start_remote(config, authority.clone(), token).await
                }
            }
        }
        .await;
        match started {
            Err(error) => {
                authority.release().await;
                Err(error)
            }
            Ok((host, requests)) => Ok(Self {
                host,
                requests,
                pending: None,
                changes: watch_devices(&authority),
                offer: None,
                models: catalog::Models::default(),
                scratch: Default::default(),
                projects: Default::default(),
                diffs: diffs::Diffs::default(),
                observers: Vec::new(),
                terminals: Vec::new(),
                revocation: None,
            }),
        }
    }

    fn cancel(&mut self) {
        if let Some(offer) = self.offer.take() {
            self.host.authority().cancel_pairing(offer.link.id);
        }
    }

    fn control(
        &mut self,
        runtime: &Handle,
        command: Command,
        lifetime: Lifetime,
        workspace: &mut Workspace<'_>,
    ) -> MobileResult<()> {
        let authority = self.host.authority();
        match command {
            Command::Pair
            | Command::PairPrompts
            | Command::PairProjects
            | Command::PairApprovals
            | Command::PairReviews
            | Command::PairDiff
            | Command::PairTerminal { .. }
                if self.offer.is_none() =>
            {
                let mut scopes = MobileScopes::from([MobileScope::Read]);
                if matches!(
                    command,
                    Command::PairPrompts | Command::PairProjects | Command::PairReviews
                ) {
                    scopes.insert(MobileScope::Prompt);
                }
                if matches!(command, Command::PairApprovals | Command::PairReviews) {
                    scopes.insert(MobileScope::Approve);
                }
                if matches!(command, Command::PairProjects) {
                    scopes.insert(MobileScope::LinkedDrafts);
                }
                if matches!(command, Command::PairDiff) {
                    scopes.insert(MobileScope::Diff);
                }
                if let Command::PairTerminal { input } = command {
                    scopes.insert(MobileScope::Terminal);
                    if input {
                        scopes.insert(MobileScope::TerminalInput);
                    }
                }
                let link = self
                    .host
                    .begin_pairing(scopes.clone(), lifetime.duration())?;
                let _guard = runtime.enter();
                self.offer = Some(Offer {
                    link,
                    scopes,
                    deadline: Box::pin(tokio::time::sleep(PAIRING_LIFETIME)),
                });
            }
            Command::Scratch { device, enabled } if self.revocation.is_none() => {
                let eligible = authority.devices()?.into_iter().any(|row| {
                    row.id == device
                        && !row.revoked
                        && [
                            MobileScope::Read,
                            MobileScope::Prompt,
                            MobileScope::LinkedDrafts,
                        ]
                        .iter()
                        .all(|s| row.scopes.contains(s))
                });
                if !eligible || (enabled && !workspace.supports_scratch()) {
                    return Err(MobileError::Forbidden);
                }
                self.projects
                    .entry(device)
                    .or_default()
                    .allow_scratch(enabled);
                self.models.forget(device);
                self.notify();
            }
            Command::Revoke(id) if self.revocation.is_none() => {
                authority.revoke_now(id)?;
                self.models.forget(id);
                self.projects.remove(&id);
                self.revocation =
                    Some(runtime.spawn(async move { authority.persist_revocation().await }));
            }
            Command::Cancel => self.cancel(),
            Command::Refresh => {
                if let Some(request) = self.pending.take() {
                    self.answer(runtime, request, workspace);
                } else {
                    if self.scratch.finish(workspace, &mut self.projects) {
                        self.notify();
                    }
                    self.models.finish(workspace, &self.projects);
                    self.diffs.finish(workspace);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn answer(&mut self, runtime: &Handle, request: MobilePending, workspace: &mut Workspace<'_>) {
        if request.is_closed() {
            return;
        }
        match request {
            MobilePending::Read {
                lease,
                read: read @ MobileRead::Diff { .. },
                respond,
            } => {
                self.diffs.start(runtime, workspace, lease, read, respond);
            }
            MobilePending::Read {
                lease,
                read:
                    MobileRead::Models {
                        thread_id: Some(thread),
                        project_id: None,
                    },
                respond,
            } => {
                let scoped = workspace.for_device(self.projects.get(&lease.id()));
                self.models.start(
                    runtime,
                    &scoped,
                    lease,
                    bruhs_peel::phone::ModelSource::Thread(thread),
                    respond,
                );
            }
            MobilePending::Read {
                lease,
                read:
                    MobileRead::Models {
                        thread_id: None,
                        project_id,
                    },
                respond,
            } => {
                let source = lease.with_scope(MobileScope::LinkedDrafts, || match project_id {
                    Some(id) => self.projects.get(&lease.id())?.model_source(workspace, id),
                    None => workspace.current_model_source(),
                });
                match source {
                    Ok(Some(source)) => {
                        let scoped = workspace.for_device(self.projects.get(&lease.id()));
                        self.models.start(runtime, &scoped, lease, source, respond)
                    }
                    Ok(None) => {
                        let _ = respond.send(Err(MobileError::Conflict(
                            "Refresh your project list.".into(),
                        )));
                    }
                    Err(error) => {
                        let _ = respond.send(Err(error));
                    }
                }
            }
            MobilePending::Read {
                lease,
                read,
                mut respond,
            } => {
                let result = lease.check(MobileScope::Read).and_then(|device| {
                    lease
                        .with_scope(read.scope(), || match read {
                            MobileRead::Projects
                                if device.scopes.contains(&MobileScope::Prompt) =>
                            {
                                self.projects
                                    .entry(lease.id())
                                    .or_default()
                                    .list(workspace)
                                    .map_err(|reason| MobileError::Conflict(reason.into()))
                            }
                            MobileRead::LinkedDraft { link_id } => self
                                .projects
                                .get(&lease.id())
                                .and_then(|projects| projects.status(workspace, link_id))
                                .ok_or_else(|| {
                                    MobileError::Conflict(
                                        "This linked draft is unavailable.".into(),
                                    )
                                }),
                            MobileRead::Console | MobileRead::Terminal => workspace
                                .read(&read, &device.scopes)
                                .ok_or(MobileError::Forbidden),
                            MobileRead::Threads { .. }
                            | MobileRead::Thread { .. }
                            | MobileRead::Message { .. } => workspace
                                .for_device(self.projects.get(&lease.id()))
                                .read(&read, &device.scopes)
                                .ok_or_else(|| {
                                    MobileError::Conflict(
                                        "Reload the project chat on your phone.".into(),
                                    )
                                }),
                            _ => Err(MobileError::Forbidden),
                        })
                        .and_then(|reply| reply)
                });
                let observers = match read {
                    MobileRead::Thread { .. } => Some(&mut self.observers),
                    MobileRead::Terminal | MobileRead::Console => Some(&mut self.terminals),
                    _ => None,
                };
                if let (Ok(_), Some(observers), Some(observer)) =
                    (&result, observers, respond.take_changes())
                {
                    observers
                        .retain(|signal| !signal.is_closed() && !signal.same_channel(&observer));
                    observers.push(observer);
                }
                let _ = respond.send(result);
            }
            MobilePending::Command {
                lease,
                ticket,
                respond,
            } => {
                let mut chat = false;
                let result = lease.check(MobileScope::Read).and_then(|device| {
                    lease.authority().commit(&lease, &ticket, |action| {
                        if let MobileAction::OpenLinkedDraft { target } = action {
                            if !device.scopes.contains(&MobileScope::Prompt) {
                                return Err(MobileError::Forbidden);
                            }
                            let projects = self.projects.get_mut(&lease.id()).ok_or_else(|| {
                                MobileError::Conflict("Refresh your project list.".into())
                            })?;
                            if self.scratch.busy() && projects.is_scratch_target(target) {
                                return Err(MobileError::Unavailable);
                            }
                            let job = projects
                                .open(
                                    workspace,
                                    ticket.id(),
                                    target,
                                    self.models.choices(lease.id()),
                                )
                                .map_err(|reason| MobileError::Conflict(reason.into()))?;
                            if let Some(job) = job {
                                self.scratch.start(runtime, lease.clone(), job);
                            }
                            chat = true;
                            return Ok(MobileDispatch::Applied);
                        }
                        if !matches!(
                            action,
                            MobileAction::Prompt { .. }
                                | MobileAction::SetModel { .. }
                                | MobileAction::Permission { .. }
                                | MobileAction::AnswerQuestion { .. }
                                | MobileAction::TerminalInput { .. }
                        ) {
                            return Err(MobileError::Forbidden);
                        }
                        chat = !matches!(action, MobileAction::TerminalInput { .. });
                        let choices = self.models.choices(lease.id());
                        match workspace.for_device(self.projects.get(&lease.id())).apply(
                            action,
                            choices,
                            &device.scopes,
                        ) {
                            Ok(Dispatch::Applied) => Ok(MobileDispatch::Applied),
                            Ok(Dispatch::Queued) => Ok(MobileDispatch::Queued),
                            Err(reason) => Err(MobileError::Conflict(reason.into())),
                        }
                    })
                });
                if chat
                    && result
                        .as_ref()
                        .is_ok_and(|completion| completion.accepted())
                {
                    self.notify();
                }
                let _ = respond.send(result);
            }
            MobilePending::QuestionFile { respond, .. } => {
                let _ = respond.send(Err(MobileError::Forbidden));
            }
        }
    }

    fn notify(&mut self) {
        self.observers.retain(|signal| signal.send(()).is_ok());
    }

    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<MobileResult<()>> {
        if let Some(task) = &mut self.revocation {
            if let Poll::Ready(result) = Pin::new(task).poll(cx) {
                self.revocation = None;
                return Poll::Ready(result.unwrap_or(Err(MobileError::Storage)));
            }
        }
        if let Some(offer) = &mut self.offer {
            if offer.deadline.as_mut().poll(cx).is_ready() {
                self.cancel();
                return Poll::Ready(Ok(()));
            }
        }
        if self.changes.as_mut().poll(cx).is_ready() {
            let authority = self.host.authority();
            self.changes = watch_devices(&authority);
            return Poll::Ready(authority.healthy());
        }
        if self.models.poll(cx).is_ready()
            || self.diffs.poll(cx).is_ready()
            || self.scratch.poll(cx).is_ready()
        {
            return Poll::Ready(Ok(()));
        }
        let Some(request) = ready!(self.requests.poll_recv(cx)) else {
            return Poll::Ready(Err(MobileError::Disabled));
        };
        self.pending = Some(request);
        Poll::Ready(Ok(()))
    }
}

impl Desktop {
    fn new(runtime: Handle, directory: PathBuf) -> Self {
        Self {
            lifetime: Lifetime::default(),
            remote: false,
            relay_token: load_bruhs_relay_token,
            runtime,
            directory,
            phase: Phase::Off,
            error: None,
            endpoint: || {
                Ok((
                    SocketAddr::from((Ipv6Addr::UNSPECIFIED, CONNECT_PORT)),
                    same_network_origin(CONNECT_PORT)?,
                ))
            },
        }
    }

    fn stop(&mut self) {
        if let Phase::Running(online) = std::mem::replace(&mut self.phase, Phase::Off) {
            online.host.stop_now();
            self.phase = Phase::Stopping(self.runtime.spawn(async move {
                if let Some(task) = online.revocation {
                    let _ = task.await;
                }
                online.host.shutdown().await;
            }));
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Phase::Starting(task) = &self.phase {
            task.abort();
        }
        self.stop();
    }
}

impl Host for Desktop {
    fn control(&mut self, command: Command, workspace: &mut Workspace<'_>) -> Status {
        match (&mut self.phase, command) {
            (Phase::Off, Command::Switch { remote }) => {
                self.remote = remote;
                self.error = None;
            }
            (Phase::Running(online), Command::Switch { remote })
                if remote != self.remote
                    && online.revocation.is_none()
                    && online.offer.is_none() =>
            {
                self.stop();
                self.remote = remote;
                self.error = None;
            }
            (Phase::Off, Command::Start | Command::StartRemote)
                if self.remote == matches!(command, Command::StartRemote) =>
            {
                self.error = None;
                self.phase = Phase::Starting(self.runtime.spawn(Online::start(
                    self.directory.clone(),
                    self.endpoint,
                    self.remote.then_some(self.relay_token),
                )));
            }
            (Phase::Running(online), Command::SetLifetime(lifetime))
                if online.offer.is_none() && online.revocation.is_none() =>
            {
                self.lifetime = lifetime;
                self.error = None;
            }
            (Phase::Running(_), Command::Stop) => self.stop(),
            (Phase::Running(online), _) => {
                if !matches!(command, Command::Refresh) {
                    self.error = None;
                }
                if online
                    .control(&self.runtime, command, self.lifetime, workspace)
                    .is_err()
                {
                    self.error = Some(
                        "Couldn’t update phone access. Check the paired devices and try again.",
                    );
                }
            }
            _ => {}
        }
        let mut status = Status {
            lifetime: self.lifetime,
            remote: self.remote,
            available: true,
            notice: self.error,
            ..Status::default()
        };
        match &mut self.phase {
            Phase::Running(online) => {
                let authority = online.host.authority();
                if online
                    .offer
                    .as_ref()
                    .is_some_and(|offer| !authority.pairing_pending(offer.link.id))
                {
                    online.cancel();
                }
                if workspace.supports_scratch()
                    || online.projects.values().any(Projects::scratch_enabled)
                {
                    status.scratch = Some(
                        online
                            .projects
                            .iter()
                            .filter_map(|(id, projects)| projects.scratch_enabled().then_some(*id))
                            .collect(),
                    );
                }
                status.running = true;
                status.offering = online.offer.is_some();
                if let Some(offer) = &online.offer {
                    status.offering_projects = offer.scopes.contains(&MobileScope::LinkedDrafts);
                    status.offering_prompts = offer.scopes.contains(&MobileScope::Prompt);
                    status.offering_approvals = offer.scopes.contains(&MobileScope::Approve);
                    status.offering_diff = offer.scopes.contains(&MobileScope::Diff);
                    status.offering_terminal = offer
                        .scopes
                        .contains(&MobileScope::Terminal)
                        .then(|| offer.scopes.contains(&MobileScope::TerminalInput));
                }
                status.busy = online.revocation.is_some();
                match authority.devices() {
                    Ok(devices) => status.devices = devices,
                    Err(_) => {
                        self.error = Some(
                            "Phone access stopped. Check local storage before restarting Bruhs.",
                        );
                        self.stop();
                        status = Status {
                            lifetime: self.lifetime,
                            remote: self.remote,
                            available: true,
                            busy: true,
                            notice: self.error,
                            ..Status::default()
                        };
                    }
                }
            }
            Phase::Starting(_) | Phase::Stopping(_) => status.busy = true,
            Phase::Off => {}
        }
        status
    }

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        match &mut self.phase {
            Phase::Starting(task) => {
                self.phase = match ready!(Pin::new(task).poll(cx)) {
                    Ok(Ok(online)) => Phase::Running(Box::new(online)),
                    failure => {
                        self.error = Some(match failure {
                            Ok(Err(MobileError::Invalid(message))) if message == RELAY_UNAVAILABLE => RELAY_UNAVAILABLE,
                            _ if self.remote => "Couldn’t start Remote. Check the relay token, network and local storage, or choose Same network.",
                            _ => "Couldn’t start phone access. Check local storage, network name and port availability.",
                        });
                        Phase::Off
                    }
                };
            }
            Phase::Stopping(task) => {
                let _ = ready!(Pin::new(task).poll(cx));
                self.phase = Phase::Off;
            }
            Phase::Running(online) => {
                if ready!(online.poll(cx)).is_err() {
                    self.error =
                        Some("Phone access stopped. Check local storage and restart Bruhs.");
                    self.stop();
                }
            }
            Phase::Off => return Poll::Pending,
        }
        Poll::Ready(())
    }

    fn link(&self) -> Option<&str> {
        let Phase::Running(online) = &self.phase else {
            return None;
        };
        let offer = &online.offer.as_ref()?.link;
        online
            .host
            .authority()
            .pairing_pending(offer.id)
            .then_some(offer.url.as_str())
    }

    fn terminal_changed(&mut self) {
        if let Phase::Running(online) = &mut self.phase {
            online.terminals.retain(|signal| signal.send(()).is_ok());
        }
    }

    fn changed(&mut self) {
        if let Phase::Running(online) = &mut self.phase {
            online.notify();
        }
    }
}
