use super::*;

use bruhs_mobile_client::vault::SecretStore;
use bruhs_peel::companion::paired::Removal;
use std::sync::Mutex;

pub(super) fn attach(computer: Computer, host: Host) -> Computer {
    if host.id.is_nil() || host.validate(DEVELOPMENT).is_err() {
        return computer;
    }
    let busy = Mutex::new(());
    computer.with_removal(host.origin.clone(), can_revoke(&host), move |action| {
        let _guard = busy.try_lock().map_err(|_| Failure::Unavailable)?;
        remove(
            &mut Vault::new(DeviceStore, DEVELOPMENT),
            &host,
            action,
            super::transport,
        )
    })
}

fn can_revoke(host: &Host) -> bool {
    host.authority == Authority::Desktop && host.expires_at_ms.is_none_or(|end| end > now_ms())
}

fn check_saved(vault: &Vault<impl SecretStore>, host: &Host) -> Result<(), Failure> {
    let saved = vault.hosts().map_err(|_| Failure::Storage)?;
    let mut matching = saved.iter().filter(|h| h.id == host.id);
    if host.id.is_nil() || matching.next() != Some(host) || matching.next().is_some() {
        return Err(Failure::Access);
    }
    Ok(())
}

fn remove<S: SecretStore, T: Transport>(
    vault: &mut Vault<S>,
    host: &Host,
    action: Removal,
    transport: impl FnOnce(&Vault<S>) -> Result<T, Failure>,
) -> Result<(), Failure> {
    check_saved(vault, host)?;
    if action == Removal::Revoke {
        if !can_revoke(host) {
            return Err(Failure::Access);
        }
        let client =
            HostClient::new(host.clone(), transport(vault)?, DEVELOPMENT).map_err(classify)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| Failure::Unavailable)?;
        check_saved(vault, host)?;
        if !can_revoke(host) {
            return Err(Failure::Access);
        }
        let response = runtime.block_on(client.disconnect());
        check_saved(vault, host)?;
        response.map_err(classify)?;
    }
    vault.remove_matching_host(host).map_err(classify)
}

#[cfg(test)]
mod tests;
