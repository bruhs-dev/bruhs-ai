use super::*;
use crate::chat::placement::{cleanup, strip, Service};
use bruhs_models::{
    coordination::worktree::KeepWhen,
    logic::run_place::{RememberedWorktree, WorkspaceChoice},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const ROOT: &str = "/work/app";
const TREE: &str = "/worktrees/app/bruhs-1";

#[derive(Default)]
struct Calls {
    created: Vec<WorktreeRequest>,
    reused: Vec<(PathBuf, PathBuf)>,
    captured: Vec<cleanup::Request>,
    results: Vec<cleanup::Outcome>,
}

struct Host {
    repo: Option<WorkspaceChoice>,
    create: Result<(), String>,
    calls: Arc<Mutex<Calls>>,
}

impl WorktreeHost for Host {
    fn repo_placement(&self, _: &Path) -> Option<WorkspaceChoice> {
        self.repo
    }

    fn current_branch(&self, _: &Path) -> Option<String> {
        Some("main".into())
    }

    fn create(&self, request: &WorktreeRequest) -> Result<CreatedWorktree, String> {
        self.calls.lock().unwrap().created.push(request.clone());
        self.create.clone()?;
        Ok(CreatedWorktree {
            path: TREE.into(),
            branch: "bruhs/fix-login".into(),
            notice: Some("Named the branch bruhs/fix-login.".into()),
        })
    }

    fn reuse(&self, project: &Path, worktree: &Path) -> Result<Option<String>, String> {
        self.calls
            .lock()
            .unwrap()
            .reused
            .push((project.into(), worktree.into()));
        Ok(Some("bruhs/previous".into()))
    }

    fn capture_cleanup(&self, request: &cleanup::Request) -> Option<serde_json::Value> {
        self.calls.lock().unwrap().captured.push(request.clone());
        Some(serde_json::json!({ "path": request.path, "branch": request.branch }))
    }

    fn cleanup_results(&self) -> Vec<cleanup::Outcome> {
        std::mem::take(&mut self.calls.lock().unwrap().results)
    }
}

fn model(
    repo: Option<WorkspaceChoice>,
    create: Result<(), String>,
) -> (Sidebar, Log, Arc<Mutex<Calls>>) {
    let log = Log::default();
    let turns = log.clone();
    let mut model = build(
        "App".into(),
        Some(ROOT.into()),
        "codex/test".into(),
        Box::new(move |request| {
            let producer = Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }));
            turns.borrow_mut().push(producer.clone());
            Box::new(Stream(producer))
        }),
    );
    let calls = Arc::new(Mutex::new(Calls::default()));
    model.live.as_mut().unwrap().places.host = Some(Arc::new(Host {
        repo,
        create,
        calls: calls.clone(),
    }));
    (model, log, calls)
}

fn run(ui: &mut Session<Sidebar>, key: &str) {
    let job = ui
        .take_requests()
        .into_iter()
        .rfind(|request| request.key() == Some(key))
        .unwrap_or_else(|| panic!("no {key} job"));
    assert!(ui.complete(job.run().expect("live job")));
    ui.poll_local(|| {});
}

fn current(ui: &Session<Sidebar>, read: impl FnOnce(&Thread, &Service) -> String) -> String {
    let model = ui.model();
    read(
        &model.threads[&model.current],
        &model.live.as_ref().unwrap().places,
    )
}

fn chip(ui: &Session<Sidebar>) -> String {
    ui.node(strip::CHIP).unwrap().control.name().to_owned()
}

fn choose(ui: &mut Session<Sidebar>, choice: WorkspaceChoice) {
    assert!(ui.input(strip::CHIP, Input::Activate));
    assert_eq!(ui.take_focus(), Some(strip::MENU));
    assert!(ui.input(strip::MENU, Input::Open(strip::row_id(choice))));
    assert_eq!(ui.take_focus(), Some(strip::CHIP));
    assert!(ui.node(strip::MENU).is_none());
}

#[test]
fn a_checkout_send_locks_the_thread_and_runs_in_the_project() {
    let (model, log, calls) = model(None, Ok(()));
    let mut ui = Session::new(model, 1280., 740.);
    assert_eq!(ui.node("composer-project").unwrap().control.name(), "App");
    assert!(chip(&ui).contains("Current checkout"));
    send(&mut ui, "hello");
    assert_eq!(log.borrow().len(), 1, "a checkout send starts at once");
    assert_eq!(
        log.borrow()[0].borrow().request.project_path.as_deref(),
        Some(ROOT)
    );
    assert!(calls.lock().unwrap().created.is_empty());
    assert!(
        ui.node(strip::CHIP).is_none(),
        "a placed thread has no workspace chip"
    );
    assert_eq!(
        current(&ui, |t, _| t.reply.place().locked.to_string()),
        "true"
    );
}

