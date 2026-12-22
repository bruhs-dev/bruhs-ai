use super::*;
use std::time::Duration;
mod directory;

#[test]
fn outbox_recovers_a_pending_receipt_after_session_failure_without_a_second_post() {
    let (fake, vault, mut ui) = queued_reply();
    {
        let mut server = fake.0.lock().unwrap();
        server.offline = false;
        server.lose_next = true;
        server.lose_after_accept = true;
    }
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    let accepted = ui.take_requests().pop().unwrap().run().unwrap();
    drop(accepted);
    drop(ui);

    let host = test_host();
    assert!(vault.pending(&host).unwrap().is_some());
    let mut ui = connect(&fake);
    fake.0.lock().unwrap().offline = true;
    finish_session_check(&mut ui, &fake);
    let mut timers = ui.take_requests();
    assert_eq!(timers.len(), 1, "pending receipt lost its reconnect timer");
    let timer = timers.pop().unwrap();
    assert_eq!(timer.delay(), Some(Duration::from_secs(5)));
    assert!(ui.complete(timer.run().unwrap()));
    finish_session_check(&mut ui, &fake);
    finish_reconnect_timer(&mut ui);
    fake.0.lock().unwrap().offline = false;
    finish_session_check(&mut ui, &fake);
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("outbox").is_none());
    assert!(vault.pending(&host).unwrap().is_none());
    assert!(vault.workspace(&host).unwrap().outbox.is_empty());
    assert!(vault.drafts(&host).unwrap().is_empty());
    let server = fake.0.lock().unwrap();
    assert_eq!(server.posted.len(), 1);
    assert_eq!(
        server
            .requests
            .iter()
            .filter(|r| *r == "/api/mobile/command")
            .count(),
        1
    );
}

#[test]
fn outbox_cannot_revive_pre_background_delivery_after_a_quick_resume() {
    let (fake, vault, mut ui) = queued_reply();
    fake.0.lock().unwrap().offline = false;
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    let previous = ui.take_requests().pop().unwrap();
    assert_eq!(previous.key(), Some("command"));
    let requests = fake.0.lock().unwrap().requests.len();
    ui.set_active(false);
    ui.set_active(true);
    assert!(ui.complete(previous.run().unwrap()));
    assert_eq!(
        fake.0.lock().unwrap().requests.len(),
        requests,
        "resume revived a stale delivery"
    );
    assert!(vault.pending(&test_host()).unwrap().is_none());
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(fake.0.lock().unwrap().posted.len(), 1);
    assert!(vault.workspace(&test_host()).unwrap().outbox.is_empty());
}

#[test]
fn reader_background_discards_inflight_history_and_rechecks_access_on_resume() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    let page = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(
        !ui.complete(page),
        "background accepted a stale history page"
    );
    assert!(ui.take_requests().is_empty());
    fake.0.lock().unwrap().revoked = true;
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("history").is_none());
    assert!(ui.node("error").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn reader_rejects_a_reduced_grant_before_fetching_another_page() {
    let fake = Fake::default();
    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    fake.0.lock().unwrap().diff = false;
    assert!(ui.input("refresh", Input::Activate));
    finish(&mut ui);
    assert!(
        ui.node("error").is_some(),
        "reduced grant left stale controls available"
    );
    assert!(ui.node("history").is_none());
    assert!(ui.take_requests().is_empty());
    assert_eq!(
        fake.0.lock().unwrap().requests.last().unwrap(),
        "/api/mobile/session"
    );
}

#[test]
fn reader_resumes_a_running_turn_after_a_failed_poll_and_cancels_retry_on_back() {
    let fake = Fake::default();
    fake.0.lock().unwrap().running = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    finish(&mut ui);
    fake.0.lock().unwrap().offline = true;
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("history").is_some());
    let mut pending = ui.take_requests();
    assert_eq!(
        pending.len(),
        1,
        "a failed running read permanently stopped following"
    );
    let retry = pending.pop().unwrap();
    assert!(retry.delay().unwrap() >= Duration::from_secs(5));
    assert!(ui.complete(retry.run().unwrap()));
    fake.0.lock().unwrap().offline = false;
    finish(&mut ui);
    let timer = ui.take_requests().pop().unwrap();
    assert_eq!(timer.delay(), Some(Duration::from_millis(REFRESH_MS)));
    assert!(ui.input("back", Input::Activate));
    assert!(timer.run().is_none());
}

