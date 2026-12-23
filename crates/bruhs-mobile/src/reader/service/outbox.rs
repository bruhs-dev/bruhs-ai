use super::*;
use bruhs_mobile_client::{
    delivery::{self, Recovery},
    vault::SecretStore,
};
use bruhs_models::mobile::*;
use bruhs_peel::companion::outbox::{linked_id, Attempt, Edit, ResultKind, State};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn edit(
    vault: &mut Vault<impl SecretStore>,
    host: &Host,
    change: Edit<'_>,
) -> Result<State, Failure> {
    let mut workspace = vault.workspace(host).map_err(classify)?;
    let mut pending = vault.pending(host).map_err(classify)?;
    let mut ids = BTreeSet::new();
    if workspace
        .outbox
        .iter()
        .any(|q| q.id.is_nil() || !ids.insert(q.id))
    {
        return Err(Failure::Storage);
    }
    match change {
        Edit::Read => {}
        Edit::Enqueue(item) => {
            if item.id.is_nil()
                || item.issue.is_some()
                || item.thread_id.is_empty()
                || !valid_mobile_prompt(&item.text)
                || item.text.trim() != item.text
                || pending
                    .as_ref()
                    .is_some_and(|cmd| cmd.id == item.id || cmd.action == item.action())
                || workspace
                    .outbox
                    .iter()
                    .any(|q| q.id == item.id || q.matches(&item.thread_id, &item.text))
            {
                return Err(Failure::Storage);
            }
            workspace.outbox.push(item.clone());
            vault.save_workspace(host, &workspace).map_err(classify)?;
        }
        Edit::Remove(id) => {
            if pending.as_ref().is_some_and(|cmd| cmd.id == id) {
                return Err(Failure::Storage);
            }
            workspace.outbox.retain(|q| q.id != id);
            vault.save_workspace(host, &workspace).map_err(classify)?;
        }
        Edit::Settle(cmd, receipt) => {
            if pending.as_ref() != Some(cmd)
                || receipt.id != cmd.id
                || receipt.sequence != cmd.sequence
                || matches!(receipt.outcome, MobileCommandOutcome::Pending)
                || workspace
                    .outbox
                    .iter()
                    .any(|q| q.id == cmd.id && q.action() != cmd.action)
            {
                return Err(Failure::Storage);
            }
            let MobileAction::Prompt { thread_id, text } = &cmd.action else {
                let supported = matches!(
                    cmd.action,
                    MobileAction::SetModel { .. }
                        | MobileAction::Permission { .. }
                        | MobileAction::AnswerQuestion { .. }
                ) || (linked_id(cmd).is_some()
                    && matches!(
                        receipt.outcome,
                        MobileCommandOutcome::Accepted { .. }
                            | MobileCommandOutcome::Rejected { .. }
                    ));
                if !supported {
                    return Err(Failure::Storage);
                }
                vault.save_pending(host, None).map_err(classify)?;
                return Ok(State {
                    items: workspace.outbox,
                    pending: None,
                });
            };
            let accepted = matches!(receipt.outcome, MobileCommandOutcome::Accepted { .. });
            if accepted {
                let _guard = DRAFTS.lock().map_err(|_| Failure::Storage)?;
                let mut drafts = vault.drafts(host).map_err(classify)?;
                if drafts
                    .get(thread_id)
                    .is_some_and(|draft| draft.trim() == text)
                {
                    drafts.remove(thread_id);
                    vault.save_drafts(host, &drafts).map_err(classify)?;
                }
            }
            if let Some(item) = workspace.outbox.iter_mut().find(|q| q.id == cmd.id) {
                if accepted {
                    workspace.outbox.retain(|q| q.id != cmd.id);
                } else {
                    item.issue = delivery::delivery_status(receipt).map(str::to_owned);
                }
                vault.save_workspace(host, &workspace).map_err(classify)?;
            } else if !accepted {
                workspace.outbox.push(MobileQueuedPrompt {
                    id: cmd.id,
                    thread_id: thread_id.clone(),
                    text: text.clone(),
                    issue: delivery::delivery_status(receipt).map(str::to_owned),
                });
                vault.save_workspace(host, &workspace).map_err(classify)?;
            }
            vault.save_pending(host, None).map_err(classify)?;
            pending = None;
        }
    }
    Ok(State {
        items: workspace.outbox,
        pending,
    })
}

