use bruhs_mobile_client::{
    host::{Authority, Host},
    vault::*,
    ClientResult, Failure, FailureKind,
};
use bruhs_models::{mobile::*, Uuid};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

#[derive(Default, Clone)]
struct Memory {
    items: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    fail: Arc<AtomicBool>,
    fail_remove: Arc<AtomicBool>,
}
impl SecretStore for Memory {
    fn get(&self, key: &str) -> ClientResult<Option<Vec<u8>>> {
        Ok(self
            .items
            .lock()
            .expect("test store lock")
            .get(key)
            .cloned())
    }
    fn set(&self, key: &str, bytes: &[u8]) -> ClientResult<()> {
        if self.fail.swap(false, Ordering::SeqCst) {
            return Err(Failure::new(FailureKind::Storage, "device locked"));
        }
        self.items
            .lock()
            .expect("test store lock")
            .insert(key.into(), bytes.into());
        Ok(())
    }
    fn remove(&self, key: &str) -> ClientResult<()> {
        if self.fail_remove.swap(false, Ordering::SeqCst) {
            return Err(Failure::new(FailureKind::Storage, "device locked"));
        }
        self.items.lock().expect("test store lock").remove(key);
        Ok(())
    }
}
fn host(authority: Authority) -> Host {
    Host {
        authority,
        id: Uuid::new_v4(),
        origin: "https://pc.test".into(),
        name: "Computer".into(),
        token: "device".into(),
        expires_at_ms: None,
        pin: None,
        addresses: Vec::new(),
        peer: None,
    }
}
#[test]
fn reservation_and_drafts_survive_restart_and_failed_replacements() {
    let store = Memory::default();
    let mut vault = Vault::new(store.clone(), false);
    let desktop = host(Authority::Desktop);
    let tasks = host(Authority::Tasks);
    vault.save_host(&desktop).unwrap();
    vault.save_host(&tasks).unwrap();
    let cmd = MobileCommand {
        id: Uuid::new_v4(),
        sequence: 5,
        action: MobileAction::Prompt {
            thread_id: "thread".into(),
            text: "🍎".repeat(3000),
        },
    };
    let drafts = Drafts::from([("thread".into(), "unsent changes".into())]);
    vault.save_drafts(&desktop, &drafts).unwrap();
    vault.save_pending(&desktop, Some(&cmd)).unwrap();
    store.fail.store(true, Ordering::SeqCst);
    let mut next = cmd.clone();
    next.sequence += 1;
    assert!(vault.save_pending(&desktop, Some(&next)).is_err());
    let mut vault = Vault::new(store.clone(), false);
    assert_eq!(vault.pending(&desktop).unwrap(), Some(cmd.clone()));
    assert_eq!(vault.drafts(&desktop).unwrap(), drafts);
    next.action = MobileAction::Prompt {
        thread_id: "thread".into(),
        text: "x".repeat(REQUEST_BYTES),
    };
    assert!(vault.save_pending(&desktop, Some(&next)).is_err());
    assert_eq!(vault.pending(&desktop).unwrap(), Some(cmd));
    let marker = UncertainTask {
        id: Uuid::new_v4(),
        description: "proposal".into(),
        at: 1,
    };
    vault.save_task_pending(&tasks, Some(&marker)).unwrap();
    assert!(vault.save_task_pending(&desktop, Some(&marker)).is_err());
    assert!(vault.pending(&tasks).is_err());
    assert!(vault.drafts(&tasks).unwrap().is_empty());
    assert!(vault
        .save_host(&Host {
            token: "different".into(),
            ..desktop.clone()
        })
        .is_err());
    vault.remove_host(desktop.id).unwrap();
    assert_eq!(vault.hosts().unwrap(), vec![tasks.clone()]);
    assert!(vault.pending(&desktop).is_err());
    assert_eq!(vault.task_pending(&tasks).unwrap(), Some(marker));
    assert!(store
        .items
        .lock()
        .unwrap()
        .keys()
        .all(|k| !k.contains(&desktop.id.to_string())));
}
#[test]
fn damaged_secure_record_cannot_be_used() {
    let store = Memory::default();
    let mut vault = Vault::new(store.clone(), false);
    let desktop = host(Authority::Desktop);
    vault.save_host(&desktop).unwrap();
    store
        .set(&format!("bruhs.rust.pending.{}", desktop.id), b"incomplete")
        .unwrap();
    assert_eq!(
        vault.pending(&desktop).unwrap_err().kind,
        FailureKind::Storage
    );
}

#[test]
fn interrupted_forget_invalidates_authority_before_removing_private_records() {
    let store = Memory::default();
    let desktop = host(Authority::Desktop);
    let mut vault = Vault::new(store.clone(), false);
    vault.save_host(&desktop).unwrap();
    vault
        .save_drafts(
            &desktop,
            &Drafts::from([("thread".into(), "private".into())]),
        )
        .unwrap();
    store.fail_remove.store(true, Ordering::SeqCst);
    assert!(vault.remove_host(desktop.id).is_err());
    let mut reopened = Vault::new(store.clone(), false);
    assert!(reopened.hosts().unwrap().is_empty());
    assert!(reopened.drafts(&desktop).is_err());
    reopened.cleanup_removed().unwrap();
    assert_eq!(store.items.lock().expect("test store lock").len(), 1);
    reopened.save_host(&desktop).unwrap();
    assert!(reopened.drafts(&desktop).unwrap().is_empty());
}