#[test]
fn reader_hides_the_cached_diff_until_foreground_grants_are_rechecked() {
    let fake = Fake::default();
    fake.0.lock().unwrap().diff = true;
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("message", Input::Edit("Keep this draft".into())));
    assert!(ui.input("view-diff", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("next", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("diff").is_some());
    ui.set_active(false);
    assert!(
        ui.node("diff").is_none(),
        "cached diff visible while inactive"
    );
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    assert!(ui.node("diff").is_none());
    finish(&mut ui);
    let Control::Document { text, .. } = &ui.node("diff").unwrap().control else {
        panic!("diff");
    };
    assert!(text.text().contains("+second"));
    assert!(ui.input("previous", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(!ui.complete(late));
    fake.0.lock().unwrap().diff = false;
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("error").is_some());
    assert!(ui.node("diff").is_none());
    assert_eq!(fake.0.lock().unwrap().drafts["phone-1"], "Keep this draft");
}

#[test]
fn outbox_polls_for_a_final_receipt_after_an_accepted_command_is_still_pending() {
    let (fake, vault, mut ui) = queued_reply();
    {
        let mut server = fake.0.lock().unwrap();
        server.offline = false;
        server.lose_next = true;
        server.lose_after_accept = true;
        server.receipt_outcome = Some(MobileCommandOutcome::Pending);
    }
    finish_reconnect_timer(&mut ui);
    finish_session_check(&mut ui, &fake);
    finish(&mut ui);
    assert!(vault.pending(&test_host()).unwrap().is_some());
    let mut checks = ui.take_requests();
    assert_eq!(
        checks.len(),
        1,
        "server reservation never checked for final receipt"
    );
    let timer = checks.pop().unwrap();
    assert_eq!(timer.delay(), Some(Duration::from_secs(5)));
    assert!(ui.complete(timer.run().unwrap()));
    finish_session_check(&mut ui, &fake);
    finish_reconnect_timer(&mut ui);
    fake.0.lock().unwrap().receipt_outcome = None;
    finish_session_check(&mut ui, &fake);
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("outbox").is_none());
    assert!(vault.workspace(&test_host()).unwrap().outbox.is_empty());
    assert!(vault.pending(&test_host()).unwrap().is_none());
    let server = fake.0.lock().unwrap();
    assert_eq!(
        server
            .requests
            .iter()
            .filter(|r| *r == "/api/mobile/command")
            .count(),
        1
    );
}

#[test]
fn reader_active_preview_rechecks_the_session_without_reloading_the_diff() {
    use bruhs_peel::companion::{live::Feed, paired::Event, Action};
    struct Waiting;
    impl Feed for Waiting {
        fn poll_frame(
            &mut self,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Result<MobileThreadSnapshot, Failure>> {
            std::task::Poll::Pending
        }
    }
    let fake = Fake::default();
    fake.0.lock().unwrap().diff = true;
    let catalog = catalog_with_feeds(
        HostClient::new(test_host(), fake.clone(), false).unwrap(),
        |_, _, _| (None, Some(Arc::new(|_| Box::new(Waiting)))),
        ["phone-0".into()].into(),
        |_| Ok(()),
        None::<fn() -> Vault<super::super::command_tests::Memory>>,
    )
    .unwrap();
    let mut ui = Session::new(Paired::new(|| panic!("no vault")), 390., 844.);
    ui.dispatch(Action::Connection(Event::Connected(Arc::new(catalog))));
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("view-diff", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("diff").is_some());
    for revoked in [false, true] {
        let mut pending = ui.take_requests();
        assert_eq!(
            pending.len(),
            1,
            "open preview lost foreground grant checks"
        );
        let timer = pending.pop().unwrap();
        assert_eq!(timer.delay(), Some(Duration::from_secs(8)));
        assert!(ui.complete(timer.run().unwrap()));
        fake.0.lock().unwrap().diff = !revoked;
        finish_session_check(&mut ui, &fake);
        assert_eq!(ui.node("diff").is_none(), revoked);
        assert_eq!(ui.node("error").is_some(), revoked);
    }
    assert!(ui.take_requests().is_empty());
}

fn creating(fake: &Fake) -> Session<Paired> {
    {
        let mut state = fake.0.lock().unwrap();
        state.commands = Some(vec![]);
        state.diff = true;
    }
    let mut ui = connect(fake);
    assert!(ui.input("new-thread", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("draft", Input::Edit("Keep café".into())));
    ui
}

#[test]
fn background_creation_rechecks_grants_before_resuming() {
    let fake = Fake::default();
    let mut ui = creating(&fake);
    ui.set_active(false);
    assert!(
        ui.node("draft").is_none(),
        "inactive creation exposed the draft"
    );
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    assert!(ui.node("create-send").is_none());
    finish_session_check(&mut ui, &fake);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="Keep café")
    );
    ui.set_active(false);
    fake.0.lock().unwrap().offline = true;
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("draft").is_none());
    fake.0.lock().unwrap().offline = false;
    assert!(ui.input("retry-creation", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="Keep café")
    );
    ui.set_active(false);
    fake.0.lock().unwrap().diff = false;
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("error").is_some());
    assert!(ui.node("draft").is_none());
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().commands.as_ref().unwrap().is_empty());
}

