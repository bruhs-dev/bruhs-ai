use super::*;

mod branches;
mod titles;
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

#[test]
fn a_projects_worktree_overrides_shape_the_worktree_it_creates() {
    let (mut model, _log, calls) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    model.live.as_mut().unwrap().places.projects.insert(
        ROOT.into(),
        crate::chat::placement::ProjectDefaults {
            start_from_remote: Some(true),
            branch_prefix: Some("team/".into()),
            ..Default::default()
        },
    );
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    let created = calls.lock().unwrap().created.clone();
    assert_eq!(created.len(), 1);
    assert!(created[0].prefs.start_from_remote);
    assert_eq!(created[0].naming.prefix, "team/");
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
fn deleting_an_archived_worktree_thread_cleans_it_up_behind_a_danger_delete() {
    let (mut model, _, calls) = model(None, Ok(()));
    model.dock.code.worktrees.cleanup_deleted = true;
    let id = model.current.clone();
    let thread = model.threads.get_mut(&id).unwrap();
    thread.reply.place_on(TREE.into(), Some("bruhs/fix".into()));
    let key = thread.key;
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::Archive(crate::archive::Event::Store(key)));
    assert!(ui.model().archive.threads.contains_key(&id));
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    if ui.node("settings-search").is_none() {
        assert!(ui.input("settings-show-search", Input::Activate));
    }
    assert!(ui.input("settings-search", Input::Edit("restore".into())));
    assert!(ui.input("settings-search", Input::Activate));
    let Control::List { rows, .. } = &ui.node("archive-list").unwrap().control else {
        panic!("archive list");
    };
    assert_eq!(
        rows.danger_ink("delete"),
        Some(crate::appearance::danger_menu())
    );
    assert_eq!(rows.danger_ink("restore"), None);
    assert!(ui.input("archive-list", Input::ContextMenu(key, "delete")));
    let confirm = ui
        .backgrounds()
        .iter()
        .find(|fill| fill.bounds == ui.node("archive-confirm").unwrap().bounds)
        .map(|fill| fill.color);
    assert_eq!(
        confirm,
        Some(peel::Rgb::from_hex(0xbf2a23)),
        "Delete is the danger button"
    );
    assert!(ui.input("archive-confirm", Input::Activate));
    assert!(!ui.model().archive.threads.contains_key(&id));
    let captured = calls.lock().unwrap().captured.clone();
    assert_eq!(
        captured
            .iter()
            .map(|r| (&r.path, &r.branch))
            .collect::<Vec<_>>(),
        [(&PathBuf::from(TREE), &"bruhs/fix".to_owned())]
    );
}

