use super::super::command_tests::Memory;
use super::*;
use bruhs_mobile_client::{
    transport::{WireRequest, WireResponse},
    vault::UncertainTask,
    ClientResult, Failure as ClientFailure,
};
use bruhs_models::Uuid;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Clone, Default)]
struct Store {
    data: Memory,
    swap_after_read: Arc<Mutex<Option<Host>>>,
    locked: Arc<AtomicBool>,
}

impl SecretStore for Store {
    fn get(&self, key: &str) -> ClientResult<Option<Vec<u8>>> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(ClientFailure::new(FailureKind::Storage, "Locked"));
        }
        let bytes = self.data.get(key)?;
        let replacement = self.swap_after_read.lock().unwrap().take();
        if let Some(current) = replacement {
            let mut other = self.vault();
            other.remove_host(current.id)?;
            other.save_host(&current)?;
            other.save_drafts(&current, &[("keep".to_owned(), "Draft".to_owned())].into())?;
        }
        Ok(bytes)
    }

    fn set(&self, key: &str, value: &[u8]) -> ClientResult<()> {
        assert!(!self.locked.load(Ordering::SeqCst));
        self.data.set(key, value)
    }

    fn remove(&self, key: &str) -> ClientResult<()> {
        assert!(!self.locked.load(Ordering::SeqCst));
        self.data.remove(key)
    }
}

impl Store {
    fn vault(&self) -> Vault<Self> {
        Vault::new(self.clone(), false)
    }
}

fn host(authority: Authority) -> Host {
    Host {
        id: Uuid::new_v4(),
        name: "Computer".into(),
        origin: "https://computer.invalid:7411".into(),
        authority,
        token: "fixture".into(),
        expires_at_ms: None,
        pin: None,
        addresses: vec![],
        peer: None,
    }
}

enum Response {
    Confirmed,
    Unconfirmed,
    Rejected,
    Lost,
    Replace(Box<Host>),
    Locked,
}

struct Wire {
    store: Store,
    response: Response,
    calls: Arc<AtomicUsize>,
}

impl Transport for Wire {
    async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
        assert_eq!(self.calls.fetch_add(1, Ordering::SeqCst), 0);
        assert_eq!(request.method.as_str(), "POST");
        assert_eq!(
            request.url.as_str(),
            "https://computer.invalid:7411/api/mobile/disconnect"
        );
        assert!(request.token.as_deref() == Some("fixture"));
        assert_eq!(request.body.as_deref(), Some(b"{}".as_slice()));
        let mut status = 200u16;
        let mut body = br#"{"disconnected":true}"#.to_vec();
        match &self.response {
            Response::Confirmed => {}
            Response::Unconfirmed => body = br#"{"disconnected":false}"#.to_vec(),
            Response::Rejected => status = 403,
            Response::Lost => {
                return Err(ClientFailure::new(FailureKind::Network, "lost response"))
            }
            Response::Replace(new) => {
                let mut other = self.store.vault();
                other.remove_host(new.id)?;
                other.save_host(new)?;
                other.save_drafts(new, &[("new".to_owned(), "Preserve".to_owned())].into())?;
            }
            Response::Locked => self.store.locked.store(true, Ordering::SeqCst),
        }
        Ok(WireResponse {
            status: status.try_into().unwrap(),
            body,
        })
    }
}