pub(super) async fn attempt<T: Transport>(
    client: &HostClient<T>,
    vault: &mut Vault<impl SecretStore>,
    validate: &(impl Fn(&Host) -> Result<(), Failure> + Sync),
    work: &Attempt,
    active: &AtomicBool,
) -> Result<ResultKind, Failure> {
    let host = client.host();
    let check = || {
        validate(host)?;
        if host.authority != Authority::Desktop || host.expires_at_ms.is_some_and(|t| t <= now_ms())
        {
            return Err(Failure::Access);
        }
        if !active.load(Ordering::Acquire) {
            return Err(Failure::Unavailable);
        }
        Ok(())
    };
    check()?;
    let session = client.session().await.map_err(classify)?;
    check()?;
    let scope = match work {
        Attempt::Deliver(_) => MobileScope::Prompt,
        Attempt::Check(command) | Attempt::Retry(command) => command.action.scope(),
    };
    if !session.device.scopes.contains(&MobileScope::Read)
        || !delivery::can_mutate(host, true, None, Some(&session), scope, now_ms())
    {
        return Err(Failure::Access);
    }
    let state = edit(vault, host, Edit::Read)?;
    let command = match work {
        Attempt::Deliver(item) => {
            if state.pending.is_some()
                || state.next() != Some(item)
                || item.thread_id.is_empty()
                || !valid_mobile_prompt(&item.text)
                || session.last_command.as_ref().is_some_and(|last| {
                    last.id == item.id || matches!(last.outcome, MobileCommandOutcome::Pending)
                })
            {
                return Ok(ResultKind::Review);
            }
            let command = MobileCommand {
                id: item.id,
                sequence: session.next_sequence,
                action: item.action(),
            };
            vault.save_pending(host, Some(&command)).map_err(classify)?;
            command
        }
        Attempt::Check(command) | Attempt::Retry(command) => {
            if state.pending.as_ref() != Some(command)
                || !match &command.action {
                    MobileAction::Prompt { thread_id, text } => {
                        !thread_id.is_empty() && valid_mobile_prompt(text)
                    }
                    MobileAction::SetModel {
                        thread_id,
                        expected_model,
                        model,
                    } => !thread_id.is_empty() && !model.is_empty() && expected_model != model,
                    MobileAction::Permission { thread_id, .. }
                    | MobileAction::AnswerQuestion { thread_id, .. } => !thread_id.is_empty(),
                    _ => linked_id(command).is_some() && matches!(work, Attempt::Check(_)),
                }
                || state
                    .items
                    .iter()
                    .any(|q| q.id == command.id && q.action() != command.action)
            {
                return Ok(ResultKind::Review);
            }
            let recovery = delivery::recover_delivery(Some(command), &session);
            if let Some(id) = linked_id(command) {
                if !commands::allowed(host, &session, &command.action) {
                    return Err(Failure::Access);
                }
                let Recovery::Receipt(receipt) = recovery else {
                    return Ok(ResultKind::Review);
                };
                match receipt.outcome {
                    MobileCommandOutcome::Rejected { .. } => {
                        return Ok(ResultKind::Receipt(command.clone(), receipt.clone()))
                    }
                    MobileCommandOutcome::Accepted { .. } => {}
                    _ => return Ok(ResultKind::Review),
                }
                check()?;
                let link = client.linked_draft(id).await.map_err(classify)?;
                check()?;
                let after = client.session().await.map_err(classify)?;
                check()?;
                if after.device.id != session.device.id
                    || !commands::allowed(host, &after, &command.action)
                {
                    return Err(Failure::Access);
                }
                if link.link_id != id
                    || after.last_command.as_ref() != Some(receipt)
                    || matches!(link.state, MobileLinkStatus::Preparing)
                {
                    return Ok(ResultKind::Review);
                }
                return Ok(ResultKind::Linked(
                    command.clone(),
                    receipt.clone(),
                    Arc::new(link),
                ));
            }
            if recovery.permits_exact_retry() {
                if !matches!(work, Attempt::Retry(_)) {
                    return Ok(match recovery {
                        Recovery::Receipt(_) => ResultKind::Reserved(command.clone()),
                        _ => ResultKind::Retry(command.clone()),
                    });
                }
                if let MobileAction::Permission { thread_id, .. }
                | MobileAction::AnswerQuestion { thread_id, .. } = &command.action
                {
                    check()?;
                    let page = client.thread(thread_id, None).await.map_err(classify)?;
                    check()?;
                    if !page.matches_permission(&command.action)
                        && !bruhs_peel::companion::question::matches_answer(&page, &command.action)
                    {
                        return Ok(ResultKind::Review);
                    }
                    let refreshed = client.session().await.map_err(classify)?;
                    check()?;
                    if !commands::allowed(host, &refreshed, &command.action) {
                        return Err(Failure::Access);
                    }
                    let latest = delivery::recover_delivery(Some(command), &refreshed);
                    if !latest.permits_exact_retry() {
                        return Ok(match latest {
                            Recovery::Receipt(receipt) => {
                                ResultKind::Receipt(command.clone(), receipt.clone())
                            }
                            _ => ResultKind::Review,
                        });
                    }
                }
                command.clone()
            } else if let Recovery::Receipt(receipt) = recovery {
                return Ok(ResultKind::Receipt(command.clone(), receipt.clone()));
            } else {
                return Ok(ResultKind::Review);
            }
        }
    };
    check()?;
    if vault.pending(host).map_err(classify)?.as_ref() != Some(&command) {
        return Ok(ResultKind::Review);
    }
    let result = client.command(&command).await;
    validate(host)?;
    let receipt = match result {
        Ok(receipt) => receipt,
        Err(error) if error.delivery == Some(bruhs_mobile_client::Delivery::Uncertain) => {
            check()?;
            let status = client.session().await.map_err(classify)?;
            check()?;
            if !commands::allowed(host, &status, &command.action) {
                return Err(Failure::Access);
            }
            match delivery::recover_delivery(Some(&command), &status) {
                Recovery::Receipt(receipt) => receipt.clone(),
                Recovery::Retry(_) => return Ok(ResultKind::Retry(command.clone())),
                Recovery::Review | Recovery::Clear => return Ok(ResultKind::Review),
            }
        }
        Err(error) => {
            return if classify(error) == Failure::Access {
                Err(Failure::Access)
            } else {
                Ok(ResultKind::Review)
            }
        }
    };
    if matches!(receipt.outcome, MobileCommandOutcome::Pending) {
        return Ok(ResultKind::Reserved(command));
    }
    Ok(ResultKind::Receipt(command, receipt))
}
