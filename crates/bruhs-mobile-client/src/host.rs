use super::{ClientResult, Failure};
use bruhs_models::{
    mobile::{HostPin, ADDR_PARAM, MAX_ADDRESS_HINTS, PAIR_PARAM, PIN_PARAM},
    Uuid,
};
use serde::{Deserialize, Serialize};
use std::{fmt, net::IpAddr};
use url::{form_urlencoded, Url};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Authority {
    Desktop,
    Tasks,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Host {
    pub id: Uuid,
    pub name: String,
    pub origin: String,
    pub authority: Authority,
    pub token: String,
    pub expires_at_ms: Option<i64>,
    /// Bruhs Connect pin (64 lowercase hex); absent for hosts the device's trust store vouches for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Bruhs Connect address hints, used when the host's `.local` name does not resolve.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<IpAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<bruhs_connect::Route>,
}
impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("id", &self.id)
            .field("authority", &self.authority)
            .field("token", &"[redacted]")
            .finish_non_exhaustive()
    }
}

pub struct Pairing {
    pub peer: Option<bruhs_connect::Route>,
    pub origin: String,
    pub secret: String,
    pub pin: Option<HostPin>,
    pub addresses: Vec<IpAddr>,
}
impl fmt::Debug for Pairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pairing")
            .field("secret", &"[redacted]")
            .finish_non_exhaustive()
    }
}

pub fn origin_of(value: &str, development: bool) -> ClientResult<String> {
    let url = Url::parse(value.trim())
        .map_err(|_| Failure::invalid("Enter a complete HTTPS host address."))?;
    let loopback = development
        && url.scheme() == "http"
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if (url.scheme() != "https" && !loopback)
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err(Failure::invalid(
            "Use a trusted HTTPS host address without a path, credentials, query or fragment.",
        ));
    }
    Ok(url.origin().ascii_serialization())
}

