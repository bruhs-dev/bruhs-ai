use super::*;

struct Suggestions(Arc<Mutex<Vec<TitleRequest>>>);

impl TitleHost for Suggestions {
    fn regenerate(&self, _: &TitleRequest) -> Result<String, String> {
        panic!("automatic naming must not regenerate from the whole conversation")
    }

    fn first_title(&self, request: &TitleRequest) -> Result<String, FirstTitleFailure> {
        self.0.lock().unwrap().push(request.clone());
        if request.title == "Try again" {
            return Err(FirstTitleFailure::Temporary);
        }
        if request.title == "Use local fallback" {
            return Err(FirstTitleFailure::Permanent);
        }
        Ok("Orchard repairs".into())
    }
}

fn with_titles() -> (Session<Sidebar>, Log, Arc<Mutex<Vec<TitleRequest>>>) {
    let (mut model, log, _) = model(None, Ok(()));
    let requests = Arc::new(Mutex::new(Vec::new()));
    model.titles.host = Some(Arc::new(Suggestions(requests.clone())));
    (Session::new(model, 1280., 740.), log, requests)
}

fn title(ui: &Session<Sidebar>) -> String {
    current(ui, |thread, _| thread.title.clone())
}

#[test]
fn first_title_uses_the_checkout_and_only_the_initial_prompt() {
    let (mut ui, log, requests) = with_titles();
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    send(&mut ui, "Repair the orchard");
    run(&mut ui, "worktree-place");
    assert_eq!(title(&ui), "Repair the orchard");
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some("regenerate-title"))
        .unwrap();
    deliver_done(&mut ui, &log, 0);
    send(&mut ui, "Later detail");
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(title(&ui), "Orchard repairs");
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].settings_path, ROOT);
    assert_eq!(requests[0].project_path, TREE);
    assert_eq!(requests[0].turns.len(), 1);
    assert_eq!(requests[0].turns[0].text, "Repair the orchard");
    assert!(requests[0].turns[0].from_user);
}

#[test]
fn renaming_while_a_title_is_running_wins_over_the_result() {
    let (mut ui, _, _) = with_titles();
    send(&mut ui, "A prompt");
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some("regenerate-title"))
        .unwrap();
    assert!(ui.input("rename-title", Input::Activate));
    assert!(ui.input("title-rename", Input::Edit("Personal label".into())));
    assert!(ui.input("title-rename", Input::Activate));
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(title(&ui), "Personal label");
    assert!(ui.model().titles.status.is_none());
}

#[test]
fn a_failed_suggestion_keeps_the_local_title_without_an_error_banner() {
    let (mut ui, _, _) = with_titles();
    send(&mut ui, "Use local fallback");
    run(&mut ui, "regenerate-title");
    assert_eq!(title(&ui), "Use local fallback");
    assert!(!ui
        .take_requests()
        .into_iter()
        .any(|r| r.key() == Some("retry-first-title")));
    assert!(ui.model().titles.status.is_none());
}

#[test]
fn cleared_first_prompts_invalidate_in_flight_titles() {
    let (mut ui, log, _) = with_titles();
    send(&mut ui, "Discard this context");
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some("regenerate-title"))
        .unwrap();
    let result = job.run().unwrap();
    deliver_done(&mut ui, &log, 0);
    assert!(ui.input("draft", Input::Edit("/clear".into())));
    assert!(ui.input("draft", Input::Activate));
    assert!(ui.input("slash-confirm", Input::Activate));
    let current = title(&ui);
    assert!(ui.complete(result));
    assert_eq!(title(&ui), current);
    assert!(ui.model().titles.status.is_none());
}

#[test]
fn initial_title_queue_never_sends_a_followup_into_the_naming_job() {
    let (mut ui, log, requests) = with_titles();
    send(&mut ui, "First thread");
    let first = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some("regenerate-title"))
        .unwrap();
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    send(&mut ui, "Second thread");
    deliver_done(&mut ui, &log, 1);
    send(&mut ui, "Not part of a title");
    assert!(ui.complete(first.run().unwrap()));
    assert_eq!(title(&ui), "Second thread");
    run(&mut ui, "regenerate-title");
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].turns.len(), 1);
    assert_eq!(requests[1].turns[0].text, "Second thread");
    assert_eq!(title(&ui), "Orchard repairs");
}

#[test]
fn a_temporary_first_title_failure_retries_twice_without_blocking_other_threads() {
    let (mut ui, _, requests) = with_titles();
    send(&mut ui, "Try again");
    run(&mut ui, "regenerate-title");
    for seconds in [2, 4] {
        let wake = ui
            .take_requests()
            .into_iter()
            .find(|request| request.key() == Some("retry-first-title"))
            .expect("a temporary title failure must schedule another attempt");
        assert_eq!(wake.delay(), Some(std::time::Duration::from_secs(seconds)));
        if seconds == 2 {
            assert_eq!(title(&ui), "Try again");
            ui.dispatch(Action::NewThread {
                inherit_project: true,
            });
            send(&mut ui, "Other chat");
            run(&mut ui, "regenerate-title");
            assert_eq!(title(&ui), "Orchard repairs");
        }
        assert!(ui.complete(wake.run().unwrap()));
        run(&mut ui, "regenerate-title");
    }
    assert!(!ui
        .take_requests()
        .into_iter()
        .any(|r| r.key() == Some("retry-first-title")));
    let prompts: Vec<_> = requests
        .lock()
        .unwrap()
        .iter()
        .map(|request| request.turns[0].text.clone())
        .collect();
    assert_eq!(
        prompts,
        ["Try again", "Other chat", "Try again", "Try again"]
    );
    assert_eq!(title(&ui), "Orchard repairs");
    assert!(ui.model().titles.status.is_none());
}

#[test]
fn a_rename_while_waiting_for_a_title_retry_prevents_resubmission() {
    let (mut ui, _, requests) = with_titles();
    send(&mut ui, "Try again");
    run(&mut ui, "regenerate-title");
    let wake = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("retry-first-title"))
        .unwrap();
    assert!(ui.input("rename-title", Input::Activate));
    assert!(ui.input("title-rename", Input::Edit("Mine".into())));
    assert!(ui.input("title-rename", Input::Activate));
    assert!(ui.complete(wake.run().unwrap()));
    assert!(!ui
        .take_requests()
        .into_iter()
        .any(|r| r.key() == Some("regenerate-title")));
    assert_eq!(requests.lock().unwrap().len(), 1);
    assert_eq!(title(&ui), "Mine");
}
