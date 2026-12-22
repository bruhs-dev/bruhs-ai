use super::{
    classify, now_ms, Authority, DeviceStore, Failure, Host, HostClient, Transport, Vault,
    DEVELOPMENT,
};
use bruhs_mobile_client::{
    host::host_title,
    vault::{SecretStore, UncertainTask},
    Delivery,
};
use bruhs_models::{
    coordination::{CoordinationCommand as Command, PendingApproval, TaskState},
    ids::ThreadId,
    mobile::tasks::{Task, TaskSnapshot},
    Uuid,
};
use bruhs_peel::companion::tasks::{Connection, Outcome, Pending, Request, State, Write};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
};
use tokio::runtime::{Builder, Runtime};

pub(super) fn connect(host: &Host) -> Result<Connection, Failure> {
    if host.authority != Authority::Tasks || host.expires_at_ms.is_some_and(|time| time <= now_ms())
    {
        return Err(Failure::Access);
    }
    let vault = Vault::new(DeviceStore, DEVELOPMENT);
    connect_with(host, super::transport(&vault)?, vault)
}

#[cfg(target_os = "ios")]
pub(crate) fn add(address: &str, token: &str) -> Result<Host, Failure> {
    let vault = Vault::new(DeviceStore, DEVELOPMENT);
    add_with(address, token, super::transport(&vault)?, vault)
}

fn runtime() -> Result<Runtime, Failure> {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::Unavailable)
}

#[cfg(any(test, target_os = "ios"))]
fn add_with(
    address: &str,
    token: &str,
    transport: impl Transport,
    mut vault: Vault<impl SecretStore>,
) -> Result<Host, Failure> {
    let origin =
        bruhs_mobile_client::host::origin_of(address, DEVELOPMENT).map_err(|_| Failure::Access)?;
    let host = Host {
        id: Uuid::new_v4(),
        name: origin.clone(),
        origin,
        token: token.into(),
        authority: Authority::Tasks,
        expires_at_ms: None,
        pin: None,
        addresses: Vec::new(),
        peer: None,
    };
    let client =
        HostClient::new(host.clone(), transport, DEVELOPMENT).map_err(|_| Failure::Access)?;
    let matches = |saved: &Host| {
        saved.authority == Authority::Tasks
            && saved.origin == host.origin
            && saved.token == host.token
    };
    let existing = vault.hosts().map_err(classify)?.into_iter().find(matches);
    if existing
        .as_ref()
        .is_some_and(|h| h.expires_at_ms.is_some_and(|t| t <= now_ms()))
    {
        return Err(Failure::Access);
    }
    let snapshot = runtime()?.block_on(client.tasks()).map_err(classify)?;
    check_ids(&snapshot)?;
    static CATALOG: Mutex<()> = Mutex::new(());
    let _guard = CATALOG.lock().map_err(|_| Failure::Storage)?;
    let current = vault.hosts().map_err(classify)?.into_iter().find(matches);
    if existing.is_some_and(|before| {
        current
            .as_ref()
            .is_none_or(|after| !after.same_scope(&before))
    }) {
        return Err(Failure::Access);
    }
    if let Some(saved) = current {
        if saved.expires_at_ms.is_some_and(|t| t <= now_ms()) {
            return Err(Failure::Access);
        }
        return Ok(saved);
    }
    vault.save_host(&host).map_err(classify)?;
    Ok(host)
}

fn check_ids(snapshot: &TaskSnapshot) -> Result<(), Failure> {
    let mut ids = BTreeSet::new();
    if snapshot
        .tasks
        .iter()
        .any(|task| !ids.insert(task.id.as_str()))
    {
        return Err(Failure::Unavailable);
    }
    Ok(())
}

static ACTIVE: Mutex<BTreeSet<Uuid>> = Mutex::new(BTreeSet::new());
static DRAFTS: Mutex<()> = Mutex::new(());

struct Operation(Uuid);

impl Operation {
    fn start(id: Uuid) -> Result<Self, Failure> {
        if !ACTIVE.lock().map_err(|_| Failure::Storage)?.insert(id) {
            return Err(Failure::Unavailable);
        }
        Ok(Self(id))
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        if let Ok(mut active) = ACTIVE.lock() {
            active.remove(&self.0);
        }
    }
}

struct Channel<T, S> {
    client: HostClient<T>,
    runtime: Runtime,
    storage: Mutex<Vault<S>>,
}

fn pending(marker: UncertainTask) -> Pending {
    Pending {
        id: marker.id,
        description: marker.description,
        at: marker.at,
    }
}

fn same_role(before: &TaskSnapshot, after: &TaskSnapshot) -> bool {
    before.can_control == after.can_control
        && (before.can_control
            || before
                .tasks
                .iter()
                .map(|t| &t.id)
                .eq(after.tasks.iter().map(|t| &t.id)))
}

