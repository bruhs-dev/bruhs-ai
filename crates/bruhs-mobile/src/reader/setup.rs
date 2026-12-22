use super::service::{now_ms, DEVELOPMENT};
use bruhs_mobile_client::{
    client::{pair_desktop, paired_host},
    host::{parse_pairing, Host, Pairing},
    transport::Transport,
    vault::{SecretStore, Vault},
    Delivery, FailureKind,
};
use bruhs_models::mobile::MobileScope;
use bruhs_peel::companion::paired::{Computer, Issue, Offer, Route};

#[cfg(target_os = "ios")]
pub(super) fn present(
    source: bruhs_peel::companion::paired::Source,
) -> Result<bruhs_peel::companion::paired::Pending, Issue> {
    use bruhs_device::{start_pairing_input, PairingInput};
    use bruhs_peel::companion::paired::Source;
    let (kind, problem) = match source {
        Source::Scan => (PairingInput::Scan, Issue::Camera),
        Source::Paste => (PairingInput::Paste, Issue::Input),
    };
    let sheet = start_pairing_input(kind).map_err(|_| problem)?;
    Ok(Box::new(move || {
        let input = sheet.wait().map_err(|_| problem)?;
        input.as_deref().map(offer).transpose()
    }))
}

#[cfg(target_os = "ios")]
pub(super) fn offer(value: &str) -> Result<Offer, Issue> {
    use super::service;
    use bruhs_device::DeviceStore;
    review(value, |pairing| {
        let mut vault = Vault::new(DeviceStore, DEVELOPMENT);
        let transport = service::transport(&vault).map_err(|_| Issue::Unavailable)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Issue::Unavailable)?;
        runtime
            .block_on(save(&transport, &mut vault, pairing))
            .map(service::computer)
    })
}

fn review(
    value: &str,
    confirm: impl FnOnce(Pairing) -> Result<Computer, Issue> + Send + 'static,
) -> Result<Offer, Issue> {
    let pairing = parse_pairing(value, DEVELOPMENT).map_err(|_| Issue::Invalid)?;
    let route = match &pairing.peer {
        None => Route::Direct,
        Some(peer) if peer.remote() => Route::Remote,
        Some(_) => Route::Local,
    };
    Ok(Offer::new(
        pairing.origin.clone(),
        pairing.pin.is_some(),
        route,
        move || confirm(pairing),
    ))
}

async fn save(
    transport: &impl Transport,
    vault: &mut Vault<impl SecretStore>,
    pairing: Pairing,
) -> Result<Host, Issue> {
    vault.hosts().map_err(|_| Issue::Unavailable)?;
    let result = pair_desktop(transport, &pairing, "Bruhs mobile", DEVELOPMENT)
        .await
        .map_err(|failure| match failure.delivery {
            Some(Delivery::Rejected) if failure.kind == FailureKind::Unauthorized => {
                Issue::LinkUnavailable
            }
            Some(Delivery::Rejected) => Issue::Rejected,
            _ => Issue::Uncertain,
        })?;
    if result.device.revoked
        || result.device.expires_at_ms <= now_ms()
        || !result.device.scopes.contains(&MobileScope::Read)
    {
        return Err(Issue::Uncertain);
    }
    let host = paired_host(&pairing, result).map_err(|_| Issue::Uncertain)?;
    vault.save_host(&host).map_err(|_| Issue::Storage)?;
    Ok(host)
}

#[cfg(test)]
mod tests;

#[cfg(all(target_os = "ios", feature = "peel-actions"))]
pub(super) fn task_host(address: &str) -> Result<bruhs_peel::companion::paired::Pending, Issue> {
    use super::service::{computer, tasks};
    use bruhs_peel::companion::paired::Failure;

    let address = bruhs_mobile_client::host::origin_of(address, DEVELOPMENT)
        .map_err(|_| Issue::TaskAddress)?;
    let sheet = bruhs_device::start_pairing_input(bruhs_device::PairingInput::TaskToken)
        .map_err(|_| Issue::Input)?;
    Ok(Box::new(move || {
        let Some(token) = sheet.wait().map_err(|_| Issue::Input)? else {
            return Ok(None);
        };
        task_offer(&address, token, |origin, token| {
            tasks::add(origin, token)
                .map(computer)
                .map_err(|failure| match failure {
                    Failure::Storage => Issue::TaskStorage,
                    _ => Issue::TaskAccess,
                })
        })
        .map(Some)
    }))
}

#[cfg(all(any(target_os = "ios", test), feature = "peel-actions"))]
fn task_offer(
    address: &str,
    token: String,
    connect: impl FnOnce(&str, &str) -> Result<Computer, Issue> + Send + 'static,
) -> Result<Offer, Issue> {
    let origin = bruhs_mobile_client::host::origin_of(address, DEVELOPMENT)
        .map_err(|_| Issue::TaskAddress)?;
    if token.is_empty()
        || token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(Issue::TaskAddress);
    }
    Ok(Offer::new(origin.clone(), false, Route::Tasks, move || {
        connect(&origin, &token)
    }))
}
