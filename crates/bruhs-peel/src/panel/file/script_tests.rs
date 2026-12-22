use super::{
    tests::{folder, job, model, row, run, Host},
    *,
};
use crate::terminal::{Location, Shell, Status};
use peel::{DocumentKey, Input, Session, Shortcut, TextBuffer, TextSnapshot};
use std::{cell::RefCell, rc::Rc, sync::atomic::Ordering, task::Poll};

type Runs = Rc<RefCell<Vec<Location>>>;
struct Fake;
impl Shell for Fake {
    fn poll(&mut self, _: &mut std::task::Context<'_>) -> Poll<Result<Status, String>> {
        Poll::Pending
    }
    fn screen(&self) -> TextSnapshot {
        TextBuffer::default().snapshot()
    }
    fn title(&self) -> String {
        "Test".into()
    }
    fn input(&mut self, _: DocumentKey) -> Result<(), String> {
        unreachable!()
    }
    fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
        Ok(())
    }
}
fn window(host: &Arc<Host>, runs: &Runs, command: &str) -> Session<Sidebar> {
    let mut app = model(host);
    let seen = runs.clone();
    app.terminal.launch = Some(Box::new(move |loc| {
        seen.borrow_mut().push(loc);
        Box::new(Fake)
    }));
    app.threads
        .get_mut(&app.current)
        .unwrap()
        .reply
        .place_on(folder("worktree"), Some("feature".into()));
    app.panel.scripts.restore(Some(serde_json::from_value(serde_json::json!({
        "":[{"id":"global","name":"Lint","command":"check","shortcut":"mod+alt+shift+8"}],
        (folder("project")):[{"id":"local","name":"Build","command":command,"stop_on_settle":true}],
        (folder("other")):[{"id":"different","name":"Other","command":"wrong"}]
    })).unwrap()),None);
    app.panel.scripts.preferred =
        Some(Arc::new([(folder("project"), "removed".to_owned())].into()));
    Session::new(app, 820., 720.)
}

#[test]
fn thread_details_scripts_pick_runs_once_in_the_registered_checkout_and_remembers_the_preference() {
    let host = Arc::new(Host::default());
    let runs = Runs::default();
    let mut ui = window(&host, &runs, "build");
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-run-script").unwrap().control.name(),
        "Run Build"
    );
    assert!(ui.input("detail-script-picker", Input::Activate));
    assert_eq!(ui.take_focus(), Some("detail-script-options"));
    assert!(ui.input("detail-script-options", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("detail-script-picker"));
    assert!(ui.input("detail-script-picker", Input::Activate));
    let id = row(&ui, "detail-script-options");
    assert!(ui.input("detail-script-options", Input::Open(id)));
    assert!(runs.borrow().is_empty());
    run(&mut ui, "project-script");
    assert_eq!(host.verified.load(Ordering::Relaxed), 1);
    assert_eq!(ui.take_focus(), Some("terminal"));
    assert!(ui.input("terminal-new", Input::Activate));
    let launches = runs.borrow();
    assert_eq!(launches.len(), 2);
    assert_eq!(launches[0].cwd.as_ref(), Some(&folder("worktree")));
    assert_eq!(launches[0].script.as_deref(), Some("check"));
    assert_eq!(launches[0].title.as_deref(), Some("Lint"));
    assert!(launches[1].script.is_none());
    assert_eq!(launches[1].cwd, launches[0].cwd);
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-run-script").unwrap().control.name(),
        "Run Lint"
    );
}

#[test]
fn thread_details_scripts_deny_untrusted_removed_stale_and_multiline_commands() {
    for scenario in ["untrusted", "removed", "stale", "multiline"] {
        let host = Arc::new(Host::default());
        let runs = Runs::default();
        let mut ui = window(
            &host,
            &runs,
            if scenario == "multiline" {
                "build\rcheck"
            } else {
                "build"
            },
        );
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.input("detail-run-script", Input::Activate));
        host.deny_project
            .store(scenario == "untrusted", Ordering::Relaxed);
        host.removed.store(scenario == "removed", Ordering::Relaxed);
        if scenario == "stale" {
            let done = job(&mut ui, "project-script").run().unwrap();
            ui.dispatch(Action::NewThread {
                inherit_project: true,
            });
            assert!(ui.complete(done));
        } else if scenario == "multiline" {
            assert!(!ui
                .take_requests()
                .iter()
                .any(|j| j.key() == Some("project-script")));
        } else {
            run(&mut ui, "project-script");
            assert!(ui.node("notice").is_some());
        }
        assert!(runs.borrow().is_empty(), "{scenario}");
    }
}

