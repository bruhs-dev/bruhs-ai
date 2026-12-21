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