#[test]
fn a_repository_default_of_worktree_creates_one_from_the_current_branch() {
    let (model, log, calls) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(chip(&ui).contains("New worktree"));
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    let created = calls.lock().unwrap().created.clone();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].project, Path::new(ROOT));
    assert_eq!(created[0].base, "main");
    assert!(created[0].identity.starts_with("bruhs/"));
    assert_eq!(created[0].prompt, "fix the login");
    assert_eq!(
        log.borrow()[0].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
    assert_eq!(
        ui.take_announcements(),
        vec!["Named the branch bruhs/fix-login.".to_owned()]
    );
    assert_eq!(
        ui.node("composer-worktree").unwrap().control.name(),
        "Worktree"
    );
    assert_eq!(
        ui.node("composer-branch").unwrap().control.name(),
        "bruhs/fix-login"
    );
    assert_eq!(current(&ui, |t, _| t.reply.settings_path().into()), ROOT);
    assert_eq!(
        current(&ui, |_, places| places
            .previous
            .as_ref()
            .unwrap()
            .path
            .clone()),
        TREE
    );
    deliver_done(&mut ui, &log, 0);
    send(&mut ui, "and the tests");
    assert_eq!(log.borrow().len(), 2, "later turns start without placing");
    assert_eq!(
        log.borrow()[1].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
    assert_eq!(calls.lock().unwrap().created.len(), 1);
}

fn deliver_done(ui: &mut Session<Sidebar>, log: &Log, turn: usize) {
    log.borrow()[turn].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
}

#[test]
fn the_menu_choice_wins_and_a_failed_worktree_shows_the_error_without_a_turn() {
    let (model, log, calls) = model(None, Err("Worktree folder unavailable.".into()));
    let mut ui = Session::new(model, 1280., 740.);
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    assert!(chip(&ui).contains("New worktree"));
    send(&mut ui, "try it");
    assert!(
        !ui.input("send", Input::Activate),
        "sends wait while placing"
    );
    run(&mut ui, "worktree-place");
    assert_eq!(calls.lock().unwrap().created.len(), 1);
    assert!(log.borrow().is_empty());
    assert!(shown(&ui).contains("Worktree folder unavailable."));
    assert!(shown(&ui).contains("try it"));
    assert!(
        chip(&ui).contains("New worktree"),
        "the thread still has no place"
    );
}

#[test]
fn the_previous_worktree_is_checked_and_reused() {
    let (mut model, log, calls) = model(None, Ok(()));
    model.live.as_mut().unwrap().places.previous = Some(RememberedWorktree {
        path: "/worktrees/app/old".into(),
        branch: "bruhs/old".into(),
        label: "App".into(),
    });
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input(strip::CHIP, Input::Activate));
    let Control::List { rows, .. } = &ui.node(strip::MENU).unwrap().control else {
        panic!("workspace menu")
    };
    let labels: Vec<_> = rows
        .items()
        .iter()
        .map(|item| item.label.to_string())
        .collect();
    assert_eq!(
        labels,
        ["Current checkout", "New worktree", "Previous worktree"]
    );
    assert!(ui.input(strip::MENU, Input::Cancel));
    assert!(ui.node(strip::MENU).is_none(), "Escape closes the menu");
    choose(&mut ui, WorkspaceChoice::PreviousWorktree);
    assert_eq!(
        ui.node("composer-branch").unwrap().control.name(),
        "bruhs/old"
    );
    send(&mut ui, "continue");
    run(&mut ui, "worktree-place");
    assert_eq!(
        calls.lock().unwrap().reused,
        vec![(PathBuf::from(ROOT), PathBuf::from("/worktrees/app/old"))]
    );
    let turn = log.borrow()[0].borrow().request.project_path.clone();
    assert_eq!(turn.as_deref(), Some("/worktrees/app/old"));
    assert_eq!(
        ui.node("composer-branch").unwrap().control.name(),
        "bruhs/previous"
    );
}

fn defaults(project: Option<WorkspaceChoice>) -> Session<Sidebar> {
    let (mut model, _, _) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let places = &mut model.live.as_mut().unwrap().places;
    places.run_choice = Some(WorkspaceChoice::Checkout);
    places.projects.entry(ROOT.into()).or_default().placement = project;
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    ui
}

