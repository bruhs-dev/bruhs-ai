//! Linked desktop connection metadata and destination-bound credentials.
use bruhs_models::remote_hosts::{RemoteHostProfile, RemoteHostSnapshot, RemoteHostState};
use bruhs_models::Uuid;
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, time::Duration};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum Destination {
    Https(String),
    Ssh {
        profile: Uuid,
        host: String,
        ssh_port: u16,
        remote_port: u16,
    },
}
impl Destination {
    pub fn from_profile(p: &RemoteHostProfile) -> Self {
        Self::Ssh {
            profile: p.id,
            host: p.host.clone(),
            ssh_port: p.ssh_port,
            remote_port: p.remote_port,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedHost {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usage: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usage_history: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub edit_usage_prices: bool,
    pub credential: Uuid,
    pub destination: Destination,
    pub name: String,
}

pub fn endpoint(origin: &str, tunneled: bool) -> Result<reqwest::Url, String> {
    let endpoint = reqwest::Url::parse(if tunneled {
        "http://localhost"
    } else {
        origin.trim()
    })
    .map_err(|_| "Enter the environment’s HTTPS address.")?;
    if (endpoint.scheme() != "https" && !tunneled)
        || endpoint.host_str().is_none()
        || !endpoint.username().is_empty()
        || endpoint.password().is_some()
        || endpoint.path() != "/"
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return Err("Enter an HTTPS origin without a path or credentials.".into());
    }

    Ok(endpoint)
}
pub fn client(tunnel: Option<(&str, Option<PathBuf>)>) -> Result<reqwest::Client, String> {
    build_client(tunnel, false)
}

/// Streams have their own connect, first-frame and idle deadlines.
pub fn stream_client(tunnel: Option<(&str, Option<PathBuf>)>) -> Result<reqwest::Client, String> {
    build_client(tunnel, true)
}

fn build_client(
    tunnel: Option<(&str, Option<PathBuf>)>,
    stream: bool,
) -> Result<reqwest::Client, String> {
    let builder = crate::http_client::builder().redirect(reqwest::redirect::Policy::none());
    let builder = if stream {
        builder.connect_timeout(Duration::from_secs(10))
    } else {
        builder.timeout(Duration::from_secs(10))
    };
    #[cfg(unix)]
    let builder = if let Some((name, socket)) = tunnel {
        let socket = socket.ok_or_else(|| format!("Reconnect {name} in Environments."))?;
        builder.no_proxy().unix_socket(socket)
    } else {
        builder
    };
    #[cfg(not(unix))]
    if tunnel.is_some() {
        return Err("Connect using this environment’s HTTPS address.".into());
    }
    builder
        .build()
        .map_err(|_| "Could not start the environment connection.".into())
}

impl Destination {
    pub fn socket(&self, hosts: &RemoteHostSnapshot) -> Option<PathBuf> {
        hosts
            .hosts
            .iter()
            .find(|h| {
                h.state == RemoteHostState::Connected && Self::from_profile(&h.profile) == *self
            })
            .and_then(|h| h.forwarding_socket.clone())
    }
}

/// The access a saved token grants. Each kind has its own credential store
/// service, so unlinking one never touches the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Projects,
    Shortcuts,
}

const RELINK: &str = "Link this environment again to restore its access token.";

/// Tie a token to the only destination it may be sent to.
pub fn seal(destination: &Destination, token: &str) -> Result<Zeroizing<String>, String> {
    serde_json::to_string(&(destination, token))
        .map(Zeroizing::new)
        .map_err(|_| "Could not encode the access token.".into())
}

/// Read a sealed token back, refusing one issued for another destination.
pub fn unseal(value: &str, destination: &Destination) -> Result<Zeroizing<String>, String> {
    let (issued_for, token): (Destination, Zeroizing<String>) =
        serde_json::from_str(value).map_err(|_| RELINK)?;
    if issued_for != *destination {
        return Err("The saved destination has changed. Link the environment again.".into());
    }
    Ok(token)
}

impl Grant {
    fn entry(self, id: Uuid) -> Result<keyring::Entry, String> {
        let service = match self {
            Self::Projects => "bruhs-linked-projects",
            Self::Shortcuts => "bruhs-linked-keybindings",
        };
        keyring::Entry::new(service, &id.to_string())
            .map_err(|_| "Could not access the OS credential store.".into())
    }

    pub fn save(self, id: Uuid, destination: &Destination, token: &str) -> Result<(), String> {
        let value = seal(destination, token)?;
        self.entry(id)?
            .set_password(&value)
            .map_err(|_| "Could not save the access token to the OS credential store.".into())
    }

    pub fn remove(self, id: Uuid) -> Result<(), String> {
        match self.entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Could not remove the access token from the OS credential store.".into()),
        }
    }

    pub fn token(self, id: Uuid, destination: &Destination) -> Result<Zeroizing<String>, String> {
        let value = self
            .entry(id)?
            .get_password()
            .map(Zeroizing::new)
            .map_err(|e| match e {
                keyring::Error::NoEntry => RELINK,
                _ => "Unlock the OS credential store, then refresh the environment.",
            })?;
        unseal(&value, destination)
    }
}

/// Check the form of a pasted access token before it goes anywhere.
pub fn access_token(raw: &str) -> Result<&str, String> {
    let token = raw.trim();
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Enter an access token issued by that environment.".into());
    }
    Ok(token)
}

/// Keep a verified Projects access token with the only destination it may be sent to.
pub fn save_project_token(id: Uuid, destination: &Destination, token: &str) -> Result<(), String> {
    Grant::Projects.save(id, destination, token)
}

pub fn remove_project_token(id: Uuid) -> Result<(), String> {
    Grant::Projects.remove(id)
}

pub fn project_token(id: Uuid, destination: &Destination) -> Result<Zeroizing<String>, String> {
    Grant::Projects.token(id, destination)
}

#[cfg(test)]
mod tests;
