use super::*;
use bruhs_models::{
    logic::{
        context_chip::{ChipKind, ContextChip},
        run_place::WorkspaceChoice,
    },
    mobile::RESPONSE_BYTES,
};
use peel::Session;

struct Pending;

impl Turn for Pending {
    fn poll_event(&mut self, _: &mut task::Context<'_>) -> Poll<Event> {
        Poll::Pending
    }
}

struct Harness {
    app: Sidebar,
    exercise: fn(&mut Sidebar, &mut Context<Action>),
}

impl App for Harness {
    type Action = Action;

    fn start(&mut self, cx: &mut Context<Action>) {
        (self.exercise)(&mut self.app, cx);
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        self.app.update(action, cx);
    }

    fn view(&self) -> View<Action> {
        self.app.view()
    }
}

fn run(exercise: fn(&mut Sidebar, &mut Context<Action>)) -> (Session<Harness>, Vec<Request>) {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let recorded = requests.clone();
    let app = build(
        "Project".into(),
        Some(std::env::temp_dir().to_string_lossy().into_owned()),
        "codex/test".into(),
        Box::new(move |request| {
            recorded.borrow_mut().push(request);
            Box::new(Pending)
        }),
    );
    let session = Session::new(Harness { app, exercise }, 1280., 740.);
    let log = std::mem::take(&mut *requests.borrow_mut());
    (session, log)
}

#[test]
fn phone_prompt_targets_background_thread_without_using_desktop_context() {
    let (mut session, log) = run(|app, cx| {
        let id = app.current.clone();
        app.live.as_mut().unwrap().account =
            Some(Account::new(|_, _| std::future::pending::<AccountStatus>()));
        app.check_account(cx);
        app.setup_event(SetupEvent::Finished(AccountStatus::Ready.into()), cx);
        let thread = app.threads.get_mut(&id).unwrap();
        thread.draft = "@private".into();
        let chip = ContextChip {
            id: "local".into(),
            start: 0,
            end: 8,
            kind: ChipKind::File {
                path: "private".into(),
            },
        };
        thread.chips.push(chip.clone());
        let temp = bruhs_os::temp::tempdir().unwrap();
        let path = temp.path().join("local.txt");
        std::fs::write(&path, b"desktop only").unwrap();
        let store = FileStore::new(|_, _| panic!("unexpected upload"), |_| true);
        let files = serde_json::json!([{"name":"local.txt","path":path}]);
        thread.files =
            Attachments::restore(serde_json::from_value(files.clone()).unwrap(), Some(&store));
        assert!(thread.files.ready());
        app.new_thread(true, cx);
        let active = app.current.clone();
        assert_ne!(active, id);
        app.threads.get_mut(&active).unwrap().draft = "Current draft".into();
        cx.focus("threads");
        assert_eq!(
            app.phone_prompt(&id, "  Check this\nplease  ", cx),
            Ok(Dispatch::Applied)
        );
        assert_eq!(app.current, active);
        assert_eq!(app.threads[&active].draft, "Current draft");
        let thread = &app.threads[&id];
        assert_eq!(thread.draft, "@private");
        assert_eq!(thread.chips, [chip]);
        assert_eq!(serde_json::to_value(thread.files.save()).unwrap(), files);
        assert_eq!(thread.reply.phone_len(), 2);
        assert_eq!(app.threads[&active].reply.phone_len(), 0);
    });
    assert_eq!(session.take_focus(), Some("threads"));
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].thread_id, session.model().app.ids[0]);
    assert_eq!(log[0].prompt, "Check this\nplease");
    assert!(log[0].project_scoped && log[0].session.is_none() && log[0].retry_prompt.is_none());
}

#[test]
fn busy_and_held_phone_prompts_do_not_release_the_queue_or_replace_an_edit() {
    let (mut session, log) = run(|app, cx| {
        let id = app.current.clone();
        let key = app.threads[&id].key;
        assert_eq!(app.phone_prompt(&id, "first", cx), Ok(Dispatch::Applied));
        assert_eq!(app.phone_prompt(&id, "second", cx), Ok(Dispatch::Queued));
        app.threads.get_mut(&id).unwrap().draft = "Desktop draft".into();
        let row = app.live.as_ref().unwrap().last_queue_key;
        app.queue_command(QueueCommand::Edit(row), cx);
        assert_eq!(app.threads[&id].draft, "second");
        app.threads.get_mut(&id).unwrap().draft = "Private edit".into();
        app.receive(key, 1, Event::Blocked("Stopped".into()), cx);
        cx.focus("threads");
        assert_eq!(app.phone_prompt(&id, " third ", cx), Ok(Dispatch::Queued));
        let state = &app.live.as_ref().unwrap().conversations[&key];
        assert!(state.held && state.running.is_none() && state.editing());
        assert_eq!(state.saved_edit().unwrap().prior_draft, "Desktop draft");
        assert_eq!(app.threads[&id].draft, "Private edit");
        let queued = state.queue.for_thread(&id);
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0].text, "second");
        assert_eq!(queued[1].text, "third");
        assert!(queued.iter().all(|row| row.chips.is_empty()));
    });
    assert_eq!(session.take_focus(), Some("threads"));
    assert!(session.node("queued").is_some());
    assert_eq!(log.len(), 1);
}