#[test]
fn interrupted_creation_resumes_without_sending_the_first_prompt() {
    let fake = Fake::default();
    let mut ui = creating(&fake);
    assert!(ui.input("create-send", Input::Activate));
    finish(&mut ui);
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(
        !ui.complete(late),
        "inactive creation accepted a stale link"
    );
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(
        matches!(&ui.node("message").unwrap().control,Control::Editor{value,..} if value=="Keep café")
    );
    assert!(ui.node("draft-mode").is_some());
    let state = fake.0.lock().unwrap();
    assert_eq!(state.commands.as_ref().unwrap().len(), 1);
    assert_eq!(state.drafts["created"], "Keep café");
}

#[test]
fn creation_media_appends_only_to_the_current_local_draft() {
    use bruhs_peel::companion::{media::Edit, Action};
    let fake = Fake::default();
    let mut ui = creating(&fake);
    let text = |ui: &Session<Paired>| {
        let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
            panic!("draft editor")
        };
        value.to_string()
    };
    ui.dispatch(Action::Media(Edit::Document));
    ui.poll_local(|| {});
    assert_eq!(
        text(&ui),
        "Keep café\n\nnotes.txt\nOne",
        "creation ignored the selected text file"
    );
    ui.dispatch(Action::Media(Edit::Dictate));
    ui.poll_local(|| {});
    assert!(!ui.input("create-send", Input::Activate));
    ui.dispatch(Action::Media(Edit::Dictate));
    ui.poll_local(|| {});
    assert_eq!(text(&ui), "Keep café\n\nnotes.txt\nOne spoken");
    ui.dispatch(Action::Media(Edit::Dictate));
    ui.set_active(false);
    ui.set_active(true);
    finish_session_check(&mut ui, &fake);
    ui.poll_local(|| {});
    assert_eq!(text(&ui), "Keep café\n\nnotes.txt\nOne spoken");
    let long = "x".repeat(RESPONSE_BYTES);
    assert!(ui.input("draft", Input::Edit(long.clone())));
    ui.dispatch(Action::Media(Edit::Document));
    ui.poll_local(|| {});
    assert_eq!(text(&ui), long);
    assert!(ui
        .node("draft-error")
        .unwrap()
        .control
        .name()
        .contains("32 KiB"));
    ui.dispatch(Action::Media(Edit::Document));
    assert!(ui.input("back", Input::Activate));
    assert!(ui.input("new-thread", Input::Activate));
    finish(&mut ui);
    ui.poll_local(|| {});
    assert_eq!(text(&ui), "");
    let state = fake.0.lock().unwrap();
    assert!(state.drafts.is_empty());
    assert!(state.commands.as_ref().unwrap().is_empty());
    drop(state);
}

#[test]
fn creation_empty_reserves_without_posting_or_overwriting_drafts() {
    for existing in ["", "Already saved"] {
        let fake = Fake::default();
        if !existing.is_empty() {
            fake.0
                .lock()
                .unwrap()
                .drafts
                .insert("created".into(), existing.to_owned());
        }
        let mut ui = creating(&fake);
        assert!(
            ui.input("creation-tools", Input::Activate),
            "missing empty-thread creation tools"
        );
        assert!(!ui.input("create-empty", Input::Activate));
        assert!(ui.input("close-creation-tools", Input::Activate));
        assert!(ui.input("draft", Input::Edit(String::new())));
        assert!(!ui.input("create-send", Input::Activate));
        assert!(ui.input("creation-tools", Input::Activate));
        assert!(ui.input("create-empty", Input::Activate));
        assert!(!ui.input("create-empty", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        finish(&mut ui);
        assert!(ui.take_requests().is_empty());
        assert!(
            matches!(&ui.node("message").unwrap().control, Control::Editor { value,.. } if value == existing)
        );
        let state = fake.0.lock().unwrap();
        assert!(matches!(
            state.commands.as_deref(),
            Some([MobileAction::OpenLinkedDraft { .. }])
        ));
        assert_eq!(
            state.drafts.get("created").map_or("", String::as_str),
            existing
        );
    }
}

#[test]
fn creation_without_prompt_access_keeps_tools_and_empty_reservation_unavailable() {
    use bruhs_peel::companion::{media::Edit, Action};
    let fake = Fake::default();
    fake.0.lock().unwrap().commands = Some(vec![]);
    let mut ui = connect(&fake);
    assert!(ui.input("new-thread", Input::Activate));
    finish(&mut ui);
    assert!(!ui.input("creation-tools", Input::Activate));
    assert!(!ui.input("create-empty", Input::Activate));
    assert!(ui.node("create-send").is_none());
    ui.dispatch(Action::Media(Edit::Document));
    ui.dispatch(Action::Media(Edit::Dictate));
    ui.poll_local(|| {});
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor { value,.. } if value.is_empty())
    );
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().commands.as_ref().unwrap().is_empty());
}

