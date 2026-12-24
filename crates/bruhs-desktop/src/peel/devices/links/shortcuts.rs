use super::link::{identity_for_destination, place, LEFT};
use super::*;
use bruhs_core::{
    linked_keybindings::{deliver, Connection},
    linked_projects::connection::{access_token, Grant},
};
use bruhs_models::{
    logic::keybindings::{Delivery, EnvironmentReply, PendingEdit},
    remote_hosts::RemoteHostSnapshot,
};
use bruhs_peel::chat::devices::links::{Address, LinkRequest, Linked};
use futures_util::future::join_all;
use std::sync::Weak;
use tokio::runtime::Handle;
use zeroize::Zeroizing;

type Token = Zeroizing<String>;

trait Vault: Send + Sync {
    fn token(&self, id: Uuid, destination: &Destination) -> Result<Token, String>;
    fn save(&self, id: Uuid, destination: &Destination, token: &str) -> Result<(), String>;
    fn remove(&self, id: Uuid) -> Result<(), String>;
}

struct Keychain;

impl Vault for Keychain {
    fn token(&self, id: Uuid, destination: &Destination) -> Result<Token, String> {
        Grant::Shortcuts.token(id, destination)
    }
    fn save(&self, id: Uuid, destination: &Destination, token: &str) -> Result<(), String> {
        Grant::Shortcuts.save(id, destination, token)
    }
    fn remove(&self, id: Uuid) -> Result<(), String> {
        Grant::Shortcuts.remove(id)
    }
}

#[derive(Default)]
struct Held {
    state: State,
    tokens: HashMap<Uuid, Result<Token, String>>,
}

pub(in super::super) struct Shortcuts {
    held: Mutex<Held>,
    vault: Box<dyn Vault>,
}

fn tunnels<'a>(
    runtime: &Handle,
    mut hosts: impl Iterator<Item = &'a SavedHost>,
) -> Option<RemoteHostSnapshot> {
    hosts
        .any(|h| matches!(h.destination, Destination::Ssh { .. }))
        .then(|| runtime.block_on(owner().ok()?.remote_hosts(None)).ok())
        .flatten()
}

fn base(destination: &Destination) -> Result<reqwest::Url, String> {
    match destination {
        Destination::Https(origin) => endpoint(origin, false),
        Destination::Ssh { .. } => endpoint("", true),
    }
}

impl Shortcuts {
    pub(in super::super) fn restore(value: Option<serde_json::Value>) -> Self {
        Self::with_vault(value, Box::new(Keychain))
    }