#[test]
fn active_desktop_draft_survives_busy_phone_send_and_fifo_delivery() {
    let (_, log) = run(|app, cx| {
        let id = app.current.clone();
        let key = app.threads[&id].key;
        app.threads.get_mut(&id).unwrap().draft = "/model".into();
        assert_eq!(app.phone_prompt(&id, "first", cx), Ok(Dispatch::Applied));
        assert_eq!(app.phone_prompt(&id, "follow up", cx), Ok(Dispatch::Queued));
        app.receive(key, 1, Event::Done, cx);
        assert_eq!(app.threads[&id].draft, "/model");
        let state = &app.live.as_ref().unwrap().conversations[&key];
        assert!(state.running.is_some() && state.queue.is_empty());
    });
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].prompt, "first");
    assert_eq!(log[1].prompt, "follow up");
}

#[test]
fn invalid_ids_commands_and_oversize_phone_prompts_never_launch_or_queue() {
    let (_, log) = run(|app, cx| {
        let id = app.current.clone();
        for invalid in ["", "unknown", &Uuid::new_v4().to_string()] {
            assert!(app.phone_prompt(invalid, "check", cx).is_err());
        }
        for invalid in [
            "",
            "\n  ",
            "  /model",
            "/goal private",
            "/unknown",
            "invalid\0text",
            &"é".repeat(RESPONSE_BYTES / 2 + 1),
        ] {
            assert!(app.phone_prompt(&id, invalid, cx).is_err());
        }
        assert!(app.live.as_ref().unwrap().conversations.is_empty());
        app.threads.get_mut(&id).unwrap().project = None;
        assert!(app.phone_prompt(&id, "general", cx).is_err());
    });
    assert!(log.is_empty());
}

#[test]
fn phone_rejects_pending_setup_and_undisclosed_parent_or_imported_context() {
    let (_, log) = run(|app, cx| {
        let id = app.current.clone();
        let key = app.threads[&id].key;
        app.live.as_mut().unwrap().account =
            Some(Account::new(|_, _| std::future::pending::<AccountStatus>()));
        app.check_account(cx);
        assert!(app.phone_prompt(&id, "pending", cx).is_err());
        app.setup_event(SetupEvent::Finished(AccountStatus::Ready.into()), cx);
        app.setup_event(SetupEvent::Start(AccountOperation::Recheck), cx);
        assert!(app.phone_prompt(&id, "checking", cx).is_err());
        app.setup_event(SetupEvent::Finished(AccountStatus::Ready.into()), cx);
        let thread = app.threads.get_mut(&id).unwrap();
        thread.reply.begin("Earlier".into(), Vec::new());
        thread.reply.finish(false, None);
        let live = app.live.as_mut().unwrap();
        assert!(live.phone_ready(thread));
        live.conversations.entry(key).or_default().inherited = Some("Parent conversation".into());
        assert!(app.phone_prompt(&id, "side chat", cx).is_err());
        let state = app
            .live
            .as_mut()
            .unwrap()
            .conversations
            .get_mut(&key)
            .unwrap();
        state.inherited = None;
        state.import_history = true;
        assert!(app.phone_prompt(&id, "switched project", cx).is_err());
        let state = app
            .live
            .as_mut()
            .unwrap()
            .conversations
            .get_mut(&key)
            .unwrap();
        state.import_history = false;
        state.desktop_history = true;
        assert!(app.phone_prompt(&id, "imported", cx).is_err());
        assert_eq!(app.threads[&id].reply.phone_len(), 2);
        assert_eq!(app.live.as_ref().unwrap().phone_state(key), (true, 0));
    });
    assert!(log.is_empty());
}

struct Trees;

impl WorktreeHost for Trees {
    fn repo_placement(&self, _: &std::path::Path) -> Option<WorkspaceChoice> {
        Some(WorkspaceChoice::NewWorktree)
    }
    fn current_branch(&self, _: &std::path::Path) -> Option<String> {
        None
    }
    fn create(&self, _: &WorktreeRequest) -> Result<CreatedWorktree, String> {
        Err("unused".into())
    }
    fn reuse(&self, _: &std::path::Path, _: &std::path::Path) -> Result<Option<String>, String> {
        Err("unused".into())
    }
    fn capture_cleanup(&self, _: &CleanupRequest) -> Option<serde_json::Value> {
        None
    }
    fn cleanup_results(&self) -> Vec<CleanupOutcome> {
        Vec::new()
    }
}

#[test]
fn a_phone_prompt_waits_for_the_threads_worktree_and_queues_behind_it() {
    let (_, log) = run(|app, cx| {
        let id = app.current.clone();
        let key = app.threads[&id].key;
        app.live.as_mut().unwrap().places.host = Some(std::sync::Arc::new(Trees));
        assert_eq!(app.phone_prompt(&id, "first", cx), Ok(Dispatch::Applied));
        let live = app.live.as_ref().unwrap();
        assert!(live.places.placing(key) && !live.working(key));
        assert_eq!(app.phone_prompt(&id, "second", cx), Ok(Dispatch::Queued));
        let worktree = placement::Placed::Worktree {
            path: "/worktrees/project/bruhs-1".into(),
            branch: Some("bruhs/first".into()),
            created: true,
            notice: None,
        };
        app.placement_event(placement::Event::Placed(key, Ok(worktree)), cx);
        let thread = &app.threads[&id];
        assert!(thread.reply.place().locked);
        assert_eq!(thread.reply.project_path(), "/worktrees/project/bruhs-1");
        app.receive(key, 1, Event::Done, cx);
    });
    assert_eq!(log.len(), 2, "one turn per prompt");
    assert_eq!(log[0].prompt, "first");
    assert_eq!(log[1].prompt, "second");
    assert!(log
        .iter()
        .all(|turn| turn.project_path.as_deref() == Some("/worktrees/project/bruhs-1")));
}
