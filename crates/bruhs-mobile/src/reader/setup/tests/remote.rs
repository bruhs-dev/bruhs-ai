use super::*;
use bruhs_mobile_client::vault::PrivateRelay;

const ID: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

fn peer(remote: bool) -> String {
    let prefix = if remote { "r1." } else { "" };
    format!("{prefix}{ID}:12345")
}

fn incoming_remote() -> String {
    format!("{}%26peer%3Dr1.{ID}%3A12345", incoming())
}

fn assert_private(ui: &Session<Paired>) {
    let check = |value: &str| {
        for private in [
            ID,
            "192.0.2.1",
            "fixture-credential",
            "#pair=",
            &"ab".repeat(32),
            &"s".repeat(43),
            &"t".repeat(43),
            &"z".repeat(64),
            &"p".repeat(64),
        ] {
            assert!(
                !value.contains(private),
                "pairing details escaped into the UI"
            );
        }
    };
    for node in ui.nodes() {
        check(node.control.name());
        match &node.control {
            Control::Document { text, .. } => check(&text.text()),
            Control::Editor { value, .. } | Control::Field { value, .. } => check(value),
            _ => {}
        }
    }
}

#[test]
fn scan_sends_a_pinned_lan_request_and_saves_admission_only_for_remote() {
    for remote in [false, true] {
        let local = Local::default();
        let offer = format!("{}&peer={}", link(), peer(remote));
        let admission = remote.then(|| "z".repeat(64));
        *local.0.lock().unwrap() = State {
            expected_peer: Some(peer(remote)),
            relay_token: admission.clone(),
            ..Default::default()
        };
        let profile = PrivateRelay::new("https://relay.invalid", &"p".repeat(64)).unwrap();
        let mut vault = Vault::new(local.clone(), DEVELOPMENT);
        vault.save_relay(Some(&profile)).unwrap();
        let mut ui = session(&local, offer);
        assert!(ui.input("scan", Input::Activate));
        finish(&mut ui);
        let details = details(&ui, "pair-origin");
        assert!(
            details.contains("https://companion.invalid") && details.contains("only this computer")
        );
        assert_eq!(details.contains("same Wi-Fi"), remote);
        assert_eq!(details.contains("relay.bruhs.ai"), remote);
        assert_eq!(details.contains("private QUIC"), !remote);
        assert_private(&ui);
        assert_eq!(local.0.lock().unwrap().calls, 0);
        assert!(vault.hosts().unwrap().is_empty());
        assert!(ui.input("pair", Input::Activate));
        assert!(!ui.open_url(&incoming_remote()));
        assert_private(&ui);
        finish(&mut ui);
        let reopened = Vault::new(local.clone(), DEVELOPMENT);
        let hosts = reopened.hosts().unwrap();
        assert_eq!(hosts.len(), 1);
        let host = &hosts[0];
        let pinned = host.pinned().unwrap();
        assert_eq!(pinned.pin.to_string(), "ab".repeat(32));
        assert_eq!(pinned.addresses[0].to_string(), "192.0.2.1");
        let route = pinned.peer.unwrap();
        assert_eq!(route.to_string(), peer(remote));
        let saved = serde_json::to_value(&route).unwrap();
        assert!(saved.get("admission").and_then(|v| v.as_str()) == admission.as_deref());
        assert!(host.token == "fixture-credential");
        assert!(reopened.relay().unwrap() == Some(profile));
        assert!(local
            .0
            .lock()
            .unwrap()
            .items
            .values()
            .all(|entry| !String::from_utf8_lossy(entry).contains(&"s".repeat(43))));
        finish(&mut ui);
        assert!(ui.node("directory").is_some());
        assert_private(&ui);
        assert_eq!(local.0.lock().unwrap().calls, 1);
    }
}

#[test]
fn invalid_route_or_embedded_admission_never_reaches_review() {
    let local = Local::default();
    for invalid in [
        format!("{}&peer=r1.{ID}:0", link()),
        format!("{}&peer={}&peer={}", link(), peer(false), peer(true)),
        format!(
            "{}&peer={}&admission={}",
            link(),
            peer(true),
            "z".repeat(64)
        ),
        format!(
            "https://companion.invalid/#pair={}&peer={}",
            "s".repeat(43),
            peer(true)
        ),
    ] {
        let mut ui = session(&local, invalid);
        assert!(ui.input("paste", Input::Activate));
        finish(&mut ui);
        assert!(details(&ui, "reason").contains("one-use"));
        assert_private(&ui);
        assert!(ui.node("pair").is_none());
        assert!(ui.take_requests().is_empty());
    }
    assert_eq!(local.0.lock().unwrap().calls, 0);
}

#[test]
fn mismatched_admission_and_storage_failure_never_save_or_replay() {
    for (route, relay_token, refuse_write) in [
        (Some(peer(true)), None, false),
        (Some(peer(true)), Some("z".repeat(31)), false),
        (Some(peer(false)), Some("z".repeat(64)), false),
        (None, Some("z".repeat(64)), false),
        (Some(peer(true)), Some("z".repeat(64)), true),
    ] {
        let local = Local::default();
        let offer = route
            .as_ref()
            .map_or_else(link, |peer| format!("{}&peer={peer}", link()));
        *local.0.lock().unwrap() = State {
            expected_peer: route,
            relay_token,
            refuse_write,
            ..Default::default()
        };
        let mut ui = session(&local, offer);
        assert!(ui.input("paste", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("pair", Input::Activate));
        finish(&mut ui);
        let error = if refuse_write {
            "Remove this device"
        } else {
            "interrupted"
        };
        assert!(details(&ui, "reason").contains(error));
        assert_private(&ui);
        assert!(ui.node("pair").is_none());
        assert!(ui.input("back", Input::Activate));
        assert!(ui.take_requests().is_empty());
        let state = local.0.lock().unwrap();
        assert_eq!(state.calls, 1);
        assert!(state.items.is_empty());
        drop(state);
    }
}

#[test]
fn interrupted_remote_link_needs_new_confirmation_even_for_the_same_peer() {
    let local = Local::default();
    *local.0.lock().unwrap() = State {
        expected_peer: Some(peer(true)),
        relay_token: Some("z".repeat(64)),
        interrupted: true,
        ..Default::default()
    };
    let mut ui = session(&local, link());
    assert!(ui.open_url(&incoming_remote()));
    assert_private(&ui);
    let Control::Button { action, .. } = &ui.node("pair").unwrap().control else {
        panic!("missing confirm")
    };
    let stale = action.clone();
    assert!(ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert!(details(&ui, "reason").contains("interrupted"));
    assert_private(&ui);
    assert!(ui.node("pair").is_none());
    assert!(ui.input("back", Input::Activate));
    assert!(ui.take_requests().is_empty());
    let new_secret = "t".repeat(43);
    {
        let mut state = local.0.lock().unwrap();
        assert_eq!(state.calls, 1);
        assert!(state.items.is_empty());
        state.interrupted = false;
        state.expected_secret = Some('t');
    }
    assert!(ui.open_url(&incoming_remote().replace(&"s".repeat(43), &new_secret)));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert_private(&ui);
    assert!(ui.input("pair", Input::Activate));
    assert!(!ui.input("pair", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("pair-saved").is_some());
    assert_private(&ui);
    assert!(ui.take_requests().is_empty());
    assert_eq!(local.0.lock().unwrap().calls, 2);
    assert_eq!(Vault::new(local, DEVELOPMENT).hosts().unwrap().len(), 1);
}