fn revoke(store: &Store, host: &Host, response: Response) -> Result<(), Failure> {
    let calls = Arc::new(AtomicUsize::new(0));
    let result = remove(&mut store.vault(), host, Removal::Revoke, |_| {
        Ok(Wire {
            store: store.clone(),
            response,
            calls: calls.clone(),
        })
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    result
}

fn offline(_: &Vault<Store>) -> Result<Wire, Failure> {
    panic!("local or invalid removal tried to connect")
}

#[test]
fn forget_works_offline_for_expired_desktop_and_task_hosts_and_only_cleans_the_target() {
    for authority in [Authority::Desktop, Authority::Tasks] {
        let store = Store::default();
        let mut vault = store.vault();
        let mut old = host(authority);
        old.expires_at_ms = Some(0);
        let keep = host(authority);
        for saved in [&old, &keep] {
            vault.save_host(saved).unwrap();
            vault
                .save_drafts(saved, &[("draft".to_owned(), "Saved".to_owned())].into())
                .unwrap();
        }
        if authority == Authority::Tasks {
            vault
                .save_task_pending(
                    &old,
                    Some(&UncertainTask {
                        id: Uuid::new_v4(),
                        description: "Proposal".into(),
                        at: 1,
                    }),
                )
                .unwrap();
        } else {
            let mut workspace = vault.workspace(&old).unwrap();
            workspace.pinned.insert("thread".into());
            vault.save_workspace(&old, &workspace).unwrap();
        }
        assert!(!can_revoke(&old));
        assert_eq!(
            remove(&mut vault, &old, Removal::Revoke, offline),
            Err(Failure::Access)
        );
        remove(&mut vault, &old, Removal::Forget, offline).unwrap();
        assert_eq!(vault.hosts().unwrap(), vec![keep.clone()]);
        assert_eq!(vault.drafts(&keep).unwrap()["draft"], "Saved");
        vault.save_host(&old).unwrap();
        assert!(vault.drafts(&old).unwrap().is_empty());
        if authority == Authority::Tasks {
            assert!(vault.task_pending(&old).unwrap().is_none());
        } else {
            assert!(vault.workspace(&old).unwrap().pinned.is_empty());
        }
    }
}

#[test]
fn task_hosts_and_stale_or_inaccessible_records_cannot_revoke() {
    let store = Store::default();
    let mut vault = store.vault();
    let task = host(Authority::Tasks);
    vault.save_host(&task).unwrap();
    assert!(!can_revoke(&task));
    assert_eq!(
        remove(&mut vault, &task, Removal::Revoke, offline),
        Err(Failure::Access)
    );
    let old = host(Authority::Desktop);
    let mut changed = old.clone();
    changed.expires_at_ms = Some(i64::MAX);
    vault.save_host(&changed).unwrap();
    for action in [Removal::Forget, Removal::Revoke] {
        assert_eq!(
            remove(&mut vault, &old, action, offline),
            Err(Failure::Access)
        );
        store.locked.store(true, Ordering::SeqCst);
        assert_eq!(
            remove(&mut vault, &changed, action, offline),
            Err(Failure::Storage)
        );
        store.locked.store(false, Ordering::SeqCst);
        assert_eq!(vault.hosts().unwrap(), vec![task.clone(), changed.clone()]);
    }
}

#[test]
fn revoke_removes_the_desktop_only_after_confirmation_and_a_fresh_vault_read() {
    let store = Store::default();
    let desktop = host(Authority::Desktop);
    let mut vault = store.vault();
    vault.save_host(&desktop).unwrap();
    assert!(can_revoke(&desktop));
    for (response, error) in [
        (Response::Unconfirmed, Failure::Unavailable),
        (Response::Lost, Failure::Unavailable),
        (Response::Rejected, Failure::Access),
        (Response::Locked, Failure::Storage),
    ] {
        assert_eq!(revoke(&store, &desktop, response), Err(error));
        store.locked.store(false, Ordering::SeqCst);
        assert_eq!(vault.hosts().unwrap(), vec![desktop.clone()]);
    }
    revoke(&store, &desktop, Response::Confirmed).unwrap();
    assert!(vault.hosts().unwrap().is_empty());
    assert_eq!(
        remove(&mut vault, &desktop, Removal::Revoke, offline),
        Err(Failure::Access)
    );
}

#[test]
fn replacement_during_disconnect_keeps_the_new_credentials_and_drafts() {
    let store = Store::default();
    let desktop = host(Authority::Desktop);
    let mut vault = store.vault();
    vault.save_host(&desktop).unwrap();
    let mut replacement = desktop.clone();
    replacement.token = "new-fixture".into();
    assert_eq!(
        revoke(
            &store,
            &desktop,
            Response::Replace(Box::new(replacement.clone()))
        ),
        Err(Failure::Access)
    );
    assert_eq!(vault.drafts(&replacement).unwrap()["new"], "Preserve");
    assert_eq!(
        remove(&mut vault, &desktop, Removal::Forget, offline),
        Err(Failure::Access)
    );
    assert_eq!(vault.hosts().unwrap(), vec![replacement]);
}

#[test]
fn changing_credentials_while_loading_trust_settings_prevents_dispatch() {
    let store = Store::default();
    let desktop = host(Authority::Desktop);
    let mut vault = store.vault();
    vault.save_host(&desktop).unwrap();
    let mut replacement = desktop.clone();
    replacement.token = "new-fixture".into();
    let calls = Arc::new(AtomicUsize::new(0));
    let result = remove(&mut vault, &desktop, Removal::Revoke, |_| {
        let mut other = store.vault();
        other.remove_host(desktop.id).unwrap();
        other.save_host(&replacement).unwrap();
        Ok(Wire {
            store: store.clone(),
            response: Response::Confirmed,
            calls: calls.clone(),
        })
    });
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(result, Err(Failure::Access));
    assert_eq!(vault.hosts().unwrap(), vec![replacement]);
}

#[test]
fn forget_rechecks_identity_in_the_catalog_used_for_deletion() {
    let store = Store::default();
    let mut vault = store.vault();
    let old = host(Authority::Desktop);
    vault.save_host(&old).unwrap();
    let mut current = old.clone();
    current.token = "replacement".into();
    *store.swap_after_read.lock().unwrap() = Some(current.clone());
    assert_eq!(
        remove(&mut vault, &old, Removal::Forget, offline),
        Err(Failure::Access)
    );
    assert_eq!(vault.drafts(&current).unwrap()["keep"], "Draft");
    assert_eq!(vault.hosts().unwrap(), vec![current]);
}

#[test]
fn saved_reader_choices_show_the_origin_and_task_authority_without_connecting() {
    use bruhs_peel::companion::paired::Paired;
    use peel::{Control, Input, Session};
    let app = Paired::new(|| {
        let mut desktop = host(Authority::Desktop);
        desktop.name = desktop.origin.clone();
        Ok(vec![computer(desktop), computer(host(Authority::Tasks))])
    });
    let mut ui = Session::new(app, 320., 568.);
    assert!(ui.input("computers", Input::Activate));
    let ready = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(ready));
    let Control::List { rows, .. } = &ui.node("hosts").unwrap().control else {
        unreachable!()
    };
    let desktop = &rows.items()[0];
    assert_eq!(desktop.label.as_ref(), "computer.invalid:7411");
    assert_eq!(
        desktop.detail.as_deref(),
        Some("https://computer.invalid:7411")
    );
    assert_eq!(rows.items()[1].leading.as_deref(), Some("Task host"));
    assert!(ui.take_requests().is_empty());
}
