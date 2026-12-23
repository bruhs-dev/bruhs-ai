use super::*;
fn linked() -> Arc<Host> {
    let host = Arc::new(Host::default());
    let mut saved = fixture();
    saved.agents[0].enabled = true;
    saved.sources[0].enabled = true;
    saved.subscriptions[0].task_conversation = TaskConversation::Continue;
    saved.task_threads.insert(
        saved.subscriptions[0].id.clone(),
        bruhs_models::ids::ThreadId::try_from("never-run").unwrap(),
    );
    *host.snapshot.lock().unwrap() = saved;
    host
}
fn view(host: &Arc<Host>) -> Session<Sidebar> {
    let mut ui = open(host);
    press(&mut ui, LIST);
    press(&mut ui, "automation-open-thread");
    finish(&mut ui);
    ui
}
fn draft(ui: &Session<Sidebar>) -> &str {
    let Control::Editor { value, .. } = &ui.node("automation-message").unwrap().control else {
        panic!()
    };
    value
}
#[test]
fn saved_thread_keeps_newer_edits_while_confirming_one_reply() {
    let host = linked();
    let mut ui = view(&host);
    change(&mut ui, "automation-message", "How many apples?");
    press(&mut ui, "automation-thread-send");
    change(&mut ui, "automation-message", "And pears?");
    finish(&mut ui);
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
    assert_eq!(
        doc(&ui, "automation-messages")
            .matches("How many apples?")
            .count(),
        1
    );
    assert_eq!(draft(&ui), "And pears?");
    press(&mut ui, "automation-thread-back");
    press(&mut ui, "automation-open-thread");
    finish(&mut ui);
    assert_eq!(draft(&ui), "And pears?");
    assert!(!host.snapshot().unwrap().subscriptions[0].enabled);
}
#[test]
fn saved_thread_never_retries_an_uncertain_send_without_checking_history() {
    let host = linked();
    let mut ui = view(&host);
    host.lose_receipt.store(true, Ordering::SeqCst);
    change(&mut ui, "automation-message", "Recover me");
    press(&mut ui, "automation-thread-send");
    finish(&mut ui);
    assert_eq!(draft(&ui), "Recover me");
    assert!(ui.node("automation-thread-error").is_some());
    assert!(!ui.input("automation-thread-send", Input::Activate));
    press(&mut ui, "automation-thread-refresh");
    finish(&mut ui);
    assert_eq!(
        doc(&ui, "automation-messages")
            .matches("Recover me")
            .count(),
        1
    );
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}
#[test]
fn saved_thread_refuses_mixed_history_and_rechecks_trust_and_destination() {
    for redirect in [false, true] {
        let host = linked();
        host.wrong_page.store(true, Ordering::SeqCst);
        let mut ui = view(&host);
        assert!(ui.node("automation-thread-error").is_some());
        assert!(!doc(&ui, "automation-messages").contains("private sibling"));
        host.wrong_page.store(false, Ordering::SeqCst);
        press(&mut ui, "automation-thread-refresh");
        finish(&mut ui);
        if redirect {
            host.snapshot.lock().unwrap().task_threads.clear();
        } else {
            host.untrusted.store(true, Ordering::SeqCst);
        }
        change(&mut ui, "automation-message", "Keep this");
        press(&mut ui, "automation-thread-send");
        finish(&mut ui);
        assert!(ui.node("automation-thread-error").is_some());
        assert_eq!(draft(&ui), "Keep this");
        assert_eq!(host.sent.load(Ordering::SeqCst), 0);
    }
}
#[test]
fn saved_thread_can_be_read_without_write_access() {
    let host = linked();
    let mut ui = ui(&host, true);
    press(&mut ui, "settings-scheduled");
    finish(&mut ui);
    press(&mut ui, LIST);
    press(&mut ui, "automation-open-thread");
    finish(&mut ui);
    assert!(ui.node("automation-thread-locked").is_some());
    assert!(ui.node("automation-message").is_none());
    press(&mut ui, "automation-thread-back");
}