#[test]
fn thread_details_scripts_shortcuts_check_trust_and_use_the_same_runner() {
    let host = Arc::new(Host::default());
    let runs = Runs::default();
    let mut ui = window(&host, &runs, "build");
    assert!(ui.shortcut(Shortcut::character('8', true, true), Some("draft")));
    run(&mut ui, "project-script");
    assert_eq!(host.verified.load(Ordering::Relaxed), 1);
    assert_eq!(runs.borrow()[0].script.as_deref(), Some("check"));
}

#[test]
fn thread_details_scripts_manage_only_local_commands_and_confirm_deletion() {
    let runs = Runs::default();
    let mut ui = window(&Arc::new(Host::default()), &runs, "build");
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-script-picker", Input::Activate));
    let peel::Control::List { rows, .. } = &ui.node("detail-script-options").unwrap().control
    else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    let id = rows.items()[1].id;
    assert!(ui.input("detail-script-options", Input::Open(id)));
    let id = row(&ui, "script-list");
    assert!(ui.input("script-list", Input::Open(id)));
    for shortcut in ["x", "mod+alt+shift+8"] {
        assert!(ui.input("script-shortcut", Input::Edit(shortcut.into())));
        assert!(ui.input("script-save", Input::Activate));
        assert!(ui.node("script-error").is_some());
    }
    assert!(ui.input("script-shortcut", Input::Edit(String::new())));
    assert!(ui.input("script-name", Input::Edit("Changed".into())));
    assert!(ui.input("script-create", Input::Activate));
    assert!(ui.input("script-setup", Input::Activate));
    assert!(ui.input("script-save", Input::Activate));
    let script = &ui.model().panel.scripts.book.as_ref().unwrap()[&folder("project")][0];
    assert_eq!(script.name, "Changed");
    assert!(script.lifecycle.stop_on_settle);
    assert!(script.setup_step().is_some());
    let id = row(&ui, "script-list");
    assert!(ui.input("script-list", Input::Open(id)));
    assert!(ui.input("script-delete", Input::Activate));
    assert_eq!(
        ui.node("script-delete").unwrap().control.name(),
        "Confirm delete"
    );
    assert!(ui.input("script-delete", Input::Activate));
    assert!(ui.input("script-close", Input::Activate));
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-run-script").unwrap().control.name(),
        "Run Lint"
    );
    assert!(runs.borrow().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn thread_details_scripts_open_only_opted_in_previews_and_honor_the_browser_preference() {
    for (opt_in, suppressed) in [(true, true), (true, false), (false, false)] {
        let mut app = model(&Arc::new(Host::default()));
        app.terminal.launch = Some(Box::new(|_| Box::new(Fake)));
        app.panel.scripts.suppress_preview = suppressed;
        app.panel.scripts.restore(Some(serde_json::from_value(serde_json::json!({
            (folder("project")):[{"id":"dev","name":"Dev","command":"run","preview_url":"http://localhost:3000","auto_open_preview":opt_in}]
        })).unwrap()),None);
        let mut ui = Session::new(app, 1280., 740.);
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.input("detail-run-script", Input::Activate));
        run(&mut ui, "project-script");
        assert_eq!(ui.model().panel.preview_open(), opt_in && !suppressed);
    }
}

#[test]
fn thread_details_scripts_stop_owned_tabs_on_settle_but_keep_new_shells() {
    let host = Arc::new(Host::default());
    let runs = Runs::default();
    let mut ui = window(&host, &runs, "build");
    let owner = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-run-script", Input::Activate));
    run(&mut ui, "project-script");
    assert!(ui.input("terminal-new", Input::Activate));
    assert!(ui.node("terminal-before").is_some());
    ui.dispatch(crate::shelf::command(owner, "settle"));
    assert!(
        ui.node("terminal-before").is_none(),
        "settling left the owned script running"
    );
    assert!(ui.node("terminal-close").is_some());
    assert!(ui.node("terminal-after").is_none());
    assert_eq!(runs.borrow().len(), 2);
}

