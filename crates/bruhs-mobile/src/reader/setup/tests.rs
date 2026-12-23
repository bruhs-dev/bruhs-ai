use super::*;
use bruhs_mobile_client::{
    transport::{WireRequest, WireResponse},
    ClientResult, Failure, FailureKind,
};
use bruhs_models::{mobile::*, Uuid};
use bruhs_peel::companion::paired::{Catalog, Paired};
use peel::{Control, Input, Session};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

mod remote;

#[derive(Default)]
struct State {
    expected_peer: Option<String>,
    expected_secret: Option<char>,
    relay_token: Option<String>,
    interrupted: bool,
    items: HashMap<String, Vec<u8>>,
    calls: usize,
    locked: bool,
    refuse_write: bool,
    nil_id: bool,
    revoked: bool,
    expired: bool,
    no_read: bool,
    reject: bool,
    unauthorized: bool,
}

#[derive(Default, Clone)]
struct Local(Arc<Mutex<State>>);

impl SecretStore for Local {
    fn get(&self, key: &str) -> ClientResult<Option<Vec<u8>>> {
        let state = self.0.lock().unwrap();
        if state.locked {
            return Err(Failure::new(FailureKind::Storage, "locked"));
        }
        Ok(state.items.get(key).cloned())
    }
    fn set(&self, key: &str, value: &[u8]) -> ClientResult<()> {
        let mut state = self.0.lock().unwrap();
        if state.refuse_write {
            return Err(Failure::new(FailureKind::Storage, "locked"));
        }
        state.items.insert(key.into(), value.into());
        drop(state);
        Ok(())
    }
    fn remove(&self, key: &str) -> ClientResult<()> {
        self.0.lock().unwrap().items.remove(key);
        Ok(())
    }
}

fn link() -> String {
    format!(
        "https://companion.invalid/#pair={}&pin={}&addr=192.0.2.1",
        "s".repeat(43),
        "ab".repeat(32)
    )
}

impl Transport for Local {
    async fn send(&self, r: WireRequest) -> ClientResult<WireResponse> {
        assert_eq!(r.method.as_str(), "POST");
        assert_eq!(r.url.as_str(), "https://companion.invalid/api/mobile/pair");
        assert!(r.token.is_none());
        let pin = r.pin.unwrap();
        assert_eq!(pin.pin.to_string(), "ab".repeat(32));
        assert_eq!(pin.addresses[0].to_string(), "192.0.2.1");
        let body: MobilePairInput = serde_json::from_slice(&r.body.unwrap()).unwrap();
        assert_eq!(body.name, "Bruhs mobile");
        let mut state = self.0.lock().unwrap();
        assert!(body.secret == state.expected_secret.unwrap_or('s').to_string().repeat(43));
        assert_eq!(
            pin.peer.as_ref().map(ToString::to_string),
            state.expected_peer
        );
        assert!(serde_json::to_value(&pin.peer)
            .unwrap()
            .get("admission")
            .is_none());
        state.calls += 1;
        if state.interrupted {
            return Ok(WireResponse {
                status: 503u16.try_into().unwrap(),
                body: serde_json::to_vec(&serde_json::json!({
                    "error": format!("{} {}", body.secret, state.relay_token.as_deref().unwrap_or_default())
                })).unwrap(),
            });
        }
        if state.unauthorized {
            return Ok(WireResponse {
                status: 401u16.try_into().unwrap(),
                body: serde_json::to_vec(&serde_json::json!({"error":link()})).unwrap(),
            });
        }
        if state.reject {
            return Ok(WireResponse {
                status: 403u16.try_into().unwrap(),
                body: link().into_bytes(),
            });
        }
        let response = MobilePairResult {
            token: "fixture-credential".into(),
            relay_token: state.relay_token.clone(),
            device: MobileDevice {
                id: Uuid::from_u128(if state.nil_id { 0 } else { 1 }),
                name: body.name,
                revoked: state.revoked,
                last_seen_ms: None,
                expires_at_ms: if state.expired { 0 } else { i64::MAX },
                scopes: if state.no_read {
                    Default::default()
                } else {
                    [MobileScope::Read].into()
                },
            },
            next_sequence: 1,
        };
        Ok(WireResponse {
            status: 200u16.try_into().unwrap(),
            body: serde_json::to_vec(&response).unwrap(),
        })
    }
}

