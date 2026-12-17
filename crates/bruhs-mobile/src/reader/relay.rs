use bruhs_mobile_client::{
    host::origin_of,
    transport::HttpsTransport,
    vault::{PrivateRelay, SecretStore, Vault},
};
use bruhs_peel::companion::paired::relay::{Error, Profile, Read, Save};
use std::sync::{Arc, Mutex};

type Wait = Box<dyn FnOnce() -> Result<Option<String>, Error> + Send>;

#[cfg(target_os = "ios")]
pub(super) fn reader() -> Read {
    use bruhs_device::{start_pairing_input, DeviceStore, PairingInput};
    profiles(Vault::new(DeviceStore, super::service::DEVELOPMENT), || {
        let sheet =
            start_pairing_input(PairingInput::RelayToken).map_err(|_| Error::Unavailable)?;
        Ok(Box::new(move || {
            sheet.wait().map_err(|_| Error::Unavailable)
        }))
    })
}

fn profiles<S: SecretStore + 'static>(
    vault: Vault<S>,
    prompt: fn() -> Result<Wait, Error>,
) -> Read {
    let vault = Arc::new(Mutex::new(vault));
    Arc::new(move || {
        let current = vault
            .lock()
            .map_err(|_| Error::Storage)?
            .relay()
            .map_err(|_| Error::Storage)?;
        let origin = current
            .as_ref()
            .map(|p| origin_of(p.origin(), false))
            .transpose()
            .map_err(|_| Error::Storage)?;
        let current = current.map(Arc::new);
        let clear = {
            let vault = vault.clone();
            let current = current.clone();
            Arc::new(move || update(&vault, current.as_deref(), None))
        };
        let vault = vault.clone();
        Ok(Profile {
            origin,
            clear,
            present: Arc::new(move |address| {
                let origin = relay_origin(address)?;
                let wait = prompt()?;
                let vault = vault.clone();
                let current = current.clone();
                Ok(Box::new(move || {
                    let Some(token) = wait()? else {
                        return Ok(None);
                    };
                    let next = PrivateRelay::new(&origin, &token).map_err(|_| Error::Token)?;
                    let save: Save =
                        Box::new(move || update(&vault, current.as_deref(), Some(&next)));
                    Ok(Some(save))
                }))
            }),
        })
    })
}

fn relay_origin(address: &str) -> Result<String, Error> {
    let address = address.trim();
    let (_, authority) = address.split_once("://").ok_or(Error::Address)?;
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.contains(['/', '\\', '@']) || address.chars().any(char::is_whitespace) {
        return Err(Error::Address);
    }
    origin_of(address, false).map_err(|_| Error::Address)
}

fn update<S: SecretStore>(
    vault: &Mutex<Vault<S>>,
    expected: Option<&PrivateRelay>,
    next: Option<&PrivateRelay>,
) -> Result<(), Error> {
    match next {
        Some(profile) => HttpsTransport::with_relay(profile),
        None if expected.is_some() => HttpsTransport::new(),
        None => return Err(Error::Changed),
    }
    .map_err(|_| Error::Unavailable)?;
    let mut vault = vault.lock().map_err(|_| Error::Storage)?;
    if vault.relay().map_err(|_| Error::Storage)?.as_ref() != expected {
        return Err(Error::Changed);
    }
    vault.save_relay(next).map_err(|_| Error::Storage)
}

#[cfg(test)]
mod tests;