pub fn parse_pairing(value: &str, development: bool) -> ClientResult<Pairing> {
    let parse =
        |v: &str| Url::parse(v).map_err(|_| Failure::invalid("This is not a valid pairing link."));
    let mut url = parse(value.trim())?;
    if url.scheme() == "bruhs" {
        let mut params = url.query_pairs();
        let target = params.next().filter(|(k, v)| k == "url" && !v.is_empty());
        let target = target
            .filter(|_| {
                params.next().is_none()
                    && url.host_str() == Some("pair")
                    && url.port().is_none()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.fragment().is_none()
                    && matches!(url.path(), "" | "/")
            })
            .ok_or_else(|| {
                Failure::invalid(
                    "This Bruhs app link does not contain one unambiguous pairing address.",
                )
            })?;
        url = parse(&target.1)?;
    }
    let incomplete =
        || Failure::invalid("Use the complete one-use pairing link shown on your computer.");
    let mut params = form_urlencoded::parse(url.fragment().unwrap_or_default().as_bytes());
    let secret = params
        .next()
        .filter(|(k, v)| {
            k == PAIR_PARAM
                && (32..=512).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .ok_or_else(incomplete)?
        .1
        .into_owned();
    let pin = match params.next() {
        None => None,
        Some((k, v)) if k == PIN_PARAM => Some(HostPin::parse(&v).ok_or_else(incomplete)?),
        Some(_) => return Err(incomplete()),
    };
    let mut addresses = Vec::new();
    let mut peer = None;
    for (k, v) in params {
        if k == "peer" && pin.is_some() && peer.is_none() {
            peer = Some(bruhs_connect::Route::parse(&v).ok_or_else(incomplete)?);
            continue;
        }
        if pin.is_none() || k != ADDR_PARAM || addresses.len() == MAX_ADDRESS_HINTS {
            return Err(incomplete());
        }
        let address: IpAddr = v.parse().map_err(|_| incomplete())?;
        if (address.is_loopback() && !development)
            || address.is_unspecified()
            || address.is_multicast()
        {
            return Err(incomplete());
        }
        addresses.push(address);
    }
    url.set_fragment(None);
    let origin = origin_of(url.as_str(), development)?;
    if pin.is_some() && !origin.starts_with("https://") {
        return Err(incomplete());
    }
    Ok(Pairing {
        origin,
        secret,
        pin,
        addresses,
        peer,
    })
}

impl Pairing {
    /// Accept admission only for an explicitly marked, pinned pairing.
    pub fn paired_peer(&self, token: Option<String>) -> ClientResult<Option<bruhs_connect::Route>> {
        let invalid = || Failure::invalid("Remote pairing details do not match. Pair again.");
        match &self.peer {
            Some(peer) if self.pin.is_some() => {
                peer.clone().paired(token).map(Some).map_err(|_| invalid())
            }
            None if token.is_none() => Ok(None),
            _ => Err(invalid()),
        }
    }
}

impl Host {
    pub fn validate(&self, development: bool) -> ClientResult<()> {
        if origin_of(&self.origin, development).ok().as_ref() != Some(&self.origin) {
            return Err(Failure::invalid(
                "This saved host has an invalid origin. Remove it and pair again.",
            ));
        }
        if self.token.is_empty()
            || self
                .token
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(Failure::invalid(
                "The host credential is malformed. Pair again.",
            ));
        }
        if self.name.is_empty() {
            return Err(Failure::invalid("Enter a host name."));
        }
        if (self.peer.is_some() && self.pin.is_none())
            || (self.pin.is_some()
                && (self.host_pin().is_none()
                    || self.authority != Authority::Desktop
                    || !self.origin.starts_with("https://")))
        {
            return Err(Failure::invalid(
                "This saved host has a damaged key pin. Remove it and pair again.",
            ));
        }
        Ok(())
    }
    /// The parsed Bruhs Connect pin, if this host has a valid one.
    pub fn host_pin(&self) -> Option<HostPin> {
        self.pin.as_deref().and_then(HostPin::parse)
    }
    /// How to reach and trust a Bruhs Connect host, if this is one.
    pub fn pinned(&self) -> Option<crate::transport::PinnedHost> {
        self.host_pin().map(|pin| crate::transport::PinnedHost {
            pin,
            addresses: self.addresses.clone(),
            peer: self.peer.clone(),
        })
    }
    pub fn request_url(&self, path: &str) -> ClientResult<Url> {
        let url = Url::parse(&self.origin)
            .and_then(|base| base.join(path))
            .map_err(|_| Failure::invalid("The host request address is invalid."))?;
        let allowed = match self.authority {
            Authority::Desktop => url.path().starts_with("/api/mobile/"),
            Authority::Tasks => matches!(
                url.path(),
                "/api/tasks" | "/api/commands" | "/api/proposals" | "/api/changes"
            ),
        };
        if !path.starts_with("/api/")
            || url.origin().ascii_serialization() != self.origin
            || !allowed
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(Failure::invalid(
                "This request is outside the paired host and authority.",
            ));
        }
        Ok(url)
    }
    pub fn draft_key(&self, item: &str) -> String {
        let family = match self.authority {
            Authority::Desktop => "desktop",
            Authority::Tasks => "tasks",
        };
        format!("{}:{family}:{item}", self.id)
    }
    pub fn same_scope(&self, other: &Self) -> bool {
        self.id == other.id
            && self.origin == other.origin
            && self.authority == other.authority
            && self.token == other.token
            && self.pin == other.pin
            && self.addresses == other.addresses
    }
}

pub fn host_title(host: &Host) -> &str {
    if host.name != host.origin && !host.name.is_empty() {
        return &host.name;
    }
    let address = host.origin.trim_end_matches('/');
    let address = address.split_once("://").map_or(address, |(_, host)| host);
    if host.pin.is_some() {
        let host = address.strip_suffix(":7411").unwrap_or(address);
        host.strip_suffix(".local").unwrap_or(host)
    } else {
        address
    }
}
