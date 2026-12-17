use super::*;
use bruhs_mobile_client::{
    host::{parse_pairing, Authority, Host},
    ClientResult, Failure, FailureKind,
};
use bruhs_models::Uuid;
use std::{collections::BTreeMap, thread};

const ORIGIN: &str = "https://relay.example";

#[derive(Default)]
struct State {
    entries: BTreeMap<String, Vec<u8>>,
    locked: bool,
    read_only: bool,
}

#[derive(Clone, Default)]
struct Memory(Arc<Mutex<State>>);

impl Memory {
    fn vault(&self) -> Vault<Self> {
        Vault::new(self.clone(), false)
    }
}

impl SecretStore for Memory {
    fn get(&self, key: &str) -> ClientResult<Option<Vec<u8>>> {
        let state = self.0.lock().unwrap();
        if state.locked {
            return Err(Failure::new(FailureKind::Storage, "locked"));
        }
        Ok(state.entries.get(key).cloned())
    }

    fn set(&self, key: &str, value: &[u8]) -> ClientResult<()> {
        let mut state = self.0.lock().unwrap();
        assert!(!state.locked);
        if state.read_only {
            return Err(Failure::new(FailureKind::Storage, "read only"));
        }
        state.entries.insert(key.into(), value.into());
        drop(state);
        Ok(())
    }

    fn remove(&self, key: &str) -> ClientResult<()> {
        let mut state = self.0.lock().unwrap();
        assert!(!state.locked);
        if state.read_only {
            return Err(Failure::new(FailureKind::Storage, "read only"));
        }
        state.entries.remove(key);
        drop(state);
        Ok(())
    }
}

fn prompt() -> Result<Wait, Error> {
    let presenter = thread::current().id();
    Ok(Box::new(move || {
        assert_ne!(thread::current().id(), presenter);
        Ok(Some("s".repeat(64)))
    }))
}

fn enter(profile: &Profile) -> Save {
    let pending = (profile.present)("  https://Relay.example/ ").unwrap();
    thread::spawn(pending).join().unwrap().unwrap().unwrap()
}

#[test]
fn rejects_non_origins_before_presenting_the_secret_sheet() {
    let read = profiles(Memory::default().vault(), || panic!("unexpected prompt"));
    let profile = read().unwrap();
    for bad in [
        "",
        "http://localhost:1234",
        "http://relay.example",
        "https://user:pass@relay.example",
        "https://relay.example/path",
        "https://relay.example/token/..",
        "https://relay.example/?token=private",
        "https://relay.example/#private",
        "https://relay.example\n.invalid",
    ] {
        assert!(matches!((profile.present)(bad), Err(Error::Address)));
    }
}

#[test]
fn cancel_invalid_token_interruption_and_dropped_save_never_write() {
    let memory = Memory::default();
    let read = profiles(memory.vault(), || Ok(Box::new(|| Ok(None))));
    let pending = (read().unwrap().present)(ORIGIN).unwrap();
    assert!(pending().unwrap().is_none());
    let read = profiles(memory.vault(), || Ok(Box::new(|| Ok(Some("short".into())))));
    let pending = (read().unwrap().present)(ORIGIN).unwrap();
    assert!(matches!(pending(), Err(Error::Token)));
    let read = profiles(memory.vault(), || Ok(Box::new(|| Err(Error::Unavailable))));
    let pending = (read().unwrap().present)(ORIGIN).unwrap();
    assert!(matches!(pending(), Err(Error::Unavailable)));
    let read = profiles(memory.vault(), prompt);
    drop(enter(&read().unwrap()));
    assert!(memory.0.lock().unwrap().entries.is_empty());
}

#[test]
fn save_and_clear_preserve_remote_pairings_and_admission() {
    let memory = Memory::default();
    let mut vault = memory.vault();
    let pin = "ab".repeat(32);
    let id = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    let link = format!(
        "https://pc.test/#pair={}&pin={pin}&peer=r1.{id}:12345",
        "x".repeat(43)
    );
    let offer = parse_pairing(&link, false).unwrap();
    let desktop = Host {
        id: Uuid::new_v4(),
        name: "Computer".into(),
        authority: Authority::Desktop,
        origin: offer.origin.clone(),
        token: "device".into(),
        expires_at_ms: None,
        pin: Some(pin),
        addresses: vec![],
        peer: offer.paired_peer(Some("z".repeat(64))).unwrap(),
    };
    vault.save_host(&desktop).unwrap();
    let read = profiles(memory.vault(), prompt);
    let initial = read().unwrap();
    assert!(initial.origin.is_none());
    let save = enter(&initial);
    assert!(vault.relay().unwrap().is_none());
    save().unwrap();
    let saved = read().unwrap();
    assert_eq!(saved.origin.as_deref(), Some(ORIGIN));
    assert!(vault.relay().unwrap() == Some(PrivateRelay::new(ORIGIN, &"s".repeat(64)).unwrap()));
    assert_eq!(vault.hosts().unwrap(), vec![desktop.clone()]);
    (saved.clear)().unwrap();
    assert!(read().unwrap().origin.is_none());
    assert_eq!(vault.hosts().unwrap(), vec![desktop]);
}

#[test]
fn rejected_stale_callbacks_preserve_same_origin_token_rotation() {
    let memory = Memory::default();
    let read = profiles(memory.vault(), prompt);
    let initial = read().unwrap();
    let delayed = enter(&initial);
    enter(&initial)().unwrap();
    assert_eq!(delayed(), Err(Error::Changed));
    let old = read().unwrap();
    let save = enter(&old);
    let replacement = PrivateRelay::new(ORIGIN, &"t".repeat(64)).unwrap();
    memory.vault().save_relay(Some(&replacement)).unwrap();
    assert_eq!(save(), Err(Error::Changed));
    assert_eq!((old.clear)(), Err(Error::Changed));
    assert!(memory.vault().relay().unwrap() == Some(replacement));
}

#[test]
fn locked_reads_and_failed_writes_keep_the_prior_profile() {
    let memory = Memory::default();
    let original = PrivateRelay::new("https://old.example", &"o".repeat(64)).unwrap();
    memory.vault().save_relay(Some(&original)).unwrap();
    let read = profiles(memory.vault(), prompt);
    let old = read().unwrap();
    let save = enter(&old);
    memory.0.lock().unwrap().locked = true;
    assert!(matches!(read(), Err(Error::Storage)));
    assert_eq!(save(), Err(Error::Storage));
    assert_eq!((old.clear)(), Err(Error::Storage));
    memory.0.lock().unwrap().locked = false;
    memory.0.lock().unwrap().read_only = true;
    assert_eq!(enter(&old)(), Err(Error::Storage));
    assert_eq!((old.clear)(), Err(Error::Storage));
    assert!(memory.vault().relay().unwrap() == Some(original));
}