    fn with_vault(value: Option<serde_json::Value>, vault: Box<dyn Vault>) -> Self {
        Self {
            held: Mutex::new(Held {
                state: State::restore(value),
                tokens: HashMap::new(),
            }),
            vault,
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(in super::super) fn displayed(&self) -> Arc<[Source]> {
        self.held().state.displayed.clone()
    }

    fn hosts(&self) -> Vec<SavedHost> {
        self.held().state.hosts.clone()
    }

    fn token(&self, host: &SavedHost, manual: bool) -> Result<Token, String> {
        let known = self.held().tokens.get(&host.credential).cloned();
        if let Some(known) = known.filter(|known| known.is_ok() || !manual) {
            return known;
        }
        let token = self.vault.token(host.credential, &host.destination);
        let mut held = self.held();
        if held
            .state
            .hosts
            .iter()
            .any(|h| h.credential == host.credential)
        {
            held.tokens.insert(host.credential, token.clone());
        }
        drop(held);
        token
    }

    fn connection(
        &self,
        host: &SavedHost,
        tunnels: Option<&RemoteHostSnapshot>,
        manual: bool,
    ) -> Result<Connection, String> {
        let tunnel = matches!(host.destination, Destination::Ssh { .. })
            .then(|| tunnels.and_then(|all| host.destination.socket(all)));
        Ok(Connection {
            name: host.name.clone(),
            endpoint: base(&host.destination)?,
            token: self.token(host, manual)?,
            tunnel,
        })
    }

    pub(in super::super) fn read(&self, runtime: &Handle, manual: bool) -> Vec<EnvironmentReply> {
        let hosts = self.hosts();
        let tunnels = tunnels(runtime, hosts.iter());
        self.read_with(runtime, &hosts, tunnels.as_ref(), manual)
    }

    fn read_with(
        &self,
        runtime: &Handle,
        hosts: &[SavedHost],
        tunnels: Option<&RemoteHostSnapshot>,
        manual: bool,
    ) -> Vec<EnvironmentReply> {
        let reads = hosts.iter().map(|host| {
            let connection = self.connection(host, tunnels, manual);
            async move {
                let reply = match connection {
                    Ok(connection) => connection.request(None).await,
                    Err(error) => Err(error),
                };
                (host.credential, reply)
            }
        });
        runtime.block_on(join_all(reads))
    }

    pub(in super::super) fn send(&self, runtime: &Handle, pending: PendingEdit) -> Delivery {
        let mut hosts = self.hosts();
        hosts.retain(|h| pending.targets.contains(&h.credential));
        let tunnels = tunnels(runtime, hosts.iter());
        self.send_with(runtime, &hosts, tunnels.as_ref(), pending)
    }

    fn send_with(
        &self,
        runtime: &Handle,
        hosts: &[SavedHost],
        tunnels: Option<&RemoteHostSnapshot>,
        pending: PendingEdit,
    ) -> Delivery {
        let connections: Result<Vec<_>, _> = hosts
            .iter()
            .map(|host| Ok((host.credential, self.connection(host, tunnels, false)?)))
            .collect();
        match connections {
            Ok(connections) => runtime.block_on(deliver(connections, pending)),
            Err(error) => Delivery {
                pending,
                replies: Vec::new(),
                error: Some(error),
            },
        }
    }

    pub(in super::super) fn open_file(&self, runtime: &Handle, id: Uuid) -> Result<(), String> {
        let hosts = self.hosts();
        let host = hosts.iter().find(|h| h.credential == id).ok_or(STALE)?;
        let tunnels = tunnels(runtime, std::iter::once(host));
        let connection = self.connection(host, tunnels.as_ref(), false)?;
        runtime.block_on(connection.open_file())
    }

    pub(in super::super) fn link(
        &self,
        runtime: &Handle,
        request: LinkRequest,
        pending: Weak<()>,
    ) -> Result<Linked, String> {
        let tunnels = match request.address {
            Address::Https(_) => None,
            Address::Tunnel(_) => Some(
                runtime
                    .block_on(owner()?.remote_hosts(None))
                    .map_err(|_| OFFLINE)?,
            ),
        };
        self.link_with(runtime, &request, tunnels.as_ref(), pending)
    }

    fn link_with(
        &self,
        runtime: &Handle,
        request: &LinkRequest,
        tunnels: Option<&RemoteHostSnapshot>,
        pending: Weak<()>,
    ) -> Result<Linked, String> {
        let token = Token::from(access_token(request.token.expose())?.to_owned());
        let place = place(&request.address, tunnels)?;
        let connection = Connection {
            name: place.name.clone(),
            endpoint: base(&place.destination)?,
            token: token.clone(),
            tunnel: place.tunnel.is_some().then_some(place.tunnel),
        };
        runtime.block_on(connection.request(None))?;
        pending.upgrade().ok_or(LEFT)?;
        let mut held = self.held();
        let (credential, replaced) =
            identity_for_destination(&held.state.hosts, &place.destination);
        self.vault.save(credential, &place.destination, &token)?;
        let host = SavedHost {
            usage: false,
            usage_history: false,
            edit_usage_prices: false,
            credential,
            destination: place.destination,
            name: place.name,
        };
        let record = serde_json::to_value(&host).map_err(|_| INVALID)?;
        let hosts = &mut held.state.hosts;
        hosts.retain(|h| h.credential != credential && Some(h.credential) != replaced);
        hosts.push(host);
        held.state.refresh();
        held.tokens.insert(credential, Ok(token));
        if let Some(old) = replaced {
            held.tokens.remove(&old);
        }
        drop(held);
        Ok(Linked { record, replaced })
    }

    pub(in super::super) fn unlink(&self, id: Uuid) -> Result<(), String> {
        self.vault.remove(id)?;
        let mut held = self.held();
        held.state.hosts.retain(|h| h.credential != id);
        held.state.refresh();
        held.tokens.remove(&id);
        drop(held);
        Ok(())
    }
}

#[cfg(test)]
#[path = "shortcuts/tests.rs"]
mod tests;