#[test]
fn startup_restores_the_chosen_host_and_migrates_old_catalogs() {
    let store = Memory::default();
    let desktop = host(Authority::Desktop);
    let tasks = host(Authority::Tasks);
    store
        .set(
            "bruhs.rust.hosts",
            &serde_json::to_vec(&vec![desktop.clone()]).unwrap(),
        )
        .unwrap();
    let mut vault = Vault::new(store.clone(), false);
    assert_eq!(vault.launch_hosts().unwrap().1, Some(desktop.id));
    vault.save_host(&tasks).unwrap();
    assert_eq!(vault.launch_hosts().unwrap().1, None);
    vault.remember_host(&tasks).unwrap();
    let mut reopened = Vault::new(store, false);
    assert_eq!(reopened.launch_hosts().unwrap().1, Some(tasks.id));
    reopened.remove_host(tasks.id).unwrap();
    assert_eq!(reopened.launch_hosts().unwrap().1, Some(desktop.id));
    reopened.remove_host(desktop.id).unwrap();
    assert_eq!(reopened.launch_hosts().unwrap(), (vec![], None));
}

#[test]
fn workspace_survives_restart_isolates_pairings_and_is_erased_on_forget() {
    let store = Memory::default();
    let mut vault = Vault::new(store.clone(), false);
    let first = host(Authority::Desktop);
    let other = host(Authority::Desktop);
    vault.save_host(&first).unwrap();
    vault.save_host(&other).unwrap();
    let workspace = ThreadWorkspace {
        default_model: Some(bruhs_models::runtime_models::ModelChoice {
            id: "gpt-5.4".into(),
            label: "GPT-5.4".into(),
            provider: bruhs_models::agent::AgentProvider::Codex,
        }),
        saved_prompts: vec!["Review my changes".into()],
        pinned: ["a".to_owned()].into(),
        outbox: vec![QueuedPrompt {
            id: Uuid::new_v4(),
            thread_id: "a".into(),
            text: "Reply after reconnect".into(),
            issue: None,
        }],
    };
    vault.save_workspace(&first, &workspace).unwrap();
    let mut vault = Vault::new(store.clone(), false);
    assert_eq!(vault.workspace(&first).unwrap(), workspace);
    assert_eq!(vault.workspace(&other).unwrap(), ThreadWorkspace::default());
    store.fail.store(true, Ordering::SeqCst);
    assert!(vault
        .save_workspace(&first, &ThreadWorkspace::default())
        .is_err());
    assert_eq!(vault.workspace(&first).unwrap(), workspace);
    vault.remove_host(first.id).unwrap();
    vault.save_host(&first).unwrap();
    assert_eq!(vault.workspace(&first).unwrap(), ThreadWorkspace::default());
}

#[test]
fn mobile_appearance_defaults_to_system_and_survives_relaunch() {
    let store = Memory::default();
    let mut vault = Vault::new(store.clone(), false);
    assert_eq!(vault.appearance().unwrap(), Appearance::System);
    vault.save_appearance(Appearance::Dark).unwrap();
    assert_eq!(
        Vault::new(store, false).appearance().unwrap(),
        Appearance::Dark
    );
}

#[test]
fn remote_sync_private_relay_is_independent_of_desktop_grants() {
    let memory = Memory::default();
    let mut vault = Vault::new(memory.clone(), false);
    let key = "s".repeat(64);
    assert!(vault.relay().unwrap().is_none());
    for bad in [
        "http://relay.example",
        "https://user:pass@relay.example/",
        "https://relay.example/path",
        "https://relay.example/?q=secret",
    ] {
        assert!(PrivateRelay::new(bad, &key).is_err());
    }
    assert!(PrivateRelay::new("https://relay.example", "short").is_err());
    let profile = PrivateRelay::new("https://relay.example", &key).unwrap();
    vault.save_relay(Some(&profile)).unwrap();
    memory.fail.store(true, Ordering::SeqCst);
    let next = PrivateRelay::new("https://elsewhere.example", &key).unwrap();
    assert!(vault.save_relay(Some(&next)).is_err());
    let mut reopened = Vault::new(memory, false);
    assert_eq!(
        reopened.relay().unwrap().unwrap().origin(),
        "https://relay.example"
    );
    assert!(reopened.hosts().unwrap().is_empty());
    reopened.save_relay(None).unwrap();
    assert!(reopened.relay().unwrap().is_none());
}

#[test]
fn remote_sync_relay_admission_follows_one_pinned_host() {
    let store = Memory::default();
    let mut vault = Vault::new(store.clone(), false);
    let mut desktop = host(Authority::Desktop);
    let id = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    let pin = "ab".repeat(32);
    let link = format!(
        "https://pc.test/#pair={}&pin={pin}&peer=r1.{id}:12345",
        "s".repeat(43)
    );
    let offer = bruhs_mobile_client::host::parse_pairing(&link, false).unwrap();
    let token = "x".repeat(64);
    assert!(offer.paired_peer(None).is_err());
    desktop.peer = offer.paired_peer(Some(token.clone())).unwrap();
    desktop.pin = Some(pin);
    vault.save_host(&desktop).unwrap();
    let mut reopened = Vault::new(store.clone(), false);
    assert_eq!(reopened.hosts().unwrap(), vec![desktop.clone()]);
    assert!(reopened.relay().unwrap().is_none());
    assert!(!format!("{:?}", desktop.pinned()).contains(&token));
    reopened.remove_host(desktop.id).unwrap();
    assert!(store
        .items
        .lock()
        .unwrap()
        .values()
        .all(|bytes| !String::from_utf8_lossy(bytes).contains(&token)));
}