fn model(local: &Local, value: String) -> Paired {
    let server = local.clone();
    let pair = move |value: &str| {
        let server = server.clone();
        review(value, move |pairing| {
            let mut vault = Vault::new(server.clone(), DEVELOPMENT);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let host = runtime.block_on(save(&server, &mut vault, pairing))?;
            Ok(Computer::new(host.name, || {
                Ok(Catalog::new(
                    vec![],
                    Default::default(),
                    |_, _| unreachable!(),
                ))
            }))
        })
    };
    let manual = pair.clone();
    Paired::new(|| panic!("unexpected catalog read"))
        .with_pairing(move |_| {
            let manual = manual.clone();
            let value = value.clone();
            Ok(Box::new(move || manual(&value).map(Some)))
        })
        .with_pairing_links(pair)
}

fn session(local: &Local, value: String) -> Session<Paired> {
    Session::new(model(local, value), 390., 844.)
}

fn incoming() -> String {
    format!("bruhs://pair?url=https%3A%2F%2Fcompanion.invalid%2F%23pair%3D{}%26pin%3D{}%26addr%3D192.0.2.1",
        "s".repeat(43), "ab".repeat(32))
}

#[test]
fn incoming_pairing_replaces_stale_restore_and_requires_foreground_confirmation_once() {
    use bruhs_peel::companion::paired::Launch;
    let local = Local::default();
    let app = model(&local, link()).with_restore(|| {
        Ok(Launch::Resume(Computer::new("Old".into(), || {
            panic!("stale restore connected")
        })))
    });
    let mut ui = Session::new(app, 390., 844.);
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(ui.open_url(&incoming()), "missing URL pairing review");
    assert!(!ui.complete(stale));
    assert!(details(&ui, "pair-origin").contains("https://companion.invalid"));
    assert!(!details(&ui, "pair-origin").contains("192.0.2.1"));
    let _ = ui.input("pair", Input::Activate);
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    assert!(!ui.open_url(&incoming()));
    assert!(ui.input("pair", Input::Activate));
    assert!(!ui.input("pair", Input::Activate));
    assert!(!ui.open_url(&incoming()));
    assert_eq!(local.0.lock().unwrap().calls, 0);
    finish(&mut ui);
    assert!(ui.node("pair-saved").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(local.0.lock().unwrap().calls, 1);
    assert_eq!(Vault::new(local, DEVELOPMENT).hosts().unwrap().len(), 1);
    assert!(ui.input("back", Input::Activate));
    assert!(ui.node("scan").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn incoming_pairing_ignores_other_routes_and_redacts_invalid_or_rejected_links() {
    let local = Local::default();
    let mut ui = session(&local, link());
    for unknown in [
        link(),
        "bruhs://new?prompt=hi".into(),
        "bruhs://pairing?url=other".into(),
        "bruhs://thread/1".into(),
    ] {
        assert!(!ui.open_url(&unknown));
        assert!(ui.node("scan").is_some());
    }
    for bad in [
        format!("{}&url=duplicate", incoming()),
        format!("{}#extra", incoming()),
        incoming().replace("https%3A", "http%3A"),
        incoming().replace("companion.invalid", "user%40companion.invalid"),
    ] {
        assert!(ui.open_url(&bad));
        assert!(details(&ui, "reason").contains("one-use"));
        assert!(ui.node("pair").is_none());
        assert!(ui.input("back", Input::Activate));
    }
    assert_eq!(local.0.lock().unwrap().calls, 0);
    local.0.lock().unwrap().reject = true;
    assert!(ui.open_url(&incoming()));
    assert!(ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert!(details(&ui, "reason").contains("rejected"));
    assert!(ui.node("pair").is_none());
    assert!(ui.take_requests().is_empty());
    assert_eq!(local.0.lock().unwrap().calls, 1);
}

fn finish(ui: &mut Session<Paired>) {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
}

fn details(ui: &Session<Paired>, key: &str) -> String {
    let Control::Document { text, .. } = &ui.node(key).unwrap().control else {
        panic!("missing document")
    };
    assert!(text.starts_at_top());
    let value = text.text();
    assert!(!value.contains(&"s".repeat(43)) && !value.contains("fixture-credential"));
    value
}

#[test]
fn pairing_requires_review_then_saves_the_pinned_host_once() {
    let local = Local::default();
    let mut ui = session(&local, link());
    assert!(ui.input("scan", Input::Activate));
    finish(&mut ui);
    let message = details(&ui, "pair-origin");
    assert!(
        message.contains("https://companion.invalid") && message.contains("only this computer")
    );
    assert!(!message.contains("192.0.2.1") && !message.contains("#pair"));
    assert!(ui.input("back", Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("paste", Input::Activate));
    finish(&mut ui);
    assert_eq!(local.0.lock().unwrap().calls, 0);
    assert!(ui.input("pair", Input::Activate));
    assert!(!ui.input("pair", Input::Activate));
    assert!(!ui.input("back", Input::Activate));
    finish(&mut ui);
    let vault = Vault::new(local.clone(), DEVELOPMENT);
    let hosts = vault.hosts().unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].token, "fixture-credential");
    assert_eq!(hosts[0].pin, Some("ab".repeat(32)));
    assert_eq!(hosts[0].addresses[0].to_string(), "192.0.2.1");
    finish(&mut ui);
    assert!(ui.node("directory").is_some());
    assert_eq!(local.0.lock().unwrap().calls, 1);
}

#[test]
fn pairing_invalid_link_and_server_echo_never_reach_the_view() {
    let local = Local::default();
    let mut ui = session(&local, format!("{}&extra=invalid", link()));
    ui.input("paste", Input::Activate);
    finish(&mut ui);
    assert!(details(&ui, "reason").contains("one-use"));
    assert!(ui.node("pair").is_none());
    assert_eq!(local.0.lock().unwrap().calls, 0);
    local.0.lock().unwrap().reject = true;
    let mut ui = session(&local, link());
    ui.input("paste", Input::Activate);
    finish(&mut ui);
    ui.input("pair", Input::Activate);
    finish(&mut ui);
    assert!(details(&ui, "reason").contains("rejected"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn pairing_unavailable_storage_and_invalid_grants_do_not_replay_or_save() {
    for (case, expected) in [
        ("locked", "Unlock"),
        ("refuse_write", "Remove this device"),
        ("expired", "interrupted"),
        ("revoked", "interrupted"),
        ("no_read", "interrupted"),
    ] {
        let local = Local::default();
        *local.0.lock().unwrap() = State {
            locked: case == "locked",
            refuse_write: case == "refuse_write",
            expired: case == "expired",
            revoked: case == "revoked",
            no_read: case == "no_read",
            ..Default::default()
        };
        let mut ui = session(&local, link());
        ui.input("scan", Input::Activate);
        finish(&mut ui);
        ui.input("pair", Input::Activate);
        finish(&mut ui);
        assert!(details(&ui, "reason").contains(expected), "{case}");
        assert!(ui.node("pair").is_none());
        ui.input("back", Input::Activate);
        assert!(ui.take_requests().is_empty());
        let state = local.0.lock().unwrap();
        assert!(state.items.is_empty());
        assert_eq!(state.calls, usize::from(!state.locked));
    }
}

#[test]
fn nil_device_pairing_cannot_save_an_unremovable_host() {
    let local = Local::default();
    local.0.lock().unwrap().nil_id = true;
    let mut ui = session(&local, link());
    assert!(ui.input("scan", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert!(
        local.0.lock().unwrap().items.is_empty(),
        "saved a pairing with no removable device identity"
    );
    assert!(details(&ui, "reason").contains("interrupted"));
    assert!(ui.node("pair").is_none());
    assert!(ui.take_requests().is_empty());
    assert_eq!(local.0.lock().unwrap().calls, 1);
}

#[test]
fn pairing_launch_only_resumes_the_vault_selection() {
    use crate::service::launch;
    use bruhs_mobile_client::host::Authority;
    use bruhs_peel::companion::paired::Launch;
    let local = Local::default();
    let mut vault = Vault::new(local.clone(), DEVELOPMENT);
    assert!(matches!(launch(&vault), Ok(Launch::Setup)));
    let first = Host {
        id: Uuid::from_u128(1),
        name: "First".into(),
        origin: "https://first.invalid".into(),
        authority: Authority::Desktop,
        token: "fixture-1".into(),
        expires_at_ms: None,
        pin: None,
        addresses: vec![],
        peer: None,
    };
    vault.save_host(&first).unwrap();
    assert!(matches!(launch(&vault), Ok(Launch::Resume(_))));
    let second = Host {
        id: Uuid::from_u128(2),
        name: "Second".into(),
        origin: "https://second.invalid".into(),
        token: "fixture-2".into(),
        ..first.clone()
    };
    vault.save_host(&second).unwrap();
    assert!(matches!(launch(&vault),Ok(Launch::Choose(hosts)) if hosts.len()==2));
    vault.remember_host(&second).unwrap();
    assert!(matches!(launch(&vault), Ok(Launch::Resume(_))));
    let tasks = Host {
        id: Uuid::from_u128(3),
        authority: Authority::Tasks,
        name: "Tasks".into(),
        ..second
    };
    vault.save_host(&tasks).unwrap();
    vault.remember_host(&tasks).unwrap();
    #[cfg(feature = "peel-actions")]
    assert!(matches!(launch(&vault), Ok(Launch::Resume(_))));
    #[cfg(not(feature = "peel-actions"))]
    assert!(matches!(launch(&vault),Ok(Launch::Choose(hosts)) if hosts.len()==2));
    local.0.lock().unwrap().locked = true;
    assert!(matches!(
        launch(&vault),
        Err(bruhs_peel::companion::paired::Failure::Storage)
    ));
}

#[cfg(feature = "peel-actions")]
#[test]
fn task_input_requires_a_safe_origin_and_valid_token_before_review() {
    for (address, token) in [
        ("https://demo.invalid/path", "fixture"),
        ("https://demo.invalid/#token", "fixture"),
        ("https://user:pass@demo.invalid", "fixture"),
        ("http://demo.invalid", "fixture"),
        ("https://demo.invalid", "line\nbreak"),
        ("https://demo.invalid", ""),
    ] {
        let result = task_offer(address, token.into(), |_, _| panic!("unexpected request"));
        assert!(matches!(result, Err(Issue::TaskAddress)));
    }
}

#[cfg(feature = "peel-actions")]
#[test]
fn task_host_sheet_requires_current_foreground_review_before_contact() {
    let local = Local::default();
    let attempts = local.clone();
    let app = model(&local, link()).with_task_host(move |address| {
        let address = address.to_owned();
        let state = attempts.clone();
        Ok(Box::new(move || {
            task_offer(
                &address,
                "fixture-credential".into(),
                move |origin, token| {
                    assert_eq!(origin, "https://tasks.invalid");
                    assert_eq!(token, "fixture-credential");
                    state.0.lock().unwrap().calls += 1;
                    Err(Issue::TaskAccess)
                },
            )
            .map(Some)
        }))
    });
    let mut ui = Session::new(app, 320., 568.);
    let review = |ui: &mut Session<Paired>| {
        assert!(ui.input("advanced", Input::Activate));
        assert!(ui.input("task-host", Input::Activate));
        assert!(!ui.input("task-enter-token", Input::Activate));
        assert!(ui.input("task-address", Input::Edit("https://TASKS.invalid/".into())));
        assert!(ui.input("task-enter-token", Input::Activate));
        finish(ui);
        let visible = details(ui, "pair-origin");
        assert!(visible.contains("https://tasks.invalid"));
        assert!(!visible.contains("fixture-credential"));
        let Control::Button { action, .. } = &ui.node("pair").unwrap().control else {
            panic!("missing confirm")
        };
        action.clone()
    };
    let old = review(&mut ui);
    assert!(ui.input("back", Input::Activate));
    let current = review(&mut ui);
    ui.dispatch(old);
    ui.set_active(false);
    ui.dispatch(current);
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    assert_eq!(local.0.lock().unwrap().calls, 0);
    assert!(ui.input("pair", Input::Activate));
    assert!(!ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert_eq!(local.0.lock().unwrap().calls, 1);
    assert!(details(&ui, "reason").contains("load tasks"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn cancelled_scan_cannot_confirm_a_new_pasted_pairing() {
    use bruhs_peel::companion::paired::Source;
    let app = Paired::new(|| panic!("unexpected catalog read")).with_pairing(|source| {
        let value = match source {
            Source::Scan => link(),
            Source::Paste => link().replace("companion.invalid", "second.invalid"),
        };
        Ok(Box::new(move || {
            review(&value, |pairing| {
                assert_eq!(pairing.origin, "https://second.invalid");
                Err(Issue::Rejected)
            })
            .map(Some)
        }))
    });
    let mut ui = Session::new(app, 390., 844.);
    assert!(ui.input("scan", Input::Activate));
    finish(&mut ui);
    assert!(details(&ui, "pair-origin").contains("https://companion.invalid"));
    let Control::Button { action, .. } = &ui.node("pair").unwrap().control else {
        panic!("missing confirm")
    };
    let stale = action.clone();
    assert!(ui.input("back", Input::Activate));
    assert!(ui.input("paste", Input::Activate));
    finish(&mut ui);
    assert!(details(&ui, "pair-origin").contains("https://second.invalid"));
    ui.dispatch(stale);
    assert!(
        ui.take_requests().is_empty(),
        "cancelled scan authorized another computer"
    );
    assert!(ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert!(details(&ui, "reason").contains("rejected"));
}

#[test]
fn saved_desktop_reconnect_requires_the_current_vault_selection() {
    use crate::service::validate_selection;
    use bruhs_mobile_client::host::Authority;
    use bruhs_peel::companion::paired::Failure as Denied;
    let local = Local::default();
    let mut vault = Vault::new(local.clone(), DEVELOPMENT);
    let first = Host {
        id: Uuid::from_u128(1),
        name: "Laptop".into(),
        origin: "https://first.invalid".into(),
        authority: Authority::Desktop,
        token: "fixture-1".into(),
        expires_at_ms: None,
        pin: None,
        addresses: vec![],
        peer: None,
    };
    let second = Host {
        id: Uuid::from_u128(2),
        origin: "https://another.invalid".into(),
        token: "fixture-2".into(),
        ..first.clone()
    };
    assert_eq!(validate_selection(&vault, &first), Err(Denied::Access));
    vault.save_host(&first).unwrap();
    assert_eq!(validate_selection(&vault, &first), Ok(()));
    vault.save_host(&second).unwrap();
    vault.remember_host(&second).unwrap();
    assert_eq!(validate_selection(&vault, &first), Err(Denied::Access));
    vault.remember_host(&first).unwrap();
    assert_eq!(validate_selection(&vault, &first), Ok(()));
    for stale in [
        Host {
            origin: second.origin.clone(),
            ..first.clone()
        },
        Host {
            token: "replaced".into(),
            ..first.clone()
        },
        Host {
            authority: Authority::Tasks,
            ..first.clone()
        },
        Host {
            expires_at_ms: Some(1),
            ..first.clone()
        },
        Host {
            expires_at_ms: Some(i64::MAX),
            ..first.clone()
        },
        Host {
            pin: Some("11".repeat(32)),
            ..first.clone()
        },
    ] {
        assert_eq!(validate_selection(&vault, &stale), Err(Denied::Access));
    }
    local.0.lock().unwrap().locked = true;
    assert_eq!(validate_selection(&vault, &first), Err(Denied::Storage));
}

#[test]
fn thread_link_write_preserves_an_edit_made_during_review_and_rejects_a_host_switch() {
    use crate::service::save_link;
    use bruhs_mobile_client::host::Authority;
    use bruhs_peel::companion::paired::Failure as Denied;
    let mut vault = Vault::new(Local::default(), DEVELOPMENT);
    let first = Host {
        id: Uuid::from_u128(1),
        name: "Laptop".into(),
        origin: "https://one.invalid".into(),
        authority: Authority::Desktop,
        token: "synthetic".into(),
        expires_at_ms: None,
        pin: None,
        addresses: vec![],
        peer: None,
    };
    let second = Host {
        id: Uuid::from_u128(2),
        origin: "https://two.invalid".into(),
        ..first.clone()
    };
    vault.save_host(&first).unwrap();
    vault.save_host(&second).unwrap();
    vault.remember_host(&first).unwrap();
    let mut drafts = vault.drafts(&first).unwrap();
    drafts.insert("target".into(), "newer".into());
    drafts.insert("other".into(), "unchanged".into());
    vault.save_drafts(&first, &drafts).unwrap();
    assert_eq!(
        save_link(&mut vault, &first, "target", "old", "old\nAdded"),
        Err(Denied::Storage)
    );
    assert_eq!(vault.drafts(&first).unwrap(), drafts);
    vault.remember_host(&second).unwrap();
    assert_eq!(
        save_link(&mut vault, &first, "target", "newer", "newer\nAdded"),
        Err(Denied::Access)
    );
    assert_eq!(vault.drafts(&first).unwrap(), drafts);
    assert!(vault.drafts(&second).unwrap().is_empty());
    vault.remember_host(&first).unwrap();
    save_link(&mut vault, &first, "target", "newer", "newer\nAdded").unwrap();
    drafts.insert("target".into(), "newer\nAdded".into());
    assert_eq!(vault.drafts(&first).unwrap(), drafts);
}

#[test]
fn pairing_unauthorized_offer_shows_conditional_recovery_without_replay() {
    let local = Local::default();
    let mut ui = session(&local, link());
    local.0.lock().unwrap().unauthorized = true;
    assert!(ui.open_url(&incoming()));
    assert!(ui.input("pair", Input::Activate));
    finish(&mut ui);
    let reason = details(&ui, "reason");
    assert!(
        reason.contains("may have expired") && reason.contains("new link"),
        "missing conditional expiry guidance"
    );
    assert!(ui.node("pair").is_none());
    ui.set_active(false);
    ui.set_active(true);
    assert!(ui.input("back", Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert_eq!(local.0.lock().unwrap().calls, 1);
    assert!(Vault::new(local.clone(), DEVELOPMENT)
        .hosts()
        .unwrap()
        .is_empty());
    local.0.lock().unwrap().unauthorized = false;
    assert!(ui.open_url(&incoming().replace(&"s".repeat(43), &"t".repeat(43))));
    assert_eq!(local.0.lock().unwrap().calls, 1);
    local.0.lock().unwrap().expected_secret = Some('t');
    assert!(ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("pair-saved").is_some());
    assert_eq!(local.0.lock().unwrap().calls, 2);
    assert_eq!(Vault::new(local, DEVELOPMENT).hosts().unwrap().len(), 1);
}
