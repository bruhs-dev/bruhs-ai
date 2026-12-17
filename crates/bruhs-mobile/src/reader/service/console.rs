use super::*;
use bruhs_mobile_client::{vault::SecretStore, Delivery};
use bruhs_models::{
    mobile::{MobileAction, MobileCommand, MobileCommandOutcome, TerminalInput},
    Uuid,
};
use bruhs_peel::companion::commands::Outcome;

pub(super) async fn send<T: Transport>(
    client: &HostClient<T>,
    vault: &Vault<impl SecretStore>,
    validate: &(impl Fn(&Host) -> Result<(), Failure> + Sync),
    device: Uuid,
    session: Uuid,
    input: TerminalInput,
) -> Result<Outcome, Failure> {
    if session.is_nil() || !input.valid() {
        return Ok(Outcome::Rejected);
    }
    let host = client.host();
    let current = || {
        if device.is_nil()
            || host.id != device
            || host.authority != Authority::Desktop
            || host
                .expires_at_ms
                .is_some_and(|deadline| deadline <= now_ms())
        {
            return Err(Failure::Access);
        }
        validate(host)
    };
    current()?;
    let status = client.session().await;
    current()?;
    let status = status.map_err(|error| match error.kind {
        FailureKind::Invalid => Failure::Access,
        _ => classify(error),
    })?;
    let action = MobileAction::TerminalInput { session, input };
    if status.device.id != device
        || !status.device.scopes.contains(&MobileScope::Terminal)
        || !commands::allowed(host, &status, &action)
    {
        return Err(Failure::Access);
    }
    if status.next_sequence == 0
        || status.last_command.as_ref().is_some_and(|receipt| {
            receipt.sequence >= status.next_sequence
                || matches!(receipt.outcome, MobileCommandOutcome::Pending)
        })
        || vault.pending(host).map_err(classify)?.is_some()
        || vault
            .workspace(host)
            .map_err(classify)?
            .outbox
            .iter()
            .any(|item| item.issue.is_none())
    {
        return Ok(Outcome::Review);
    }
    current()?;
    if status.device.expires_at_ms <= now_ms() {
        return Err(Failure::Access);
    }
    let command = MobileCommand {
        id: Uuid::new_v4(),
        sequence: status.next_sequence,
        action,
    };
    let result = client.command(&command).await;
    current()?;
    match result {
        Ok(receipt) => Ok(match receipt.outcome {
            MobileCommandOutcome::Accepted { .. } => Outcome::Accepted,
            MobileCommandOutcome::Rejected { .. } => Outcome::Rejected,
            MobileCommandOutcome::Pending | MobileCommandOutcome::Unconfirmed => Outcome::Review,
        }),
        Err(error) if error.delivery == Some(Delivery::Rejected) => match error.kind {
            FailureKind::Unauthorized | FailureKind::Forbidden => Err(Failure::Access),
            FailureKind::Conflict => Ok(Outcome::Review),
            _ => Ok(Outcome::Rejected),
        },
        Err(_) => Ok(Outcome::Review),
    }
}

#[cfg(test)]
mod tests;