fn approval<'a>(
    snapshot: &'a TaskSnapshot,
    id: &ThreadId,
    request: &str,
) -> Option<&'a PendingApproval> {
    let mut choices = snapshot
        .tasks
        .iter()
        .find(|t| &t.id == id)?
        .approvals
        .iter()
        .filter(|a| a.id == request);
    let item = choices.next()?;
    choices.next().is_none().then_some(item)
}

fn active(task: &Task) -> bool {
    task.state.active() || task.state == TaskState::Ready
}

fn answer(task: &Task) -> Option<(bruhs_models::EpochMs, &str)> {
    task.messages
        .iter()
        .rev()
        .find(|message| message.role == "assistant")
        .map(|message| (message.at, message.text.as_str()))
}

fn current(write: &Write, old: &TaskSnapshot, new: &TaskSnapshot) -> bool {
    let Write::Command(cmd) = write else {
        return matches!(write, Write::Proposal(text) if !text.trim().is_empty() && !new.tasks.is_empty());
    };
    let pair = |id: &ThreadId| {
        old.tasks
            .iter()
            .find(|task| &task.id == id)
            .zip(new.tasks.iter().find(|task| &task.id == id))
    };
    let exists = |id: &ThreadId| pair(id).is_some();
    match cmd.as_ref() {
        Command::Create { task, parent_id } => {
            parent_id.as_ref().is_none_or(exists)
                && bruhs_models::coordination::validate_new_task(task).is_ok()
        }
        Command::Send { id, prompt } | Command::Fork { id, prompt, .. } => {
            exists(id) && !prompt.trim().is_empty()
        }
        Command::Cancel { id } => pair(id).is_some_and(|(a, b)| active(a) && active(b)),
        Command::ScheduleReset { id } => pair(id).is_some_and(|(a, b)| !active(a) && !active(b)),
        Command::BringBack { id } => pair(id).is_some_and(|(a, b)| {
            !active(a)
                && !active(b)
                && a.parent_id == b.parent_id
                && a.parent_id.as_ref().is_some_and(exists)
                && a.title == b.title
                && answer(a).is_some_and(|previous| answer(b) == Some(previous))
        }),
        Command::Approval { id, request_id, .. } => {
            matches!((approval(old,id,request_id),approval(new,id,request_id)),
                (Some(a),Some(b)) if a.tool==b.tool && a.input==b.input)
        }
        _ => false,
    }
}