#[test]
fn saved_thread_pages_preserve_the_draft_and_ignore_a_stale_refresh() {
    let host = linked();
    let mut saved = host.snapshot().unwrap();
    let original = host.runs(&saved.agents[0].id).unwrap().remove(0);
    for index in (0..=HISTORY_LIMIT).rev() {
        let mut run = original.clone();
        run.id = format!("run-{index}");
        run.thread_id = saved.task_threads[&saved.subscriptions[0].id].clone();
        run.result = Some(format!("Apple #{index}."));
        saved.runs.push(run);
    }
    *host.snapshot.lock().unwrap() = saved;
    let mut ui = view(&host);
    assert!(!doc(&ui, "automation-messages").contains("Apple #0."));
    change(&mut ui, "automation-message", "Hold");
    press(&mut ui, "automation-thread-earlier");
    finish(&mut ui);
    let text = doc(&ui, "automation-messages");
    assert_eq!(text.matches("Apple #").count(), HISTORY_LIMIT + 1);
    assert!(text.contains("Apple #0."));
    assert!(ui.node("automation-thread-earlier").is_none());
    press(&mut ui, "automation-thread-refresh");
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "automation-thread-back");
    press(&mut ui, "automation-open-thread");
    assert!(!ui.complete(stale));
    finish(&mut ui);
    assert_eq!(draft(&ui), "Hold");
}
#[test]
fn saved_thread_prefers_a_linked_desktop_chat_and_preserves_its_draft() {
    let host = linked();
    let mut model = Sidebar::fixture();
    let id = model.current.clone();
    let mut saved = host.snapshot().unwrap();
    let task = saved.subscriptions[0].id.clone();
    saved.task_threads.insert(
        task.clone(),
        bruhs_models::ids::ThreadId::try_from(id.as_str()).unwrap(),
    );
    model
        .task_threads
        .names
        .entry(id.clone())
        .or_default()
        .insert(task, "Harvest".into());
    *host.snapshot.lock().unwrap() = saved;
    model.dock.automations.host = Some(host.clone());
    let mut session = Session::new(model, 1200., 800.);
    session.take_requests();
    change(&mut session, "draft", "Saved locally");
    assert!(session.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut session, "settings-scheduled");
    finish(&mut session);
    press(&mut session, LIST);
    press(&mut session, "automation-open-thread");
    assert_eq!(session.model().current, id);
    assert!(session.node("automation-message").is_none());
    let Control::Editor { value, .. } = &session.node("draft").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Saved locally");
    assert_eq!(session.take_focus(), Some("draft"));
    assert_eq!(host.sent.load(Ordering::SeqCst), 0);
}

#[test]
fn apple_schedule_pending_reply_refreshes_in_place_and_keeps_the_next_draft() {
    let host = linked();
    let mut ui = view(&host);
    ui.resize(640., 480.);
    change(&mut ui, "automation-message", "How many trees?");
    press(&mut ui, "automation-thread-send");
    finish(&mut ui);
    let mut timers = ui.take_requests();
    assert_eq!(
        timers.len(),
        1,
        "Pending replies must refresh without pressing Refresh"
    );
    assert!(timers[0].delay().is_some());
    let text = doc(&ui, "automation-messages");
    assert!(text.contains("How many trees?") && text.ends_with("Waiting for a reply\n"));
    assert!(
        ui.node("automation-messages").unwrap().bounds.x
            >= f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
    );
    change(&mut ui, "automation-message", "Which orchard?");
    let mut saved = host.snapshot().unwrap();
    saved.runs[0].status = RunStatus::Completed;
    saved.runs[0].result = Some("Twelve trees.".into());
    *host.snapshot.lock().unwrap() = saved;
    assert!(ui.complete(timers.pop().unwrap().run().unwrap()));
    finish(&mut ui);
    let text = doc(&ui, "automation-messages");
    assert!(text.contains("Twelve trees.") && !text.contains("Waiting for a reply"));
    assert_eq!(draft(&ui), "Which orchard?");
    assert!(ui.take_requests().is_empty());
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}

#[test]
fn scheduled_thread_switching_tabs_cancels_background_results_and_preserves_the_new_draft() {
    let host = linked();
    let mut ui = view(&host);
    change(&mut ui, "automation-message", "How many trees?");
    press(&mut ui, "automation-thread-send");
    let result = ui.take_requests().pop().unwrap().run().unwrap();
    change(&mut ui, "automation-message", "Next question");
    press(&mut ui, "automation-tab-agents");
    assert!(ui.node("automation-message").is_none());
    assert!(ui.complete(result));
    press(&mut ui, "automation-tab-scheduled");
    press(&mut ui, LIST);
    press(&mut ui, "automation-open-thread");
    finish(&mut ui);
    assert_eq!(draft(&ui), "Next question");
    let timer = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.complete(timer));
    let update = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "automation-thread-back");
    assert!(!ui.complete(update));
    assert!(ui.take_requests().is_empty());
    assert_eq!(host.sent.load(Ordering::SeqCst), 1);
}