#[test]
fn creation_picked_text_stays_private_until_revalidation() {
    use bruhs_peel::companion::{media::Edit, Action};
    for revoked in [false, true] {
        let fake = Fake::default();
        let mut ui = creating(&fake);
        assert!(ui.input("creation-tools", Input::Activate));
        assert!(ui.input("creation-file", Input::Activate));
        ui.set_active(false);
        ui.poll_local(|| {});
        assert!(ui.node("draft").is_none());
        fake.0.lock().unwrap().revoked = revoked;
        ui.set_active(true);
        ui.dispatch(Action::Media(Edit::Dictate));
        ui.poll_local(|| {});
        assert!(ui.node("draft").is_none());
        finish_session_check(&mut ui, &fake);
        if revoked {
            assert!(ui.node("draft").is_none());
            assert!(ui.node("error").is_some());
        } else {
            assert!(
                matches!(&ui.node("draft").unwrap().control, Control::Editor {value,..} if value=="Keep café\n\nnotes.txt\nOne")
            );
        }
        let state = fake.0.lock().unwrap();
        assert!(state.drafts.is_empty());
        assert!(state.commands.as_ref().unwrap().is_empty());
        drop(state);
    }
}

#[test]
fn saved_desktop_reconnect_revalidates_identity_and_read_access_before_loading_threads() {
    for changed in ["removed", "revoked", "unchanged"] {
        let fake = Fake::default();
        fake.0.lock().unwrap().offline = true;
        let app =
            model(fake.clone()).with_restore(|| Ok(bruhs_peel::companion::paired::Launch::Setup));
        let mut ui = Session::with_scroll_areas(app, 390., 844.);
        finish(&mut ui);
        assert!(ui.input("computers", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("hosts", Input::Open(0)));
        finish(&mut ui);
        assert_eq!(fake.0.lock().unwrap().requests, ["/api/mobile/session"]);
        {
            let mut server = fake.0.lock().unwrap();
            server.offline = false;
            server.removed = changed == "removed";
            server.revoked = changed == "revoked";
            server.requests.clear();
        }
        assert!(
            ui.input("reconnect", Input::Activate),
            "could not retry the original saved host"
        );
        finish(&mut ui);
        assert!(ui.node("reconnect").is_none());
        let server = fake.0.lock().unwrap();
        if changed == "unchanged" {
            assert!(ui.node("results").is_some());
            assert_eq!(server.requests[0], "/api/mobile/session");
            assert!(server.requests.len() > 1);
        } else {
            assert!(ui.node("error").is_some());
            assert!(ui.node("results").is_none());
            if changed == "removed" {
                assert!(server.requests.is_empty());
            } else {
                assert_eq!(server.requests, ["/api/mobile/session"]);
            }
        }
    }
}

#[test]
fn reader_thread_link_rechecks_access_and_snapshot_identity_before_changing_a_draft() {
    for changed in ["revoked", "removed", "mismatch", "reduced", "safe"] {
        let fake = Fake::default();
        {
            let mut server = fake.0.lock().unwrap();
            server.commands = Some(Vec::new());
            server.diff = true;
            server.drafts.insert("phone-1".into(), "Keep".into());
        }
        let mut ui = connect(&fake);
        assert!(
            ui.open_url("bruhs://thread/phone-1?prompt=More"),
            "reader ignored a matching thread draft link"
        );
        {
            let mut server = fake.0.lock().unwrap();
            server.removed = changed == "removed";
            server.diff = changed != "reduced";
            server.revoked = changed == "revoked";
            server.wrong_thread = changed == "mismatch";
            server.requests.clear();
        }
        assert!(ui.input("open-linked-draft", Input::Activate));
        finish(&mut ui);
        let server = fake.0.lock().unwrap();
        assert!(server.commands.as_ref().unwrap().is_empty());
        if changed == "safe" {
            assert_eq!(server.drafts["phone-1"], "Keep\nMore");
            assert!(ui.node("history").is_some());
        } else {
            assert_eq!(server.drafts["phone-1"], "Keep");
            assert!(ui.node("history").is_none());
        }
        if changed == "removed" {
            assert!(server.requests.is_empty());
        } else if matches!(changed, "revoked" | "reduced") {
            assert_eq!(server.requests, ["/api/mobile/session"]);
        } else {
            assert_eq!(
                server.requests,
                [
                    "/api/mobile/session",
                    "/api/mobile/thread?thread_id=phone-1"
                ]
            );
        }
    }
}

#[test]
fn reader_cached_directory_reconnects_with_a_single_read_only_session_check() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    fake.0.lock().unwrap().offline = true;
    assert!(ui.input("refresh", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.input("back", Input::Activate));
    assert_eq!(
        ui.node("disconnect").unwrap().control.accessibility_label(),
        Some("Laptop, Offline"),
        "cached directory claims the disconnected computer is connected"
    );
    assert!(ui.node("results").is_some());
    assert_eq!(ui.node("reconnect").unwrap().control.name(), "Reconnect");
    assert!(ui.take_requests().is_empty());
    fake.0.lock().unwrap().offline = false;
    assert!(ui.input("reconnect", Input::Activate));
    assert!(!ui.input("reconnect", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("reconnect").is_none());
    assert_eq!(
        ui.node("disconnect").unwrap().control.accessibility_label(),
        Some("Laptop, Read only")
    );
    assert!(ui.node("results").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

fn cached_directory(fake: &Fake, ui: &mut Session<Paired>) {
    fake.0.lock().unwrap().offline = true;
    assert!(ui.input("results", Input::Open(1)));
    finish_session_check(ui, fake);
    assert!(ui.input("back", Input::Activate));
    assert!(ui.node("reconnect").is_some());
    fake.0.lock().unwrap().offline = false;
}

#[test]
fn reader_directory_reconnect_clears_access_on_revocation_replacement_or_lost_scope() {
    for case in ["revoked", "expired", "replaced", "lost-read", "reduced"] {
        let fake = Fake::default();
        fake.0.lock().unwrap().diff = true;
        let mut ui = connect(&fake);
        cached_directory(&fake, &mut ui);
        let count = {
            let mut state = fake.0.lock().unwrap();
            match case {
                "revoked" => state.revoked = true,
                "expired" => state.expired = true,
                "replaced" => state.removed = true,
                "lost-read" => state.no_read = true,
                _ => state.diff = false,
            }
            state.requests.len()
        };
        assert!(ui.input("reconnect", Input::Activate));
        finish(&mut ui);
        assert!(ui.node("error").is_some(), "{case}");
        assert!(ui.node("results").is_none());
        assert!(ui.node("reconnect").is_none());
        assert!(ui.take_requests().is_empty());
        let state = fake.0.lock().unwrap();
        assert_eq!(
            state.requests.len(),
            count + usize::from(case != "replaced")
        );
        assert!(state.posted.is_empty());
        drop(state);
    }
}

fn directory_endpoint<T: Transport + Clone + 'static>(name: &'static str, endpoint: T) -> Computer {
    Computer::new(name.to_owned(), move || {
        let host = Host {
            name: name.into(),
            token: format!("fixture-{name}"),
            ..test_host()
        };
        catalog(
            HostClient::new(host, endpoint.clone(), false).unwrap(),
            ["phone-0".into()].into(),
            |_| Ok(()),
            None::<fn() -> Vault<super::super::command_tests::Memory>>,
        )
    })
}

#[derive(Clone)]
struct Reassigned {
    endpoint: Fake,
}
impl Transport for Reassigned {
    async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
        let session = request.url.path() == "/api/mobile/session";
        let mut response = self.endpoint.send(request).await?;
        if session && self.endpoint.0.lock().unwrap().removed {
            let mut info: MobileSessionInfo = serde_json::from_slice(&response.body).unwrap();
            info.device.id = Uuid::from_u128(2);
            response.body = serde_json::to_vec(&info).unwrap();
        }
        Ok(response)
    }
}
#[test]
fn reader_directory_reconnect_rejects_an_unrelated_device_with_the_same_grants() {
    let fake = Fake::default();
    let host = directory_endpoint(
        "Laptop",
        Reassigned {
            endpoint: fake.clone(),
        },
    );
    let model = Paired::new(move || Ok(vec![host.clone()]));
    let mut ui = Session::with_scroll_areas(model, 390., 844.);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(0)));
    finish(&mut ui);
    cached_directory(&fake, &mut ui);
    fake.0.lock().unwrap().removed = true;
    assert!(ui.input("reconnect", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui
        .node("error")
        .unwrap()
        .control
        .name()
        .contains("Check the pairing"));
    assert!(ui.node("results").is_none());
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[tokio::test]
async fn reader_cannot_submit_a_draft_to_a_different_paired_device() {
    let fake = Fake::default();
    {
        let mut state = fake.0.lock().unwrap();
        state.diff = true;
        state.removed = true;
    }
    let host = test_host();
    let mut vault = Vault::new(super::super::command_tests::Memory::default(), false);
    vault.save_host(&host).unwrap();
    let drafts = [("phone-1".into(), "Keep this draft".into())].into();
    vault.save_drafts(&host, &drafts).unwrap();
    let client = HostClient::new(
        host.clone(),
        Reassigned {
            endpoint: fake.clone(),
        },
        false,
    )
    .unwrap();
    let action = MobileAction::Prompt {
        thread_id: "phone-1".into(),
        text: "Keep this draft".into(),
    };
    assert!(matches!(
        commands::submit(&client, &mut vault, &|_| Ok(()), action).await,
        Err(Failure::Access)
    ));
    assert_eq!(vault.drafts(&host).unwrap(), drafts);
    assert!(vault.pending(&host).unwrap().is_none());
    let state = fake.0.lock().unwrap();
    assert_eq!(state.requests, ["/api/mobile/session"]);
    assert!(state.posted.is_empty());
    drop(state);
}

#[test]
fn reader_directory_reconnect_ignores_previous_host_and_background_results() {
    let previous = Fake::default();
    let fake = Fake::default();
    let hosts = vec![
        directory_endpoint("Laptop", previous.clone()),
        directory_endpoint("Office", fake.clone()),
    ];
    let model = Paired::new(move || Ok(hosts.clone()));
    let mut ui = Session::with_scroll_areas(model, 390., 844.);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(0)));
    finish(&mut ui);
    cached_directory(&previous, &mut ui);
    previous.0.lock().unwrap().revoked = true;
    let Control::Button { action, .. } = &ui.node("reconnect").unwrap().control else {
        panic!("retry")
    };
    let stale = action.clone();
    assert!(ui.input("reconnect", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("disconnect", Input::Activate));
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(3)));
    finish(&mut ui);
    cached_directory(&fake, &mut ui);
    assert_eq!(
        ui.node("disconnect").unwrap().control.accessibility_label(),
        Some("Office, Offline")
    );
    assert!(!ui.complete(late));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("reconnect", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    ui.set_active(false);
    assert!(!ui.complete(late));
    assert!(!ui.input("reconnect", Input::Activate));
    ui.set_active(true);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("reconnect", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("reconnect").is_none());
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[test]
fn reader_directory_repeat_failure_waits_before_another_explicit_check() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    cached_directory(&fake, &mut ui);
    fake.0.lock().unwrap().offline = true;
    assert!(ui.input("reconnect", Input::Activate));
    finish_session_check(&mut ui, &fake);
    let mut timers = ui.take_requests();
    assert_eq!(timers.len(), 1);
    let timer = timers.pop().unwrap();
    assert!(timer.delay().unwrap() <= Duration::from_secs(1));
    assert!(!ui.input("reconnect", Input::Activate));
    assert!(ui.complete(timer.run().unwrap()));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("reconnect", Input::Activate));
    let next = ui.take_requests().pop().unwrap();
    assert!(ui.input("results", Input::Open(1)));
    assert!(next.run().is_none());
    finish_session_check(&mut ui, &fake);
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[test]
fn reader_manual_reconnect_leaves_delivery_to_the_existing_outbox_timer() {
    let (fake, vault, mut ui) = queued_reply();
    let mut timers = ui.take_requests();
    assert_eq!(timers.len(), 1);
    let scheduled = timers.pop().unwrap();
    assert_eq!(scheduled.delay(), Some(Duration::from_secs(5)));
    assert!(ui.input("back", Input::Activate));
    fake.0.lock().unwrap().offline = false;
    assert!(ui.input("reconnect", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.take_requests().is_empty());
    let host = test_host();
    let queue = vault.workspace(&host).unwrap();
    assert_eq!(queue.outbox.len(), 1);
    assert!(queue.outbox[0].matches("phone-1", "keep this 🍊"));
    assert!(vault.pending(&host).unwrap().is_none());
    assert!(fake.0.lock().unwrap().posted.is_empty());
    assert!(ui.complete(scheduled.run().unwrap()));
    finish(&mut ui);
    assert_eq!(fake.0.lock().unwrap().posted.len(), 1);
    assert!(vault.workspace(&host).unwrap().outbox.is_empty());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn reader_shows_access_mode_in_the_directory_for_a_read_only_session() {
    for (extra, expected_title, expected_label) in [
        (false, "Read only", "Laptop, Read only"),
        (true, "Laptop", "Laptop, Connected"),
    ] {
        let fake = Fake::default();
        fake.0.lock().unwrap().usage = extra;
        let ui = connect(&fake);
        let host = &ui.node("disconnect").unwrap().control;
        assert_eq!(
            host.accessibility_label(),
            Some(expected_label),
            "read-only directory did not announce the access mode"
        );
        assert_eq!(host.name(), expected_title);
    }
}

#[test]
fn reader_host_switches_discard_the_previous_access_mode() {
    let office = Fake::default();
    office.0.lock().unwrap().diff = true;
    let hosts = vec![
        directory_endpoint("Laptop", Fake::default()),
        directory_endpoint("Office", office),
    ];
    let mut ui = Session::with_scroll_areas(Paired::new(move || Ok(hosts.clone())), 320., 600.);
    for (key, label, title) in [
        (0, "Laptop, Read only", "Read only"),
        (3, "Office, Connected", "Office"),
        (4, "Laptop, Read only", "Read only"),
    ] {
        assert!(ui.input("computers", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("hosts", Input::Open(key)));
        finish(&mut ui);
        let selected = &ui.node("disconnect").unwrap().control;
        assert_eq!(selected.name(), title);
        assert_eq!(selected.accessibility_label(), Some(label));
        assert!(ui.input("disconnect", Input::Activate));
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn reader_keeps_the_open_read_only_conversation_on_network_loss_until_access_ends() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    let history = |ui: &Session<Paired>| match &ui.node("history")?.control {
        Control::Document { text, .. } => Some(text.text()),
        _ => None,
    };
    let original = history(&ui).expect("loaded transcript");
    assert!(original.contains("café 👩🏽‍💻"));
    fake.0.lock().unwrap().offline = true;
    assert!(ui.input("refresh", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert_eq!(
        history(&ui).as_deref(),
        Some(original.as_str()),
        "a transient read failure discarded the loaded conversation"
    );
    assert!(ui.node("message").is_none());
    assert!(ui.node("send").is_none());
    assert_eq!(
        ui.node("reply-access")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Reply unavailable. View connection details")
    );
    assert!(ui.take_requests().is_empty());
    fake.0.lock().unwrap().offline = false;
    assert!(ui.input("refresh", Input::Activate));
    finish(&mut ui);
    assert_eq!(history(&ui).as_deref(), Some(original.as_str()));
    assert_eq!(
        ui.node("reply-access")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Read only. View connection details")
    );
    fake.0.lock().unwrap().revoked = true;
    assert!(ui.input("refresh", Input::Activate));
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("error").is_some());
    assert!(ui.node("history").is_none());
    assert!(ui.node("results").is_none());
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[test]
fn reader_never_reuses_the_previous_conversation_for_a_failed_initial_read() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.node("history").is_some());
    assert!(ui.input("back", Input::Activate));
    fake.0.lock().unwrap().offline = true;
    assert!(ui.input("results", Input::Open(1)));
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("history").is_none());
    assert!(ui.node("unavailable").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[test]
fn reader_rechecks_an_offline_read_only_conversation_once_on_foreground() {
    let fake = Fake::default();
    let mut ui = connect(&fake);
    assert!(ui.input("results", Input::Open(1)));
    finish(&mut ui);
    fake.0.lock().unwrap().offline = true;
    ui.dispatch(bruhs_peel::companion::Action::Follow);
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("history").is_some());
    ui.set_active(false);
    assert!(ui.take_requests().is_empty());
    fake.0.lock().unwrap().offline = false;
    ui.set_active(true);
    ui.set_active(true);
    let mut work = ui.take_requests();
    assert_eq!(
        work.len(),
        1,
        "a read-only thread resumed without a fresh foreground snapshot"
    );
    let read = work.pop().unwrap();
    assert!(read.delay().is_none());
    let late = read.run().unwrap();
    ui.set_active(false);
    assert!(!ui.complete(late));
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    fake.0.lock().unwrap().no_read = true;
    finish_session_check(&mut ui, &fake);
    assert!(ui.node("history").is_none());
    assert!(ui.node("error").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(fake.0.lock().unwrap().posted.is_empty());
}

#[test]
fn first_prompt_preserves_another_edit_during_reservation() {
    use super::super::command_tests::Memory;
    use bruhs_peel::companion::{commands::Outcome, pages::Drafts, paired::Event, Action};
    fn reserve() -> (Fake, Vault<Memory>, Session<Paired>) {
        let fake = Fake::default();
        {
            let mut state = fake.0.lock().unwrap();
            state.diff = true;
            state.commands = Some(vec![]);
        }
        let memory = Memory::default();
        let host = test_host();
        let mut vault = Vault::new(memory.clone(), false);
        vault.save_host(&host).unwrap();
        let requests = fake.clone();
        let mut source = catalog(
            HostClient::new(host.clone(), fake.clone(), false).unwrap(),
            BTreeSet::new(),
            |_| Ok(()),
            None::<fn() -> Vault<Memory>>,
        )
        .unwrap()
        .with_commands(Arc::new(move |action| {
            let opening = matches!(action, MobileAction::OpenLinkedDraft { .. });
            requests
                .0
                .lock()
                .unwrap()
                .commands
                .as_mut()
                .unwrap()
                .push(action);
            Ok(if opening {
                Outcome::Opened(Uuid::from_u128(8))
            } else {
                Outcome::Accepted
            })
        }));
        let direct = memory.clone();
        source.set_preferences(
            None,
            Arc::new(|_| Ok(())),
            None,
            |_| Ok(()),
            Drafts {
                values: Default::default(),
                save: Arc::new(move |thread, text| {
                    let mut vault = Vault::new(direct.clone(), false);
                    let mut values = vault.drafts(&test_host()).unwrap();
                    values.insert(thread.into(), text.into());
                    vault.save_drafts(&test_host(), &values).map_err(classify)
                }),
            },
        );
        source.set_link_writer(Arc::new(move |thread, expected, text| {
            save_link(
                &mut Vault::new(memory.clone(), false),
                &test_host(),
                thread,
                expected,
                text,
            )
        }));
        let mut ui = Session::new(Paired::new(|| panic!("no vault")), 390., 844.);
        ui.dispatch(Action::Connection(Event::Connected(Arc::new(source))));
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("draft", Input::Edit("Keep the café".into())));
        assert!(ui.input("create-send", Input::Activate));
        finish(&mut ui);
        (fake, vault, ui)
    }
    let (fake, mut vault, mut ui) = reserve();
    let host = test_host();
    vault
        .save_drafts(&host, &[("created".into(), "Newer 🍊".into())].into())
        .unwrap();
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(
        vault.drafts(&host).unwrap()["created"],
        "Newer 🍊",
        "reservation overwrote a newer saved draft"
    );
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert_eq!(vault.drafts(&host).unwrap()["created"], "Newer 🍊");
    assert_eq!(fake.0.lock().unwrap().commands.as_ref().unwrap().len(), 1);
    assert!(ui.node("message").is_none());
    assert!(ui
        .node("progress")
        .unwrap()
        .control
        .name()
        .contains("draft"));
    assert!(ui.input("close-progress", Input::Activate));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor {value,..} if value == "Keep the café")
    );

    let (fake, mut vault, mut ui) = reserve();
    finish(&mut ui);
    finish(&mut ui);
    vault.remove_host(host.id).unwrap();
    finish(&mut ui);
    assert!(ui.node("error").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(fake.0.lock().unwrap().commands.as_ref().unwrap().len(), 1);

    for case in ["inactive", "resumed", "revoked"] {
        let (fake, vault, mut ui) = reserve();
        finish(&mut ui);
        finish(&mut ui);
        assert!(ui.node("close-progress").is_none());
        assert!(ui.node("message").is_none());
        let mut saves = ui.take_requests();
        assert_eq!(saves.len(), 1);
        let saved = saves.pop().unwrap().run().unwrap();
        ui.set_active(false);
        if case == "inactive" {
            assert!(ui.complete(saved));
            assert!(ui.take_requests().is_empty());
            ui.set_active(true);
            finish_session_check(&mut ui, &fake);
        } else {
            fake.0.lock().unwrap().revoked = case == "revoked";
            ui.set_active(true);
            finish_session_check(&mut ui, &fake);
            assert!(ui.take_requests().is_empty());
            let _ = ui.complete(saved);
        }
        if case == "revoked" {
            assert!(ui.node("error").is_some());
            assert!(ui.node("message").is_none());
        } else {
            finish(&mut ui);
            finish(&mut ui);
            assert!(
                matches!(&ui.node("message").unwrap().control,Control::Editor{value,..} if value=="Keep the café")
            );
            assert!(ui.node("draft-mode").is_some());
        }
        assert_eq!(vault.drafts(&host).unwrap()["created"], "Keep the café");
        assert_eq!(fake.0.lock().unwrap().commands.as_ref().unwrap().len(), 1);
        assert!(ui.take_requests().is_empty());
    }
    let (fake, _, mut ui) = reserve();
    for _ in 0..5 {
        finish(&mut ui);
    }
    assert!(ui.take_requests().is_empty());
    assert!(matches!(
        fake.0.lock().unwrap().commands.as_deref(),
        Some([MobileAction::OpenLinkedDraft{..}, MobileAction::Prompt{thread_id,text}]) if thread_id=="created" && text=="Keep the café"
    ));
}

#[test]
fn reader_refreshes_the_visible_catalog_and_stops_on_background_or_denial() {
    let fake = Fake::default();
    let app = model(fake.clone()).with_restore(|| Ok(bruhs_peel::companion::paired::Launch::Setup));
    let mut ui = Session::with_scroll_areas(app, 390., 844.);
    finish(&mut ui);
    assert!(ui.input("computers", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(0)));
    finish(&mut ui);
    let mut timers = ui.take_requests();
    assert_eq!(
        timers.len(),
        1,
        "paired directory never schedules a catalog refresh"
    );
    let timer = timers.pop().unwrap();
    assert_eq!(timer.delay(), Some(Duration::from_secs(8)));
    assert!(ui.complete(timer.run().unwrap()));
    fake.0.lock().unwrap().requests.clear();
    finish(&mut ui);
    assert_eq!(
        fake.0.lock().unwrap().requests,
        [
            "/api/mobile/session",
            "/api/mobile/threads?offset=0",
            "/api/mobile/threads?offset=2"
        ]
    );
    finish(&mut ui);
    let read = ui.take_requests().pop().unwrap();
    ui.set_active(false);
    assert!(read.run().is_none());
    assert!(ui.take_requests().is_empty());
    {
        let mut server = fake.0.lock().unwrap();
        server.requests.clear();
        server.revoked = true;
    }
    ui.set_active(true);
    finish(&mut ui);
    assert!(ui.node("results").is_none());
    assert!(ui.node("error").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(fake.0.lock().unwrap().requests, ["/api/mobile/session"]);
}
