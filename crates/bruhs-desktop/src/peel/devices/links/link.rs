//! Check a Projects access token with its computer, then keep it in the OS credential store.
use super::*;
use bruhs_core::linked_projects::connection::{remove_project_token, save_project_token};
use bruhs_models::remote_hosts::RemoteHostSnapshot;
use bruhs_peel::chat::devices::links::{Address, LinkRequest, Linked};
use std::{path::PathBuf, sync::Weak};
use tokio::runtime::Handle;

const TOKEN: &str = "Enter an access token issued by that environment.";
const LEFT: &str = "Linking was cancelled.";

struct Place {
    destination: Destination,
    name: String,
    tunnel: Option<PathBuf>,
}

fn place(address: &Address, tunnels: Option<&RemoteHostSnapshot>) -> Result<Place, String> {
    match address {
        Address::Https(origin) => {
            let origin = endpoint(origin, false)?.origin().ascii_serialization();
            Ok(Place {
                destination: Destination::Https(origin.clone()),
                name: origin,
                tunnel: None,
            })
        }
        Address::Tunnel(profile) => {
            let tunnels = tunnels.ok_or(OFFLINE)?;
            let mut matching = tunnels.hosts.iter().filter(|h| h.profile.id == *profile);
            let host = matching.next().ok_or(STALE)?;
            if matching.next().is_some() || host.profile.validate().is_err() {
                return Err(STALE.into());
            }
            let destination = Destination::from_profile(&host.profile);
            let tunnel = Some(destination.socket(tunnels).ok_or(OFFLINE)?);
            Ok(Place {
                destination,
                name: host.profile.name.clone(),
                tunnel,
            })
        }
    }
}

/// What the token may read beyond the project list.
#[derive(Debug, Default, PartialEq, Eq)]
struct Usage {
    totals: bool,
    history: bool,
    prices: bool,
}

impl Session<'_> {
    async fn grant(&self) -> Result<Usage, String> {
        let response = self.get(&[], None).await?;
        let history = permission(&response, "x-bruhs-read-usage-history");
        let usage = Usage {
            totals: permission(&response, "x-bruhs-read-usage"),
            history,
            prices: history && permission(&response, "x-bruhs-edit-usage-prices"),
        };
        projects(body(response, 8 * 1024 * 1024).await?, vec![], vec![])?;
        Ok(usage)
    }
}

/// Relinking keeps the saved identity unless its destination changed, so nothing saved
/// for the old computer applies to the new one.
fn identity(hosts: &[SavedHost], destination: &Destination) -> (Uuid, Option<Uuid>) {
    let same = |other: &Destination| match (other, destination) {
        (Destination::Ssh { profile: a, .. }, Destination::Ssh { profile: b, .. }) => a == b,
        (a, b) => a == b,
    };
    match hosts.iter().find(|h| same(&h.destination)) {
        Some(host) if host.destination == *destination => (host.credential, None),
        old => (Uuid::new_v4(), old.map(|h| h.credential)),
    }
}

impl Sources {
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
        self.link_with(
            runtime,
            request,
            tunnels.as_ref(),
            pending,
            save_project_token,
        )
    }

    fn link_with(
        &self,
        runtime: &Handle,
        request: LinkRequest,
        tunnels: Option<&RemoteHostSnapshot>,
        pending: Weak<()>,
        save: impl FnOnce(Uuid, &Destination, &str) -> Result<(), String>,
    ) -> Result<Linked, String> {
        let token = request.token.expose().trim();
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(TOKEN.into());
        }
        let place = place(&request.address, tunnels)?;
        let tunneled = place.tunnel.is_some();
        let connection = Session {
            base: match &place.destination {
                Destination::Https(origin) => endpoint(origin, false)?,
                Destination::Ssh { .. } => endpoint("", true)?,
            },
            client: client(tunneled.then(|| (place.name.as_str(), place.tunnel.clone())))?,
            token,
        };
        let usage = runtime.block_on(connection.grant())?;
        pending.upgrade().ok_or(LEFT)?;
        let mut state = self.state();
        let (credential, replaced) = identity(&state.hosts, &place.destination);
        save(credential, &place.destination, token)?;
        let host = SavedHost {
            usage: usage.totals,
            usage_history: usage.history,
            edit_usage_prices: usage.prices,
            credential,
            destination: place.destination,
            name: place.name,
        };
        let record = serde_json::to_value(&host).map_err(|_| INVALID)?;
        state
            .hosts
            .retain(|h| h.credential != credential && Some(h.credential) != replaced);
        state.hosts.push(host);
        state.refresh();
        drop(state);
        Ok(Linked { record, replaced })
    }

    pub(in super::super) fn unlink(&self, id: Uuid) -> Result<(), String> {
        remove_project_token(id)?;
        let mut state = self.state();
        state.hosts.retain(|h| h.credential != id);
        state.refresh();
        drop(state);
        Ok(())
    }
}

#[cfg(test)]
#[path = "link/tests.rs"]
mod tests;