#[test]
fn thread_details_scripts_worktree_creation_launches_only_nonblocking_hooks_in_background() {
    let host = Arc::new(Host::default());
    let mut app = model(&host);
    let runs = Runs::default();
    let seen = runs.clone();
    app.terminal.launch = Some(Box::new(move |location| {
        seen.borrow_mut().push(location);
        Box::new(Fake)
    }));
    app.panel.scripts.restore(Some(serde_json::from_value(serde_json::json!({
        "":[{"id":"deps","name":"Setup","command":"install","run_on_worktree_create":true,"wait_for_setup":true},
            {"id":"watch","name":"Watch","command":"watch","run_on_worktree_create":true,"stop_on_settle":true}],
        (folder("project")):[{"id":"dev","name":"Dev","command":"dev","run_on_worktree_create":true}],
        (folder("other")):[{"id":"other","name":"Other","command":"other","run_on_worktree_create":true}]
    })).unwrap()),None);
    let mut ui = Session::new(app, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("test".into())));
    assert!(ui.input("send", Input::Activate));
    run(&mut ui, "worktree-place");
    assert_eq!(
        ui.model().threads[&ui.model().current].reply.project_path(),
        folder("worktree")
    );
    let verification = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some("project-hook"))
        .expect("new worktree skipped the background script check");
    assert!(runs.borrow().is_empty());
    assert!(ui.complete(verification.run().unwrap()));
    let launches = runs.borrow();
    assert_eq!(
        launches
            .iter()
            .filter_map(|l| l.script.as_deref())
            .collect::<Vec<_>>(),
        ["watch", "dev"]
    );
    assert!(launches
        .iter()
        .all(|l| l.cwd.as_ref() == Some(&folder("worktree"))));
    assert!(ui.node("terminal").is_none());
    assert_ne!(ui.take_focus(), Some("terminal"));
}