#[test]
fn archived_worktree_cleanup_skips_pending_decisions_and_queued_prompts() {
    use serde_json::json;

    let (initial, _, calls) = model(None, Ok(()));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let archived = |id: &str| {
        let tree = format!("/worktrees/app/{id}");
        json!({"thread": {
            "id": id, "title": id, "project_name": "App", "project_path": tree,
            "project_settings_root": ROOT, "worktree_path": tree, "branch": format!("bruhs/{id}"),
            "model_id": "codex/test", "messages": []
        }})
    };
    let mut busy = archived("busy");
    busy["thread"]["cleanup_busy"] = json!(true);
    let mut queued = archived("queued");
    queued["thread"]["prompt_queue"] = json!([{
        "id": "next", "thread_id": "queued", "text": "check the fix", "at_ms": 1
    }]);
    let saved = json!({
        "cleanup_deleted_worktrees": true,
        "threads": [{"id": "current", "title": "Current", "project_name": "App",
            "project_path": ROOT, "model_id": "codex/test", "messages": []}],
        "archived_threads": [busy, queued, archived("idle")]
    });
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let sidebar = recovery::open_store(initial, dir.path(), &path).unwrap();
    let queued_key = sidebar.archive.threads["queued"].key;
    assert!(sidebar.live.as_ref().unwrap().conversations[&queued_key]
        .queue
        .has_for("queued"));
    let mut ui = Session::new(sidebar, 1280., 740.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-archived", Input::Activate));
    for id in ["idle", "busy", "queued"] {
        let key = ui.model().archive.threads[id].key;
        assert!(ui.input("archive-list", Input::ContextMenu(key, "delete")));
        assert!(ui.input("archive-confirm", Input::Activate));
        assert!(!ui.model().archive.threads.contains_key(id));
    }
    let captured = calls.lock().unwrap().captured.clone();
    assert_eq!(
        captured
            .iter()
            .map(|r| r.thread_id.as_str())
            .collect::<Vec<_>>(),
        ["idle"],
        "only the idle archived worktree should reach cleanup"
    );
    assert_eq!(captured[0].path, Path::new("/worktrees/app/idle"));
}

#[test]
fn worktree_cleanup_checks_the_deleted_threads_permission_even_when_idle() {
    struct Cleanup(Sidebar);

    impl App for Cleanup {
        type Action = Action;

        fn start(&mut self, cx: &mut Context<Action>) {
            let sidebar = &mut self.0;
            let key = sidebar.insert_thread(
                sidebar.threads[&sidebar.current].project,
                crate::ThreadStart::Placeholder,
                sidebar.models.initial.clone(),
                cx,
            );
            let id = sidebar.id(key).to_owned();
            let mut thread = sidebar.threads.remove(&id).unwrap();
            thread.reply.place_on(TREE.into(), Some("bruhs/fix".into()));
            let live = sidebar.live.as_mut().unwrap();
            let permission = Permission::new(
                "approval".into(),
                "Read",
                &serde_json::json!({"file_path": "src/main.rs"}),
                |_| std::future::ready(true),
            );
            live.conversations
                .entry(key)
                .or_default()
                .request(key, permission, cx);
            assert!(!live.working(key));
            assert!(live.waiting(key));
            sidebar.clean_deleted(&id, &thread, cx);
        }

        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            self.0.update(action, cx);
        }

        fn view(&self) -> View<Action> {
            peel::label("cleanup", "Cleanup")
        }
    }

    let (mut sidebar, _, calls) = model(None, Ok(()));
    sidebar.dock.code.worktrees.cleanup_deleted = true;
    let ui = Session::new(Cleanup(sidebar), 1280., 740.);
    assert!(
        calls.lock().unwrap().captured.is_empty(),
        "a pending permission must protect its worktree"
    );
    let live = ui.model().0.live.as_ref().unwrap();
    assert!(live.places.cleanup.pending.is_empty());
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

type Replies = Arc<Mutex<Vec<bruhs_models::thread_link::ThreadReply>>>;

fn message(
    ui: &mut Session<Sidebar>,
    caller: &Rc<RefCell<Producer>>,
    thread_id: Option<String>,
    wait: bool,
) -> Replies {
    assert_eq!(
        caller.borrow().request.thread_access,
        bruhs_models::thread_link::ThreadAccess::Message,
        "the sender must launch with messaging enabled"
    );
    let replies = Replies::default();
    let sink = replies.clone();
    let operation = bruhs_models::thread_link::ThreadOperation::Message {
        thread_id,
        title: Some("Helper".into()),
        message: "Check the tests".into(),
        wait,
        role: None,
    };
    caller
        .borrow_mut()
        .send(Event::Threads(ThreadCall::new(operation, move |reply| {
            sink.lock().unwrap().push(reply);
        })));
    ui.poll_local(|| {});
    replies
}

fn placed_sender(ui: &mut Session<Sidebar>) -> u64 {
    run(ui, "worktree-repo-defaults");
    let key = ui.model().threads[&ui.model().current].key;
    ui.dispatch(Action::Messaging(key));
    send(ui, "fix the login");
    run(ui, "worktree-place");
    assert_eq!(
        ui.model().threads[&ui.model().current].access,
        bruhs_models::thread_link::ThreadAccess::Message
    );
    key
}

#[test]
fn an_agent_started_thread_runs_in_its_senders_worktree() {
    let (model, log, calls) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let mut ui = Session::new(model, 1280., 740.);
    placed_sender(&mut ui);
    let caller = log.borrow()[0].clone();
    let replies = message(&mut ui, &caller, None, false);
    let text = replies.lock().unwrap()[0].text.clone();
    assert!(text.starts_with("Started a new thread"), "{text}");
    assert_eq!(log.borrow().len(), 2);
    assert_eq!(
        log.borrow()[1].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
    let helper = ui
        .model()
        .threads
        .values()
        .find(|t| t.title == "Helper")
        .unwrap();
    let place = helper.reply.place();
    assert!(place.locked);
    assert_eq!(place.worktree.as_deref(), Some(TREE));
    assert_eq!(helper.reply.project_path(), TREE);
    assert_eq!(helper.reply.settings_path(), ROOT);
    assert_eq!(helper.reply.branch(), Some("bruhs/fix-login"));
    assert_eq!(calls.lock().unwrap().created.len(), 1);
}

#[test]
fn a_message_to_an_unplaced_idle_thread_places_it_before_the_turn() {
    let (model, log, calls) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let recipient = model.current.clone();
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    placed_sender(&mut ui);
    let caller = log.borrow()[0].clone();
    let replies = message(&mut ui, &caller, Some(recipient.clone()), false);
    let text = replies.lock().unwrap()[0].text.clone();
    assert!(text.contains("running now"), "{text}");
    assert_eq!(log.borrow().len(), 1, "the message waits for its worktree");
    run(&mut ui, "worktree-place");
    assert_eq!(calls.lock().unwrap().created.len(), 2);
    let turn = log.borrow()[1].clone();
    assert_eq!(turn.borrow().request.thread_id, recipient);
    assert_eq!(turn.borrow().request.project_path.as_deref(), Some(TREE));
    assert!(!turn.borrow().request.prompt.contains("awaiting your reply"));
    assert!(ui.model().threads[&recipient].reply.place().locked);
}

#[test]
fn a_waiting_sender_gets_the_reply_after_recipient_placement() {
    let (model, log, _) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let recipient = model.current.clone();
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    placed_sender(&mut ui);
    let caller = log.borrow()[0].clone();
    let replies = message(&mut ui, &caller, Some(recipient.clone()), true);
    assert!(
        replies.lock().unwrap().is_empty(),
        "recipient placement prematurely answered the waiting sender"
    );
    let queued = message(&mut ui, &caller, Some(recipient), true);
    assert!(queued.lock().unwrap()[0].text.contains("could not wait"));
    run(&mut ui, "worktree-place");
    assert!(replies.lock().unwrap().is_empty());
    let turn = log.borrow()[1].clone();
    assert!(turn.borrow().request.prompt.contains("awaiting your reply"));
    turn.borrow_mut().send(Event::Text("Tests passed".into()));
    ui.poll_local(|| {});
    assert!(replies.lock().unwrap().is_empty());
    deliver_done(&mut ui, &log, 1);
    assert_eq!(log.borrow().len(), 3);
    assert!(!log.borrow()[2]
        .borrow()
        .request
        .prompt
        .contains("awaiting your reply"));
    let reply = replies.lock().unwrap()[0].clone();
    assert!(
        reply.ok && reply.text.contains("Tests passed"),
        "{}",
        reply.text
    );
    deliver_done(&mut ui, &log, 2);
    assert_eq!(replies.lock().unwrap().len(), 1);
}

fn waiting_for_placement(create: Result<(), String>) -> (Session<Sidebar>, Log, Replies) {
    let (mut model, log, _) = model(Some(WorkspaceChoice::NewWorktree), create);
    model.folds.working = true;
    let recipient = model.current.clone();
    let mut ui = Session::new(model, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    choose(&mut ui, WorkspaceChoice::Checkout);
    ui.dispatch(Action::Messaging(
        ui.model().threads[&ui.model().current].key,
    ));
    send(&mut ui, "Review the changes");
    let caller = log.borrow()[0].clone();
    let replies = message(&mut ui, &caller, Some(recipient), true);
    assert!(replies.lock().unwrap().is_empty());
    (ui, log, replies)
}

#[test]
fn failed_recipient_placement_answers_the_sender_without_launching() {
    let (mut ui, log, replies) = waiting_for_placement(Err("Worktree setup failed".into()));
    run(&mut ui, "worktree-place");
    assert_eq!(log.borrow().len(), 1);
    let reply = replies.lock().unwrap()[0].clone();
    assert!(
        !reply.ok && reply.text.contains("Worktree setup failed"),
        "{}",
        reply.text
    );
    assert!(ui.input("threads", Input::Open(0)));
    assert!(shown(&ui).contains("Worktree setup failed"));
    choose(&mut ui, WorkspaceChoice::Checkout);
    send(&mut ui, "Try another task");
    deliver_done(&mut ui, &log, 1);
    assert_eq!(replies.lock().unwrap().len(), 1);
}

#[test]
fn a_rejected_placement_submission_releases_the_sender_before_the_old_job_returns() {
    let (mut ui, log, first) = waiting_for_placement(Ok(()));
    ui.dispatch(Action::Placement(crate::chat::placement::Event::Placed(
        0,
        Err("Placement cancelled".into()),
    )));
    assert!(first.lock().unwrap()[0]
        .text
        .contains("Placement cancelled"));
    let recipient = ui.model().id(0).to_owned();
    let caller = log.borrow()[0].clone();
    let replies = message(&mut ui, &caller, Some(recipient), true);
    let reply = replies.lock().unwrap()[0].clone();
    assert!(!reply.ok && reply.text.contains("Could not start worktree placement"));
    assert!(!ui.model().live.as_ref().unwrap().places.placing(0));
    run(&mut ui, "worktree-place");
    assert_eq!(log.borrow().len(), 1);
    assert_eq!(first.lock().unwrap().len(), 1);
    assert_eq!(replies.lock().unwrap().len(), 1);
}

#[test]
fn stopping_the_sender_during_placement_drops_its_wait() {
    let (mut ui, log, replies) = waiting_for_placement(Ok(()));
    assert!(ui.input("send", Input::Activate));
    assert!(log.borrow()[0].borrow().dropped);
    assert_eq!(Arc::strong_count(&replies), 1);
    run(&mut ui, "worktree-place");
    deliver_done(&mut ui, &log, 1);
    assert!(replies.lock().unwrap().is_empty());
}

#[test]
fn stopping_the_placed_recipient_answers_the_sender_once() {
    let (mut ui, log, replies) = waiting_for_placement(Ok(()));
    run(&mut ui, "worktree-place");
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui.input("send", Input::Activate));
    assert!(log.borrow()[1].borrow().dropped);
    let reply = replies.lock().unwrap()[0].clone();
    assert!(
        !reply.ok && reply.text.contains("stopped by the user"),
        "{}",
        reply.text
    );
    deliver_done(&mut ui, &log, 1);
    assert_eq!(replies.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_turn_after_placement_answers_the_sender() {
    let (mut ui, log, replies) = waiting_for_placement(Ok(()));
    run(&mut ui, "worktree-place");
    log.borrow()[1]
        .borrow_mut()
        .send(Event::Failed("Turn failed".into()));
    ui.poll_local(|| {});
    let reply = replies.lock().unwrap()[0].clone();
    assert!(
        !reply.ok && reply.text.contains("Turn failed"),
        "{}",
        reply.text
    );
}

#[test]
fn a_placing_thread_keeps_its_project_and_cannot_be_deleted() {
    let (model, log, _) = model(None, Ok(()));
    let id = model.current.clone();
    let mut ui = Session::new(model, 1280., 740.);
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    send(&mut ui, "try it");
    let key = ui.model().threads[&id].key;
    let live = ui.model().live.as_ref().unwrap();
    assert!(live.places.placing(key));
    assert!(!live.can_change_project(key));
    assert!(!live.can_archive(key));
    ui.dispatch(Action::Archive(crate::archive::Event::AskRemove(key)));
    ui.dispatch(Action::Archive(crate::archive::Event::Remove));
    assert!(ui.model().threads.contains_key(&id));
    run(&mut ui, "worktree-place");
    assert_eq!(
        log.borrow()[0].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
}

struct Diffs(Arc<Mutex<Vec<String>>>);

impl crate::panel::Backend for Diffs {
    fn read(&self, root: &str, request: crate::panel::Read) -> Result<crate::panel::Page, String> {
        assert!(matches!(request, crate::panel::Read::Diff { .. }));
        self.0.lock().unwrap().push(root.into());
        Ok(crate::panel::Page::Diff {
            body: String::new(),
            files: 0,
            truncated: false,
        })
    }
    fn tasks(
        &self,
        _: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::panel::Snapshot>>> {
        Box::pin(std::future::pending())
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        panic!("unexpected stop")
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        panic!("unexpected dismissal")
    }
}

#[test]
fn the_diff_panel_reads_the_threads_worktree() {
    let (mut model, log, _) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let roots = Arc::new(Mutex::new(Vec::new()));
    model.panel.service = Some(Arc::new(Diffs(roots.clone())));
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    deliver_done(&mut ui, &log, 0);
    assert!(ui.input("panel-toggle", Input::Activate));
    assert!(ui.input("panel-diff", Input::Activate));
    run(&mut ui, "panel-read");
    assert_eq!(*roots.lock().unwrap(), vec![TREE.to_owned()]);
}

mod scope;

#[cfg(unix)]
#[test]
fn question_file_preview_verifies_the_worktree_and_rechecks_trust_on_refresh() {
    use bruhs_models::workspace_trust::WorkspaceTrustStatus;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Viewer;

    impl crate::panel::Backend for Viewer {
        fn read(
            &self,
            root: &str,
            request: crate::panel::Read,
        ) -> Result<crate::panel::Page, String> {
            let body = match request {
                crate::panel::Read::File(path) => format!("{root}/{path}"),
                _ => panic!("unexpected project read"),
            };
            Ok(crate::panel::Page::Source {
                body,
                note: String::new(),
            })
        }

        fn tasks(
            &self,
            _: Option<u64>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::panel::Snapshot>>> {
            unreachable!()
        }

        fn stop(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }

        fn dismiss(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }
    }

    struct Trust(Arc<AtomicBool>);
    impl WorkspaceTrustHost for Trust {
        fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
            WorkspaceTrustStatus {
                path: path.to_str().unwrap().into(),
                trusted: self.0.load(Ordering::Relaxed),
                ..Default::default()
            }
        }
        fn trust(&self, _: &Path) -> Result<WorkspaceTrustStatus, String> {
            unreachable!()
        }
        fn trusted(&self) -> Result<Vec<String>, String> {
            unreachable!()
        }
        fn revoke(&self, _: &str) -> Result<Vec<String>, String> {
            unreachable!()
        }
    }

    let (mut model, log, calls) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let trusted = Arc::new(AtomicBool::new(true));
    model.trust.host = Some(Arc::new(Trust(trusted.clone())));
    model.panel.service = Some(Arc::new(Viewer));
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    send(&mut ui, "Read these");
    run(&mut ui, "worktree-place");
    log.borrow()[0].borrow_mut().send(Event::Files(vec![
        UploadedFile {
            name: "file.rs".into(),
            path: "src/file.rs".into(),
        },
        UploadedFile {
            name: "other.rs".into(),
            path: format!("{ROOT}/src/other.rs"),
        },
    ]));
    ui.poll_local(|| {});
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("expected transcript")
    };
    let link = |name: &str| {
        actions
            .iter()
            .find(|a| a.name == name)
            .expect("missing worktree file action")
            .id()
    };
    let id = link("Open file.rs");
    let other = link("Open other.rs");
    assert!(ui.input("reply", Input::Open(id)));
    run(&mut ui, "panel-read");
    let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
        panic!("expected source")
    };
    assert_eq!(text.text(), format!("{TREE}/src/file.rs"));
    assert_eq!(
        calls.lock().unwrap().reused,
        [(PathBuf::from(ROOT), PathBuf::from(TREE))]
    );
    assert!(ui.input("reply", Input::Open(other)));
    run(&mut ui, "panel-read");
    assert!(ui.node("panel-error").is_some());
    assert!(ui.input("reply", Input::Open(id)));
    run(&mut ui, "panel-read");
    trusted.store(false, Ordering::Relaxed);
    assert!(ui.input("panel-refresh", Input::Activate));
    run(&mut ui, "panel-read");
    assert!(ui
        .node("panel-error")
        .unwrap()
        .control
        .name()
        .contains("Trust"));
    assert!(ui.node("panel-content").is_none());
}

#[test]
fn worktree_branch_feedback_is_visible_until_dismissed() {
    let (model, log, _) = model(Some(WorkspaceChoice::NewWorktree), Ok(()));
    let mut ui = Session::new(model, 740., 620.);
    run(&mut ui, "worktree-repo-defaults");
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    let message = "Named the branch bruhs/fix-login.";
    assert_eq!(ui.take_announcements(), [message]);
    assert!(
        ui.node("notice")
            .is_some_and(|n| n.control.name() == message),
        "worktree branch feedback was only announced"
    );
    assert!(ui.input("dismiss-notice", Input::Activate));
    assert!(ui.node("notice").is_none());
    assert!(ui.node("working-status").is_some());
    assert!(ui.node("dismiss-notice").is_none());
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn a_failed_worktree_gets_a_title_without_starting_a_turn() {
    let (model, log, _) = model(None, Err("Worktree folder unavailable.".into()));
    let mut ui = Session::new(model, 1280., 740.);
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    let title = |ui: &Session<Sidebar>| ui.model().threads[&ui.model().current].title.clone();
    let line = "🌱".repeat(50);
    send(&mut ui, &format!("{line}\nKeep this detail in the chat"));
    assert_eq!(title(&ui), "New thread");
    run(&mut ui, "worktree-place");
    assert_eq!(
        title(&ui),
        format!("{}…", "🌱".repeat(48)),
        "failed placement lost the first prompt title"
    );
    assert!(log.borrow().is_empty());
    assert!(shown(&ui).contains("Worktree folder unavailable."));
}
