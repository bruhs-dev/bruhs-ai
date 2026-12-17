use super::*;

#[tokio::test]
async fn peel_phone_lifetime_applies_only_to_the_next_issued_device() {
    assert!(
        std::env::var_os("BRUHS_CONNECT_UDP_PORT").is_none(),
        "the loopback fixture requires peer transport to be disabled"
    );
    let dir = bruhs_os::temp::tempdir().unwrap();
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        local_services(),
        |_| panic!("pairing must not launch a turn"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    let clipboard = Rc::new(RefCell::new(None));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            assert!(clipboard
                .borrow_mut()
                .replace(parse_pairing(value, false).unwrap())
                .is_none());
            true
        }
    });
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-pair").is_some()).await;
    let client = HttpsTransport::new().unwrap();
    let mut phones: Vec<HostClient<HttpsTransport>> = Vec::new();
    for (choice, hours) in [
        (None, 30 * 24_i64),
        (Some("sharing-lifetime-hour"), 1),
        (Some("sharing-lifetime-day"), 24),
        (Some("sharing-lifetime-week"), 7 * 24),
        (Some("sharing-lifetime-month"), 30 * 24),
    ] {
        if let Some(key) = choice {
            assert!(ui.input("sharing-lifetime", Input::Activate));
            assert!(ui.node("sharing-copy").is_none());
            assert!(ui.input(key, Input::Activate));
            assert!(ui.node(key).is_none());
        }
        assert!(ui.node("sharing-lifetime").is_some());
        assert!(ui.node("sharing-copy").is_none());
        assert!(ui.node("sharing-cancel").is_none());
        assert!(ui.input("sharing-pair", Input::Activate));
        assert!(clipboard.borrow().is_none());
        assert!(ui.input("sharing-copy", Input::Activate));
        let pairing = clipboard.borrow_mut().take().unwrap();
        assert!(pairing.pin.is_some());
        assert!(pairing.origin.starts_with("https://localhost:"));
        assert!(pairing.addresses.is_empty());
        assert!(pairing.peer.is_none());
        let name = format!("Fixture {}", phones.len() + 1);
        let issued = pair_desktop(&client, &pairing, &name, false).await.unwrap();
        assert!(issued.relay_token.is_none());
        assert_eq!(issued.device.scopes, [MobileScope::Read].into());
        assert_eq!(
            issued.device.expires_at_ms - issued.device.last_seen_ms.unwrap(),
            hours * 3_600_000,
            "device lifetime for {choice:?}"
        );
        wait(&mut ui, |ui| ui.node("sharing-pair").is_some()).await;
        for phone in &phones {
            let existing = phone.session().await.unwrap().device;
            assert_ne!(existing.id, issued.device.id);
            assert_eq!(Some(existing.expires_at_ms), phone.host().expires_at_ms);
        }
        let host = paired_host(&pairing, issued).unwrap();
        phones.push(HostClient::new(host, client.clone(), false).unwrap());
    }
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-start").is_some()).await;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}