#[test]
fn draft_then_project_then_environment_choose_the_placement() {
    let ui = defaults(None);
    assert!(
        chip(&ui).contains("Current checkout"),
        "the environment beats the repository"
    );
    let mut ui = defaults(Some(WorkspaceChoice::NewWorktree));
    assert!(
        chip(&ui).contains("New worktree"),
        "the project beats the environment"
    );
    choose(&mut ui, WorkspaceChoice::Checkout);
    assert!(
        chip(&ui).contains("Current checkout"),
        "the draft beats the project"
    );
    assert_eq!(
        current(&ui, |t, _| format!(
            "{:?}",
            t.reply.place().draft.as_ref().map(|d| d.choice)
        )),
        "Some(Checkout)"
    );
}

#[test]
fn the_shortcuts_open_the_menu_and_pick_the_previous_worktree() {
    let (model, _, _) = model(None, Ok(()));
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.shortcut(peel::Shortcut::character('x', true, false), None));
    assert!(ui.node(strip::MENU).is_some());
    assert!(ui.shortcut(peel::Shortcut::character('l', true, false), None));
    assert_eq!(
        ui.take_announcements(),
        vec!["No previous worktree".to_owned()]
    );
}

#[test]
fn deleting_a_worktree_thread_asks_the_host_to_clean_it_up() {
    let (mut model, _, calls) = model(None, Ok(()));
    model.dock.code.worktrees.cleanup_deleted = true;
    model.dock.code.worktrees.keep_when = KeepWhen::TrackedChanges;
    let id = model.current.clone();
    let thread = model.threads.get_mut(&id).unwrap();
    thread.reply.place_on(TREE.into(), Some("bruhs/fix".into()));
    let key = thread.key;
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::Archive(crate::archive::Event::AskRemove(key)));
    ui.dispatch(Action::Archive(crate::archive::Event::Remove));
    let captured = calls.lock().unwrap().captured.clone();
    assert_eq!(
        captured,
        vec![cleanup::Request {
            thread_id: id,
            path: TREE.into(),
            project: ROOT.into(),
            branch: "bruhs/fix".into(),
            keep_when: KeepWhen::TrackedChanges,
        }]
    );
    let saved = serde_json::json!({ "path": TREE, "branch": "bruhs/fix" });
    assert_eq!(
        current(&ui, |_, places| format!("{:?}", places.cleanup.pending)),
        format!("{:?}", vec![saved.clone()])
    );
    calls.lock().unwrap().results.push(cleanup::Outcome {
        request: saved,
        branch: "bruhs/fix".into(),
        message: "Removed the worktree.".into(),
        finished: true,
    });
    run(&mut ui, "worktree-cleanup-poll");
    run(&mut ui, "worktree-cleanup-results");
    assert_eq!(
        current(&ui, |_, places| places
            .cleanup
            .status
            .clone()
            .unwrap_or_default()),
        "bruhs/fix: Removed the worktree."
    );
    assert_eq!(
        current(&ui, |_, places| places.cleanup.pending.len().to_string()),
        "0"
    );
}

#[test]
fn the_account_check_keys_on_the_project_after_the_thread_moves_to_a_worktree() {
    let (mut model, log, _) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = seen.clone();
    model.live.as_mut().unwrap().account = Some(Account::new(move |target, _| {
        record.borrow_mut().push(target.project);
        std::future::ready(AccountStatus::Ready)
    }));
    let mut ui = Session::new(model, 1280., 740.);
    ui.poll_local(|| {});
    run(&mut ui, "worktree-repo-defaults");
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    assert_eq!(
        log.borrow()[0].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
    ui.dispatch(Action::Setup(SetupEvent::Start(AccountOperation::Initial)));
    ui.poll_local(|| {});
    assert_eq!(
        *seen.borrow(),
        vec![PathBuf::from(ROOT)],
        "the worktree keeps the project's account check"
    );
}

#[test]
fn a_folder_another_thread_uses_is_kept() {
    let (mut model, log, calls) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    model.dock.code.worktrees.cleanup_deleted = true;
    let first = model.threads[&model.current].key;
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    deliver_done(&mut ui, &log, 0);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    choose(&mut ui, WorkspaceChoice::PreviousWorktree);
    send(&mut ui, "keep going");
    run(&mut ui, "worktree-place");
    assert_eq!(
        log.borrow()[1].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
    ui.dispatch(Action::Archive(crate::archive::Event::AskRemove(first)));
    ui.dispatch(Action::Archive(crate::archive::Event::Remove));
    assert_eq!(ui.model().threads.len(), 1, "the first thread was deleted");
    assert!(calls.lock().unwrap().captured.is_empty());
    assert_eq!(
        current(&ui, |_, places| places
            .cleanup
            .status
            .clone()
            .unwrap_or_default()),
        "Another thread uses this folder. It was kept."
    );
}