#[test]
fn thread_details_scripts_reading_an_overdue_thread_settles_it_and_runs_once() {
    let host = Arc::new(Host::default());
    let mut app = model(&host);
    let runs = Runs::default();
    let seen = runs.clone();
    app.terminal.launch = Some(Box::new(move |loc| {
        seen.borrow_mut().push(loc);
        Box::new(Fake)
    }));
    app.panel.scripts.restore(Some(serde_json::from_value(serde_json::json!({
        (folder("project")):[{"id":"tidy","name":"Tidy","command":"tidy","run_on_settle":true}]
    })).unwrap()),None);
    let id = app.current.clone();
    let thread = app.threads.get_mut(&id).unwrap();
    let key = thread.key;
    thread.updated_at_ms = 1;
    app.panel.lifecycle = Some(crate::panel::lifecycle::State::restore(
        &bruhs_models::logic::desktop_store::Object::parse("{}").unwrap(),
        true,
    ));
    app.unread.insert(id.clone());
    app.refresh_shelves();
    let mut ui = Session::new(app, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    let next = ui.model().threads[&ui.model().current].key;
    assert_ne!(key, next);
    assert!(!ui
        .take_requests()
        .iter()
        .any(|r| r.key() == Some("project-hook")));
    ui.dispatch(Action::Open(key));
    assert!(
        ui.model().groups.settled.contains(&id),
        "reading an overdue thread left it outside Settled"
    );
    run(&mut ui, "project-hook");
    ui.dispatch(Action::Open(next));
    ui.dispatch(Action::Open(key));
    assert!(!ui
        .take_requests()
        .iter()
        .any(|r| r.key() == Some("project-hook")));
    assert_eq!(runs.borrow().len(), 1);
}

fn lifecycle_app(host: &Arc<Host>, runs: &Runs, owner: bool) -> Sidebar {
    let mut app = model(host);
    let seen = runs.clone();
    app.terminal.launch = Some(Box::new(move |loc| {
        seen.borrow_mut().push(loc);
        Box::new(Fake)
    }));
    app.panel.lifecycle = Some(crate::panel::lifecycle::State::restore(
        &bruhs_models::logic::desktop_store::Object::parse("{}").unwrap(),
        owner,
    ));
    app.panel.scripts.restore(Some(serde_json::from_value(serde_json::json!({
        "":[{"id":"log","name":"Log","command":"log","run_on_settle":true}],
        (folder("project")):[
            {"id":"tidy","name":"Tidy","command":"tidy","run_on_settle":true,"stop_on_settle":true},
            {"id":"broken","name":"Broken","command":"one\ntwo","run_on_settle":true}],
        (folder("other")):[{"id":"other","name":"Other","command":"wrong","run_on_settle":true}]
    })).unwrap()),None);
    app
}

#[test]
fn thread_details_scripts_idle_deadline_runs_once_and_restored_settled_history_is_silent() {
    for restored in [true, false] {
        let host = Arc::new(Host::default());
        let runs = Runs::default();
        let mut app = lifecycle_app(&host, &runs, true);
        let id = app.current.clone();
        let thread = app.threads.get_mut(&id).unwrap();
        thread.updated_at_ms = 1;
        app.now = bruhs_models::EpochMs::saturating_from_i64(if restored {
            90_000_000
        } else {
            80_000_000
        });
        app.refresh_shelves();
        let mut ui = Session::new(app, 1280., 740.);
        let jobs = ui.take_requests();
        assert!(!jobs.iter().any(|r| r.key() == Some("project-hook")));
        let deadline = jobs
            .into_iter()
            .find(|r| r.key() == Some("project-script-idle"));
        if restored {
            assert!(deadline.is_none());
            ui.dispatch(Action::NewThread {
                inherit_project: true,
            });
            assert!(!ui
                .take_requests()
                .iter()
                .any(|r| r.key() == Some("project-hook")));
            assert!(runs.borrow().is_empty());
        } else {
            let due = deadline.expect("a single wakeup for the upcoming idle transition");
            assert!(ui.complete(due.run().unwrap()));
            assert!(ui.model().groups.settled.contains(&id));
            run(&mut ui, "project-hook");
            assert_eq!(runs.borrow().len(), 2);
            assert!(ui.node("terminal").is_none());
            assert!(!ui
                .take_requests()
                .iter()
                .any(|r| matches!(r.key(), Some("project-hook" | "project-script-idle"))));
        }
    }
}

#[test]
fn thread_details_scripts_settlement_preserves_owner_across_thread_switches_and_checks_trust() {
    for deny in [false, true] {
        let host = Arc::new(Host::default());
        let runs = Runs::default();
        let mut app = lifecycle_app(&host, &runs, true);
        let first = app.threads.get_mut(&app.current).unwrap();
        first
            .reply
            .place_on(folder("worktree"), Some("feature".into()));
        let key = first.key;
        let mut ui = Session::new(app, 1280., 740.);
        ui.dispatch(crate::shelf::command(key, "settle"));
        let pending = job(&mut ui, "project-hook");
        ui.dispatch(Action::NewThread {
            inherit_project: true,
        });
        let second = ui.model().threads[&ui.model().current].key;
        assert_ne!(key, second);
        assert!(ui.input("draft", Input::Edit("still here".into())));
        host.deny_project.store(deny, Ordering::Relaxed);
        assert!(ui.complete(pending.run().unwrap()));
        let started = runs.borrow();
        assert_eq!(ui.model().threads[&ui.model().current].draft, "still here");
        assert_eq!(started.len(), if deny { 0 } else { 2 });
        if !deny {
            assert_eq!(host.verified.load(Ordering::Relaxed), 1);
            assert_eq!(started[0].script.as_deref(), Some("log"));
            assert_eq!(started[1].script.as_deref(), Some("tidy"));
            assert!(started
                .iter()
                .all(|loc| loc.cwd.as_ref() == Some(&folder("worktree"))));
        }
        assert!(ui.node("terminal").is_none());
    }
}

#[test]
fn thread_details_scripts_settle_cancels_an_owned_pending_start_and_never_runs_from_a_mirror() {
    let host = Arc::new(Host::default());
    let runs = Runs::default();
    let mut ui = window(&host, &runs, "watch");
    let key = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-run-script", Input::Activate));
    let ready = job(&mut ui, "project-script").run().unwrap();
    ui.dispatch(crate::shelf::command(key, "settle"));
    assert!(ui.complete(ready));
    assert!(runs.borrow().is_empty());
    let mut ui = Session::new(lifecycle_app(&host, &runs, false), 1280., 740.);
    let key = ui.model().threads[&ui.model().current].key;
    ui.dispatch(crate::shelf::command(key, "settle"));
    assert!(!ui
        .take_requests()
        .iter()
        .any(|r| matches!(r.key(), Some("project-hook" | "project-script-idle"))));
}

#[test]
fn thread_details_scripts_a_closed_pull_triggers_one_batch_for_its_background_thread() {
    let host = Arc::new(Host::default());
    let runs = Runs::default();
    let mut app = lifecycle_app(&host, &runs, true);
    let id = app.current.clone();
    app.threads
        .get_mut(&id)
        .unwrap()
        .reply
        .record_branch("main");
    host.closed_review.store(true, Ordering::Relaxed);
    let lookup = crate::panel::lifecycle::Check::active(&app, "main")
        .lookup(app.thread_checkout(&id), host.as_ref());
    let answer = Action::Panel(crate::panel::Event::PullsChecked(vec![lookup].into()));
    let mut ui = Session::new(app, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.dispatch(answer.clone());
    assert!(ui.model().threads[&id].shelf.settled);
    run(&mut ui, "project-hook");
    ui.dispatch(answer);
    assert!(!ui
        .take_requests()
        .iter()
        .any(|r| r.key() == Some("project-hook")));
    assert_eq!(runs.borrow().len(), 2);
    assert!(ui.node("terminal").is_none());
}

fn settings_view(ui: &mut Session<Sidebar>) {
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-projects", Input::Activate));
    assert!(ui.input("settings-project-list", Input::Open(0)));
}

#[test]
fn settings_projects_use_the_registered_worktree_for_scripts_and_new_shells() {
    for mode in ["terminal", "local", "environment"] {
        let runs = Runs::default();
        let host = Arc::new(Host::default());
        let mut ui = window(&host, &runs, "echo local");
        settings_view(&mut ui);
        if mode == "environment" && !cfg!(target_os = "macos") {
            let id = row(&ui, "settings-project-actions") + 1;
            assert!(ui.input("settings-project-actions", Input::Open(id)));
            assert!(ui.node("settings-project-edit").is_none());
        }
        let key = if mode == "terminal" {
            "settings-project-terminal"
        } else if mode == "environment" && cfg!(target_os = "macos") {
            assert!(ui.node("settings-environment-edit").is_none());
            "settings-environment-run"
        } else {
            "settings-project-run"
        };
        assert!(ui.input(key, Input::Activate));
        assert!(runs.borrow().is_empty());
        assert!(!ui.input(key, Input::Activate));
        run(&mut ui, "settings-verify-checkout");
        assert_eq!(host.verified.load(Ordering::Relaxed), 1);
        assert_eq!(runs.borrow().len(), 1);
        let log = runs.borrow();
        assert_eq!(log[0].cwd.as_ref(), Some(&folder("worktree")));
        assert_eq!(
            log[0].script.as_deref(),
            match mode {
                "terminal" => None,
                "environment" => Some("check"),
                _ => Some("echo local"),
            }
        );
        assert_eq!(ui.take_focus(), Some("terminal"));
    }
}

#[test]
fn settings_projects_cancel_untrusted_removed_stale_and_malformed_launches() {
    for scenario in ["back", "leave", "untrusted", "removed", "multiline"] {
        let runs = Runs::default();
        let host = Arc::new(Host::default());
        let mut ui = window(
            &host,
            &runs,
            if scenario == "multiline" {
                "echo a\necho b"
            } else {
                "echo local"
            },
        );
        settings_view(&mut ui);
        assert!(ui.input("settings-project-run", Input::Activate));
        host.deny_project
            .store(scenario == "untrusted", Ordering::Relaxed);
        host.removed.store(scenario == "removed", Ordering::Relaxed);
        match scenario {
            "multiline" => assert!(!ui
                .take_requests()
                .iter()
                .any(|r| r.key() == Some("settings-verify-checkout"))),
            "back" | "leave" => {
                let done = job(&mut ui, "settings-verify-checkout").run().unwrap();
                if scenario == "back" {
                    assert!(ui.dismiss_dialog());
                } else {
                    assert!(ui.input("settings-appearance", Input::Activate));
                }
                ui.complete(done);
            }
            _ => run(&mut ui, "settings-verify-checkout"),
        }
        assert!(runs.borrow().is_empty(), "{scenario}");
    }
}
