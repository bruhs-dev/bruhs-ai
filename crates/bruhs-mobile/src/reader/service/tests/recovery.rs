use super::*;
use std::time::Duration;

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