impl<T: Transport, S: SecretStore> Channel<T, S> {
    fn vault(&self) -> Result<std::sync::MutexGuard<'_, Vault<S>>, Failure> {
        let host = self.client.host();
        let vault = self.storage.lock().map_err(|_| Failure::Storage)?;
        if host.authority != Authority::Tasks
            || host.expires_at_ms.is_some_and(|t| t <= now_ms())
            || !vault.hosts().map_err(classify)?.iter().any(|saved| {
                saved.same_scope(host)
                    && saved.peer == host.peer
                    && saved.expires_at_ms == host.expires_at_ms
            })
        {
            return Err(Failure::Access);
        }
        Ok(vault)
    }

    fn load(&self, prior: Option<&TaskSnapshot>) -> Result<State, Failure> {
        let host = self.client.host();
        let before = self.vault()?.task_pending(host).map_err(classify)?;
        let snapshot = self
            .runtime
            .block_on(self.client.tasks())
            .map_err(classify)?;
        if self.vault()?.task_pending(host).map_err(classify)? != before {
            return Err(Failure::Storage);
        }
        check_ids(&snapshot)?;
        if prior.is_some_and(|old| !same_role(old, &snapshot)) {
            return Err(Failure::Access);
        }
        Ok(State {
            snapshot: Arc::new(snapshot),
            pending: before.map(pending),
        })
    }

    fn clear(&self, id: Uuid) -> Result<(), Failure> {
        let host = self.client.host();
        let mut vault = self.vault()?;
        if vault.task_pending(host).map_err(classify)?.map(|m| m.id) != Some(id) {
            return Err(Failure::Storage);
        }
        vault.save_task_pending(host, None).map_err(classify)
    }

    fn perform(&self, prior: &State, request: Request) -> Result<Outcome, Failure> {
        let host = self.client.host();
        let _operation = Operation::start(host.id)?;
        match request {
            Request::Refresh => Ok(Outcome::Loaded(self.load(Some(&prior.snapshot))?)),
            Request::Acknowledge(id) => {
                if prior.pending.as_ref().map(|p| p.id) != Some(id) {
                    return Err(Failure::Storage);
                }
                let mut state = self.load(Some(&prior.snapshot))?;
                self.clear(id)?;
                state.pending = None;
                Ok(Outcome::Loaded(state))
            }
            Request::Submit(write, description) => {
                if prior.snapshot.can_control != matches!(write, Write::Command(_)) {
                    return Err(Failure::Access);
                }
                if let Some(marker) = self.vault()?.task_pending(host).map_err(classify)? {
                    return Ok(Outcome::Uncertain(pending(marker)));
                }
                if prior.pending.is_some() {
                    return Err(Failure::Storage);
                }
                let fresh = self.load(Some(&prior.snapshot))?;
                if !current(&write, &prior.snapshot, &fresh.snapshot) {
                    return Ok(Outcome::Rejected);
                }
                let marker = UncertainTask {
                    id: Uuid::new_v4(),
                    description: description.into(),
                    at: u64::try_from(now_ms()).unwrap_or_default(),
                };
                {
                    let mut vault = self.vault()?;
                    if vault.task_pending(host).map_err(classify)?.is_some() {
                        return Err(Failure::Storage);
                    }
                    vault
                        .save_task_pending(host, Some(&marker))
                        .map_err(classify)?;
                }
                let result = match write {
                    Write::Command(cmd) => self
                        .runtime
                        .block_on(self.client.task_command(&cmd))
                        .map(Arc::new),
                    Write::Proposal(text) => self
                        .runtime
                        .block_on(self.client.proposal(&text))
                        .and_then(|proposal| {
                            if proposal.text != text
                                || !fresh
                                    .snapshot
                                    .tasks
                                    .iter()
                                    .any(|task| task.id == proposal.task_id)
                            {
                                return Err(bruhs_mobile_client::Failure::new(
                                    super::FailureKind::Conflict,
                                    "Unexpected proposal receipt.",
                                ));
                            }
                            Ok(fresh.snapshot)
                        }),
                };
                let outcome = match result {
                    Ok(snapshot)
                        if same_role(&prior.snapshot, &snapshot)
                            && check_ids(&snapshot).is_ok() =>
                    {
                        Outcome::Accepted(State {
                            snapshot,
                            pending: None,
                        })
                    }
                    Err(e) if e.delivery == Some(Delivery::Rejected) => {
                        self.clear(marker.id)?;
                        match e.kind {
                            super::FailureKind::Unauthorized => return Err(Failure::Access),
                            super::FailureKind::Forbidden => {
                                self.load(Some(&prior.snapshot))?;
                            }
                            _ => {}
                        }
                        return Ok(Outcome::Rejected);
                    }
                    _ => {
                        if self.vault()?.task_pending(host).map_err(classify)?.as_ref()
                            != Some(&marker)
                        {
                            return Err(Failure::Storage);
                        }
                        return Ok(Outcome::Uncertain(pending(marker)));
                    }
                };
                self.clear(marker.id)?;
                Ok(outcome)
            }
        }
    }
}

fn connect_with(
    host: &Host,
    transport: impl Transport + 'static,
    vault: Vault<impl SecretStore + 'static>,
) -> Result<Connection, Failure> {
    let _operation = Operation::start(host.id)?;
    let channel = Arc::new(Channel {
        client: HostClient::new(host.clone(), transport, DEVELOPMENT).map_err(classify)?,
        runtime: runtime()?,
        storage: Mutex::new(vault),
    });
    let initial = channel.load(None)?;
    let drafts = channel.vault()?.drafts(host).map_err(classify)?;
    let expected = Mutex::new(drafts.clone());
    let state = Mutex::new(initial.clone());
    let worker = channel.clone();
    Ok(Connection {
        name: host_title(host).to_owned(),
        initial,
        drafts,
        perform: Arc::new(move |request| {
            let mut previous = state.try_lock().map_err(|_| Failure::Unavailable)?;
            let outcome = worker.perform(&previous, request)?;
            if let Outcome::Loaded(current) | Outcome::Accepted(current) = &outcome {
                *previous = current.clone();
            }
            drop(previous);
            Ok(outcome)
        }),
        save_draft: Arc::new(move |id, value| {
            bruhs_models::ids::validate_id(id).map_err(|_| Failure::Storage)?;
            let _guard = DRAFTS.lock().map_err(|_| Failure::Storage)?;
            let mut expected = expected.lock().map_err(|_| Failure::Storage)?;
            let mut vault = channel.vault()?;
            let host = channel.client.host();
            let mut all = vault.drafts(host).map_err(classify)?;
            if expected.get(id) != all.get(id) {
                return Err(Failure::Storage);
            }
            if value.is_empty() {
                all.remove(id);
            } else {
                all.insert(id.into(), value.into());
            }
            vault.save_drafts(host, &all).map_err(classify)?;
            drop(vault);
            if value.is_empty() {
                expected.remove(id);
            } else {
                expected.insert(id.into(), value.into());
            }
            drop(expected);
            Ok(())
        }),
    })
}

#[cfg(test)]
mod tests;
