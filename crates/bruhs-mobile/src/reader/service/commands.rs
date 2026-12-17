use super::*;
use bruhs_mobile_client::{delivery, vault::SecretStore};
use bruhs_models::{mobile::*, Uuid};
use bruhs_peel::companion::commands::Outcome;

pub(super) fn allowed(host: &Host, session: &MobileSessionInfo, action: &MobileAction) -> bool {
    session.device.scopes.contains(&MobileScope::Read)
        && (!matches!(
            action,
            MobileAction::OpenLinkedDraft { .. } | MobileAction::ContinueLinkedDraft { .. }
        ) || session.device.scopes.contains(&MobileScope::Prompt))
        && delivery::can_mutate(host, true, None, Some(session), action.scope(), now_ms())
}

pub(super) async fn submit<T: Transport>(
    client: &HostClient<T>,
    vault: &mut Vault<impl SecretStore>,
    validate: &(impl Fn(&Host) -> Result<(), Failure> + Sync),
    action: MobileAction,
) -> Result<Outcome, Failure> {
    let host = client.host();
    validate(host)?;
    if host.authority != Authority::Desktop || host.expires_at_ms.is_some_and(|end| end <= now_ms())
    {
        return Err(Failure::Access);
    }
    match &action {
        MobileAction::Prompt { text, .. } if valid_mobile_prompt(text) => {}
        MobileAction::OpenLinkedDraft { target } if target.destination().is_ok() => {}
        MobileAction::ContinueLinkedDraft { link_id, .. } if !link_id.is_nil() => {}
        MobileAction::SetModel {
            expected_model,
            model,
            ..
        } if !model.is_empty() && expected_model != model => {}
        MobileAction::Permission { thread_id, .. }
        | MobileAction::AnswerQuestion { thread_id, .. } => {
            let device = authorize(client).await?;
            if !device.scopes.contains(&action.scope()) {
                return Err(Failure::Access);
            }
            validate(host)?;
            let page = client.thread(thread_id, None).await.map_err(classify)?;
            validate(host)?;
            if !page.matches_permission(&action)
                && !bruhs_peel::companion::question::matches_answer(&page, &action)
            {
                return Ok(Outcome::Rejected);
            }
        }
        _ => return Ok(Outcome::Rejected),
    }
    let session = client.session().await.map_err(classify)?;
    validate(host)?;
    if !allowed(host, &session, &action) {
        return Err(Failure::Access);
    }
    if vault.pending(host).map_err(classify)?.is_some()
        || session
            .last_command
            .as_ref()
            .is_some_and(|r| matches!(r.outcome, MobileCommandOutcome::Pending))
        || vault
            .workspace(host)
            .map_err(classify)?
            .outbox
            .iter()
            .any(|q| q.issue.is_none())
    {
        return Ok(Outcome::Review);
    }
    let command = MobileCommand {
        id: Uuid::new_v4(),
        sequence: session.next_sequence,
        action,
    };
    vault.save_pending(host, Some(&command)).map_err(classify)?;
    let result = client.command(&command).await;
    validate(host)?;
    let receipt = match result {
        Ok(receipt) => receipt,
        Err(error) if error.delivery == Some(bruhs_mobile_client::Delivery::Uncertain) => {
            let status = client.session().await.map_err(classify);
            validate(host)?;
            let status = match status {
                Ok(status) => status,
                Err(Failure::Access) => return Err(Failure::Access),
                Err(_) => return Ok(Outcome::Review),
            };
            if !allowed(host, &status, &command.action) {
                return Err(Failure::Access);
            }
            let delivery::Recovery::Receipt(receipt) =
                delivery::recover_delivery(Some(&command), &status)
            else {
                return Ok(Outcome::Review);
            };
            receipt.clone()
        }
        Err(_) => return Ok(Outcome::Review),
    };
    let outcome = match receipt.outcome {
        MobileCommandOutcome::Pending | MobileCommandOutcome::Unconfirmed => {
            return Ok(Outcome::Review)
        }
        MobileCommandOutcome::Rejected { .. } => Outcome::Rejected,
        MobileCommandOutcome::Accepted { .. }
            if matches!(command.action, MobileAction::OpenLinkedDraft { .. }) =>
        {
            Outcome::Opened(command.id)
        }
        MobileCommandOutcome::Accepted { .. } => Outcome::Accepted,
    };
    if vault.pending(host).map_err(classify)?.as_ref() != Some(&command) {
        return Ok(Outcome::Review);
    }
    vault.save_pending(host, None).map_err(classify)?;
    Ok(outcome)
}
