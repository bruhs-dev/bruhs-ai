use super::super::*;
use crate::companion::paired;
use bruhs_models::mobile::tasks::Task;
use peel::{App, Context, Input, Rect, Session, View};
use serde_json::json;

struct Window {
    board: Board,
    disconnected: bool,
}

impl App for Window {
    type Action = Action;
    fn view(&self) -> View<Action> {
        self.board.view(Rect {
            width: 390.,
            height: 844.,
            ..Rect::default()
        })
    }
    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.board.view(bounds)
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Connection(paired::Event::Tasks(edit)) => self.board.update(edit, cx),
            Action::Connection(paired::Event::List | paired::Event::Failed(_)) => {
                self.disconnected = true
            }
            _ => panic!("unexpected action"),
        }
    }
    fn activation_changed(&mut self, active: bool, cx: &mut Context<Action>) {
        self.board.activate(active, cx);
    }
}

fn state(owner: bool) -> State {
    let task = |id: &str, status: &str| -> Task {
        serde_json::from_value(json!({
            "id":id,"title":format!("Work {id}"),"project_path":"/example","working_path":"/work",
            "model":"codex/default","permission_mode":"default","state":status,"live_output":"Working now",
            "messages":[{"role":"user","text":"Test the viewer","at":5}],
            "approvals":[{"id":"req","tool":"Edit","input":{"file":"example.md"}},{"id":"second","tool":"Read","input":{}}]
        })).unwrap()
    };
    let a = task("a", "waiting_approval");
    let mut b = task("b", "completed");
    b.parent_id = Some(a.id.clone());
    b.approvals.clear();
    State {
        snapshot: Arc::new(TaskSnapshot {
            can_control: owner,
            tasks: vec![a, b],
        }),
        pending: None,
    }
}

fn window(
    initial: State,
    perform: impl Fn(Request) -> Result<Outcome, Failure> + Send + Sync + 'static,
) -> Session<Window> {
    Session::with_scroll_areas(
        Window {
            board: Board::new(Connection {
                name: "Laptop".into(),
                initial,
                drafts: Default::default(),
                perform: Arc::new(perform),
                save_draft: Arc::new(|_, _| Ok(())),
            }),
            disconnected: false,
        },
        320.,
        530.,
    )
}
fn press(ui: &mut Session<Window>, key: &str) {
    assert!(ui.input(key, Input::Activate), "missing {key}");
}
fn complete(ui: &mut Session<Window>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    let result = jobs.pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
}
#[test]
fn task_guest_can_only_propose_and_back_returns_to_connections() {
    let mut ui = window(state(false), |request| {
        assert!(matches!(request, Request::Submit(Write::Proposal(text),_) if text=="Suggestion"));
        Ok(Outcome::Accepted(state(false)))
    });
    assert!(ui.node("task-new").is_none());
    assert!(
        ui.input("tasks-list", Input::Open(0)),
        "missing task directory"
    );
    for key in [
        "task-send",
        "task-verify",
        "task-review",
        "task-cancel",
        "task-side",
        "task-approve",
    ] {
        assert!(ui.node(key).is_none(), "{key}");
    }
    assert!(ui.input("task-draft", Input::Edit(" Suggestion ".into())));
    press(&mut ui, "task-propose");
    assert!(ui.model().board.busy());
    complete(&mut ui);
    press(&mut ui, "tasks-back");
    assert!(ui.node("tasks-list").is_some());
    press(&mut ui, "tasks-back");
    assert!(ui.model().disconnected);
}

use bruhs_models::coordination::{Isolation, Relationship};
use peel::Control;
use std::sync::atomic::{AtomicUsize, Ordering};

fn button_action(ui: &Session<Window>, key: &str) -> Action {
    let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
        panic!()
    };
    action.clone()
}

fn draft(ui: &Session<Window>) -> (&str, u64) {
    let Control::Editor {
        value, document_id, ..
    } = &ui.node("task-draft").unwrap().control
    else {
        panic!()
    };
    (value, *document_id)
}

#[test]
fn task_owner_actions_keep_task_identity_and_drafts_separate() {
    let step = AtomicUsize::new(0);
    let mut ui = window(state(true), move |request| {
        let Request::Submit(Write::Command(cmd), _) = request else {
            panic!()
        };
        match (step.fetch_add(1, Ordering::SeqCst), *cmd) {
            (
                0,
                CoordinationCommand::Fork {
                    id,
                    prompt,
                    relationship: Relationship::SideChat,
                    isolation: Isolation::Shared,
                    ..
                },
            ) => assert_eq!((id.as_str(), prompt.as_str()), ("a", "Question")),
            (
                1,
                CoordinationCommand::Fork {
                    id,
                    relationship: Relationship::Verify,
                    ..
                },
            ) => assert_eq!(id.as_str(), "a"),
            (2, CoordinationCommand::Cancel { id }) => assert_eq!(id.as_str(), "a"),
            (3, CoordinationCommand::ScheduleReset { id }) => assert_eq!(id.as_str(), "b"),
            (4, CoordinationCommand::BringBack { id }) => assert_eq!(id.as_str(), "b"),
            (5, CoordinationCommand::Send { id, prompt }) => {
                assert_eq!((id.as_str(), prompt.as_str()), ("b", "Send this"))
            }
            other => panic!("{other:?}"),
        }
        Ok(Outcome::Accepted(state(true)))
    });
    assert!(ui.node("task-new").is_some());
    assert!(ui.input("tasks-list", Input::Open(0)));
    assert!(
        matches!(&ui.node("task-history").unwrap().control,Control::Document{text,..} if text.text().contains("Working now") && text.text().contains("Test the viewer"))
    );
    assert!(!ui.input("task-side", Input::Activate));
    assert!(ui.input("task-draft", Input::Edit("Question".into())));
    let first = draft(&ui).1;
    for key in ["task-side", "task-verify", "task-cancel"] {
        assert!(ui.node(key).unwrap().bounds.height >= 44.);
        press(&mut ui, key);
        complete(&mut ui);
        assert_eq!(draft(&ui).0, "Question");
    }
    assert!(ui.node("task-resume").is_none());
    let stale = button_action(&ui, "task-send");
    press(&mut ui, "tasks-back");
    assert!(ui.input("tasks-list", Input::Open(1)));
    assert_ne!(draft(&ui).1, first);
    assert_eq!(draft(&ui).0, "");
    assert!(ui.node("task-cancel").is_none());
    assert!(ui.input("task-draft", Input::Edit("Send this".into())));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    for key in ["task-resume", "task-bring-back", "task-send"] {
        press(&mut ui, key);
        complete(&mut ui);
    }
    assert_eq!(draft(&ui).0, "");
    press(&mut ui, "tasks-back");
    assert!(ui.input("tasks-list", Input::Open(0)));
    assert_eq!(draft(&ui).0, "Question");
}

#[test]
fn task_approval_requires_review_and_rejects_stale_or_duplicate_decisions() {
    let mut ui = window(state(true), |request| {
        let Request::Submit(Write::Command(cmd), _) = request else {
            panic!()
        };
        assert!(
            matches!(*cmd,CoordinationCommand::Approval{id,request_id,allow:false} if id.as_str()=="a" && request_id=="second")
        );
        Ok(Outcome::Accepted(state(true)))
    });
    assert!(ui.input("tasks-list", Input::Open(0)));
    press(&mut ui, "task-review");
    assert!(
        matches!(&ui.node("task-request").unwrap().control,Control::Document{text,..} if text.text().contains("example.md"))
    );
    let stale = button_action(&ui, "task-approve");
    press(&mut ui, "task-next-approval");
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    let deny = button_action(&ui, "task-deny");
    ui.set_active(false);
    ui.dispatch(deny.clone());
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    ui.dispatch(deny.clone());
    ui.dispatch(deny.clone());
    complete(&mut ui);
    press(&mut ui, "task-review");
    press(&mut ui, "task-next-approval");
    ui.dispatch(deny);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_uncertain_requires_matching_refresh_and_acknowledgement_without_replay() {
    let marker = Pending {
        id: Uuid::new_v4(),
        description: "Send message".into(),
        at: 12,
    };
    let step = AtomicUsize::new(0);
    let mut ui = window(state(true), move |request| {
        match (step.fetch_add(1, Ordering::SeqCst), request) {
            (0, Request::Submit(Write::Command(_), _)) => Ok(Outcome::Uncertain(marker.clone())),
            (1, Request::Refresh) => Err(Failure::Unavailable),
            (2, Request::Refresh) => Ok(Outcome::Loaded(State {
                pending: Some(marker.clone()),
                ..state(true)
            })),
            (3, Request::Acknowledge(id)) if id == marker.id => Ok(Outcome::Loaded(state(true))),
            _ => panic!("unexpected request or replay"),
        }
    });
    assert!(ui.input("tasks-list", Input::Open(0)));
    assert!(ui.input("task-draft", Input::Edit("Check".into())));
    press(&mut ui, "task-send");
    complete(&mut ui);
    assert!(ui.node("task-pending").is_some());
    assert!(!ui.input("task-ack", Input::Activate));
    assert!(!ui.input("task-send", Input::Activate));
    press(&mut ui, "tasks-refresh");
    complete(&mut ui);
    assert!(ui.node("task-notice").is_some());
    assert!(!ui.input("task-ack", Input::Activate));
    press(&mut ui, "tasks-refresh");
    complete(&mut ui);
    assert!(!ui.input("task-send", Input::Activate));
    ui.dispatch(action(Edit::Acknowledge(Uuid::new_v4())));
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "task-ack");
    complete(&mut ui);
    assert!(ui.node("task-pending").is_none());
    assert_eq!(draft(&ui).0, "Check");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_restore_and_role_changes_do_not_replay_or_promote_a_guest() {
    let mut initial = state(false);
    initial.pending = Some(Pending {
        id: Uuid::new_v4(),
        description: "Guest proposal".into(),
        at: 45,
    });
    let mut ui = window(initial, |request| {
        assert!(matches!(request, Request::Refresh));
        Ok(Outcome::Loaded(state(true)))
    });
    ui.dispatch(action(Edit::New));
    ui.dispatch(action(Edit::Create));
    assert!(!ui.input("task-ack", Input::Activate));
    assert!(ui.input("tasks-list", Input::Open(0)));
    ui.dispatch(action(Edit::Review(0)));
    assert!(ui.node("task-request").is_none());
    ui.set_active(false);
    ui.set_active(true);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "tasks-refresh");
    complete(&mut ui);
    assert!(ui.model().disconnected);
}

#[test]
fn task_refresh_requires_the_same_marker_and_drops_removed_details() {
    let initial = State {
        pending: Some(Pending {
            id: Uuid::new_v4(),
            description: "Send message".into(),
            at: 2,
        }),
        ..state(true)
    };
    let replacement = Pending {
        id: Uuid::new_v4(),
        description: "Verify work".into(),
        at: 8,
    };
    let mut ui = window(initial, move |request| {
        assert!(matches!(request, Request::Refresh));
        Ok(Outcome::Loaded(State {
            snapshot: Arc::new(TaskSnapshot {
                can_control: true,
                tasks: vec![],
            }),
            pending: Some(replacement.clone()),
        }))
    });
    assert!(ui.input("tasks-list", Input::Open(0)));
    press(&mut ui, "tasks-refresh");
    complete(&mut ui);
    assert!(ui.node("task-history").is_none());
    assert!(ui.node("empty-tasks").is_some());
    assert!(!ui.input("task-ack", Input::Activate));
    press(&mut ui, "tasks-refresh");
    complete(&mut ui);
    assert!(matches!(
        &ui.node("task-ack").unwrap().control,
        Control::Button { enabled: true, .. }
    ));
    ui.set_active(false);
    ui.set_active(true);
    assert!(!ui.input("task-ack", Input::Activate));
}

#[test]
fn task_rejection_and_storage_failures_keep_the_local_draft() {
    let mut ui = Session::new(
        Window {
            board: Board::new(Connection {
                name: "Laptop".into(),
                initial: state(true),
                drafts: [("b".into(), "Existing".into())].into(),
                perform: Arc::new(|_| Ok(Outcome::Rejected)),
                save_draft: Arc::new(|key, value| {
                    assert_eq!((key, value), ("b", "Changed"));
                    Err(Failure::Storage)
                }),
            }),
            disconnected: false,
        },
        390.,
        844.,
    );
    assert!(ui.input("tasks-list", Input::Open(1)));
    assert_eq!(draft(&ui).0, "Existing");
    assert!(ui.input("task-draft", Input::Edit("Changed".into())));
    assert!(ui.node("task-notice").is_some());
    press(&mut ui, "task-send");
    assert!(ui.node("task-draft").is_none());
    ui.dispatch(action(Edit::Draft("Late".into())));
    complete(&mut ui);
    assert_eq!(draft(&ui).0, "Changed");
    assert!(ui.node("task-notice").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_creation_dispatches_reviewed_defaults_once_and_returns_to_the_list() {
    let mut ui = window(state(true), |request| {
        let Request::Submit(Write::Command(command), _) = request else {
            panic!("expected a task creation request")
        };
        let CoordinationCommand::Create { task, parent_id } = command.as_ref() else {
            panic!("expected a new task")
        };
        assert!(parent_id.is_none());
        assert_eq!(task.title, "Orchard review");
        assert_eq!(task.prompt, "Check the orchard");
        assert_eq!(task.model, "codex/default");
        assert_eq!(task.project_path, "/example");
        assert!(
            matches!(&task.isolation, bruhs_models::coordination::Isolation::Worktree { base_branch } if base_branch == "main")
        );
        assert_eq!(
            task.permission_mode,
            bruhs_models::agent::PermissionMode::Default
        );
        Ok(Outcome::Accepted(state(true)))
    });
    press(&mut ui, "task-new");
    press(&mut ui, "task-create");
    assert!(ui.node("task-notice").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("task-title", Input::Edit("Orchard review".into())));
    assert!(ui.input("task-prompt", Input::Edit("Check the orchard".into())));
    let submit = button_action(&ui, "task-create");
    ui.dispatch(submit.clone());
    ui.dispatch(submit.clone());
    complete(&mut ui);
    assert!(ui.node("tasks-list").is_some());
    assert!(ui.node("task-form").is_none());
    ui.dispatch(submit);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_rows_ignore_a_pre_refresh_tap_when_the_host_reorders_work() {
    let mut ui = window(state(true), |request| {
        assert!(matches!(request, Request::Refresh));
        let mut next = state(true);
        Arc::get_mut(&mut next.snapshot).unwrap().tasks.reverse();
        Ok(Outcome::Loaded(next))
    });
    let first = |ui: &Session<Window>| {
        let peel::Control::List { rows, .. } = &ui.node("tasks-list").unwrap().control else {
            unreachable!()
        };
        rows.items()[0].id
    };
    let old = first(&ui);
    press(&mut ui, "tasks-refresh");
    complete(&mut ui);
    ui.dispatch(action(Edit::Open(old)));
    assert!(
        ui.node("tasks-list").is_some(),
        "old task row opened a different task after refresh"
    );
    let next = first(&ui);
    assert!(ui.input("tasks-list", Input::Open(next)));
    assert_eq!(ui.node("task-title").unwrap().control.name(), "Work b");
    assert!(ui.node("task-review").is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_connections_button_returns_to_saved_hosts_without_opening_setup() {
    let hosts = || {
        vec![paired::Computer::task_host("Test server".into(), || {
            Ok(Connection {
                name: "Test server".into(),
                initial: state(false),
                drafts: Default::default(),
                perform: Arc::new(|_| panic!("unexpected request")),
                save_draft: Arc::new(|_, _| panic!("unexpected draft")),
            })
        })]
    };
    let app = paired::Paired::new(move || Ok(hosts()))
        .with_pairing(|_| panic!("unexpected pairing"))
        .with_restore(move || Ok(paired::Launch::Choose(hosts())));
    let mut ui = Session::new(app, 390., 844.);
    let finish = |ui: &mut Session<paired::Paired>| {
        let done = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(done));
    };
    finish(&mut ui);
    assert!(ui.input("hosts", Input::Open(0)));
    finish(&mut ui);
    assert!(ui.input("tasks-back", Input::Activate));
    assert!(
        ui.node("loading").is_some(),
        "Connections opened pairing setup instead of saved hosts"
    );
    finish(&mut ui);
    assert!(ui.node("hosts").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_uncertainty_leaves_a_reachable_list_in_compact_windows() {
    let mut current = state(true);
    current.pending = Some(Pending {
        id: Uuid::from_u128(70),
        description: "Send message".into(),
        at: 70,
    });
    let mut ui = window(current, |_| panic!("unexpected request"));
    for (width, height) in [(320., 240.), (844., 226.), (390., 680.)] {
        ui.resize(width, height);
        assert!(
            ui.node("tasks-list").unwrap().bounds.height >= 44.,
            "pending delivery collapsed the task list"
        );
        assert!(ui
            .node("task-pending")
            .unwrap()
            .control
            .name()
            .contains("Send message"));
        assert!(!ui.input("task-ack", Input::Activate));
        assert!(!ui.input("task-new", Input::Activate));
        assert!(ui.input("tasks-list", Input::Open(0)));
        assert!(ui.node("task-title").is_some());
        assert!(!ui.input("task-send", Input::Activate));
        press(&mut ui, "tasks-back");
    }
}

#[test]
fn task_history_and_review_open_at_the_beginning_of_the_document() {
    let mut ui = window(state(true), |_| panic!("unexpected request"));
    assert!(ui.input("tasks-list", Input::Open(0)));
    let review = |ui: &Session<Window>, key| {
        let Control::Document { text, .. } = &ui.node(key).unwrap().control else {
            unreachable!()
        };
        assert!(
            text.starts_at_top(),
            "task review initially hid the beginning of the document"
        );
        text.text()
    };
    assert_eq!(
        review(&ui, "task-history"),
        "user\nTest the viewer\n\nWorking now"
    );
    press(&mut ui, "task-review");
    assert!(review(&ui, "task-request").contains("example.md"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn task_host_periodically_updates_running_work_and_stops_when_hidden() {
    let reads = Arc::new(AtomicUsize::new(0));
    let calls = reads.clone();
    let host = paired::Computer::task_host("Test server".into(), move || {
        let count = calls.clone();
        let mut initial = state(true);
        Arc::get_mut(&mut initial.snapshot).unwrap().tasks[0].state =
            bruhs_models::coordination::TaskState::Running;
        Ok(Connection {
            name: "Test server".into(),
            initial,
            drafts: Default::default(),
            perform: Arc::new(move |request| {
                assert!(matches!(request, Request::Refresh));
                let mut fresh = state(true);
                let first = &mut Arc::get_mut(&mut fresh.snapshot).unwrap().tasks[0];
                first.live_output = format!("Progress {}", count.fetch_add(1, Ordering::SeqCst));
                first.state = bruhs_models::coordination::TaskState::Running;
                Ok(Outcome::Loaded(fresh))
            }),
            save_draft: Arc::new(|id, _| {
                assert_eq!(id, "a");
                Ok(())
            }),
        })
    });
    let mut ui = Session::new(
        paired::Paired::new(|| Ok(vec![])).with_restore(move || Ok(paired::Launch::Resume(host))),
        390.,
        844.,
    );
    let next = |ui: &mut Session<paired::Paired>| {
        let mut work = ui.take_requests();
        assert_eq!(
            work.len(),
            1,
            "task host did not schedule one bounded refresh"
        );
        work.pop().unwrap()
    };
    for _ in 0..2 {
        let job = next(&mut ui);
        assert!(ui.complete(job.run().unwrap()));
    }
    assert!(ui.input("tasks-list", Input::Open(0)));
    for i in 0..4 {
        let timer = next(&mut ui);
        assert!(timer
            .delay()
            .is_some_and(|d| d >= std::time::Duration::from_secs(1)
                && d <= std::time::Duration::from_secs(8)));
        assert!(ui.complete(timer.run().unwrap()));
        let read = next(&mut ui);
        assert!(read.delay().is_none());
        let value = format!("draft {i}");
        assert!(ui.input("task-draft", Input::Edit(value.clone())));
        assert!(!ui.input("task-send", Input::Activate));
        assert!(ui.take_requests().is_empty());
        assert!(ui.complete(read.run().unwrap()));
        let Control::Editor {
            value: retained, ..
        } = &ui.node("task-draft").unwrap().control
        else {
            unreachable!()
        };
        assert_eq!(retained, &value);
        let Control::Document { text, .. } = &ui.node("task-history").unwrap().control else {
            unreachable!()
        };
        assert!(text.text().ends_with(&format!("Progress {i}")));
    }
    let timer = next(&mut ui);
    ui.set_active(false);
    assert!(timer.run().is_none());
    assert!(ui.take_requests().is_empty());
    ui.set_active(true);
    let read = next(&mut ui);
    assert!(read.delay().is_none());
    let stale = read.run().unwrap();
    ui.set_active(false);
    assert!(!ui.complete(stale));
    ui.set_active(true);
    let read = next(&mut ui);
    assert!(ui.complete(read.run().unwrap()));
    let next_tick = next(&mut ui);
    assert!(ui.input("tasks-back", Input::Activate));
    assert!(ui.input("tasks-back", Input::Activate));
    assert!(next_tick.run().is_none());
    assert_eq!(reads.load(Ordering::SeqCst), 6);
}

#[test]
fn task_host_resume_revalidates_role_without_confirming_pending_work() {
    let host = paired::Computer::task_host("Test server".into(), || {
        let current = || State {
            pending: Some(Pending {
                id: Uuid::from_u128(70),
                description: "Send message".into(),
                at: 12,
            }),
            ..state(true)
        };
        let step = AtomicUsize::new(0);
        Ok(Connection {
            name: "Test server".into(),
            initial: current(),
            drafts: Default::default(),
            perform: Arc::new(move |request| {
                assert!(matches!(request, Request::Refresh));
                Ok(Outcome::Loaded(
                    if step.fetch_add(1, Ordering::SeqCst) < 2 {
                        current()
                    } else {
                        state(false)
                    },
                ))
            }),
            save_draft: Arc::new(|_, _| panic!("unexpected draft")),
        })
    });
    let mut ui = Session::new(
        paired::Paired::new(|| Ok(vec![])).with_restore(move || Ok(paired::Launch::Resume(host))),
        390.,
        844.,
    );
    let finish = |ui: &mut Session<paired::Paired>| {
        let mut requests = ui.take_requests();
        assert_eq!(
            requests.len(),
            1,
            "resuming a task host skipped role revalidation"
        );
        let job = requests.pop().unwrap();
        assert!(job.delay().is_none());
        assert!(ui.complete(job.run().unwrap()));
    };
    finish(&mut ui);
    finish(&mut ui);
    ui.set_active(false);
    ui.set_active(true);
    finish(&mut ui);
    assert!(ui.node("task-pending").is_some());
    assert!(!ui.input("task-ack", Input::Activate));
    assert!(ui.input("tasks-refresh", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("task-ack").unwrap().control.is_enabled());
    ui.set_active(false);
    ui.set_active(true);
    assert!(!ui.input("task-ack", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("error").is_some());
    assert!(ui.node("tasks-list").is_none());
    assert!(ui.take_requests().is_empty());
}

fn watching(perform: Perform) -> Session<paired::Paired> {
    let host = paired::Computer::task_host("Test server".into(), move || {
        Ok(Connection {
            name: "Test server".into(),
            initial: state(true),
            drafts: Default::default(),
            perform: perform.clone(),
            save_draft: Arc::new(|_, _| Ok(())),
        })
    });
    let mut ui = Session::new(
        paired::Paired::new(|| Ok(vec![])).with_restore(move || Ok(paired::Launch::Resume(host))),
        390.,
        844.,
    );
    advance_host(&mut ui, None);
    advance_host(&mut ui, None);
    ui
}

fn advance_host(ui: &mut Session<paired::Paired>, seconds: Option<u64>) {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    let next = pending.pop().unwrap();
    assert_eq!(next.delay(), seconds.map(std::time::Duration::from_secs));
    assert!(ui.complete(next.run().unwrap()));
}

#[test]
fn task_host_read_failure_retries_slowly_and_keeps_local_edits() {
    let step = AtomicUsize::new(0);
    let mut ui = watching(Arc::new(move |request| {
        assert!(matches!(request, Request::Refresh));
        if step.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(Failure::Unavailable);
        }
        Ok(Outcome::Loaded(state(true)))
    }));
    assert!(ui.input("tasks-list", Input::Open(0)));
    assert!(ui.input("task-draft", Input::Edit("A draft".into())));
    advance_host(&mut ui, Some(4));
    advance_host(&mut ui, None);
    assert!(ui.node("task-notice").is_some());
    assert!(!ui.input("task-send", Input::Activate));
    assert!(ui.input("task-draft", Input::Edit("Edited offline".into())));
    advance_host(&mut ui, Some(30));
    advance_host(&mut ui, None);
    assert!(ui.node("task-notice").is_none());
    assert!(ui.node("task-send").unwrap().control.is_enabled());
    assert!(
        matches!(&ui.node("task-draft").unwrap().control,Control::Editor{value,..} if value=="Edited offline")
    );
}

#[test]
fn task_host_resume_stages_only_the_original_write_and_never_acknowledges_its_receipt() {
    let step = AtomicUsize::new(0);
    let mut ui = watching(Arc::new(move |request| {
        let marker = Pending {
            id: Uuid::from_u128(70),
            description: "Send message".into(),
            at: 70,
        };
        match (step.fetch_add(1, Ordering::SeqCst), request) {
            (0, Request::Submit(Write::Command(command), _))
                if matches!(*command, CoordinationCommand::Send { .. }) =>
            {
                Ok(Outcome::Uncertain(marker))
            }
            (1, Request::Refresh) => Ok(Outcome::Loaded(State {
                pending: Some(marker),
                ..state(true)
            })),
            _ => panic!("overlapping refresh, acknowledgement or duplicate write"),
        }
    }));
    assert!(ui.input("tasks-list", Input::Open(0)));
    assert!(ui.input("task-draft", Input::Edit("Keep this".into())));
    assert!(ui.input("task-send", Input::Activate));
    let send = ui.take_requests().pop().unwrap();
    ui.set_active(false);
    ui.set_active(true);
    assert!(ui.take_requests().is_empty());
    assert!(ui.complete(send.run().unwrap()));
    advance_host(&mut ui, None);
    assert!(ui.node("task-pending").is_some());
    assert!(!ui.input("task-ack", Input::Activate));
    assert!(!ui.input("task-send", Input::Activate));
    assert!(
        matches!(&ui.node("task-draft").unwrap().control,Control::Editor{value,..} if value=="Keep this")
    );
}

#[test]
fn task_host_rechecks_keep_form_edits_and_invalidate_replaced_approval_input() {
    let step = AtomicUsize::new(0);
    let mut ui = watching(Arc::new(move |request| {
        assert!(matches!(request, Request::Refresh));
        let mut next = state(true);
        if step.fetch_add(1, Ordering::SeqCst) >= 2 {
            Arc::get_mut(&mut next.snapshot).unwrap().tasks[0].approvals[0].input =
                json!({"file":"changed.md"});
        }
        Ok(Outcome::Loaded(next))
    }));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Keep title".into())));
    assert!(ui.input("task-prompt", Input::Edit("Keep prompt".into())));
    assert!(ui.input("task-plan", Input::Activate));
    ui.set_active(false);
    ui.set_active(true);
    assert!(!ui.input("task-create", Input::Activate));
    advance_host(&mut ui, None);
    assert!(
        matches!(&ui.node("task-title").unwrap().control,Control::Field{value,..} if value=="Keep title")
    );
    assert!(
        matches!(&ui.node("task-prompt").unwrap().control,Control::Editor{value,..} if value=="Keep prompt")
    );
    assert_eq!(ui.node("task-plan").unwrap().control.toggled(), Some(true));
    assert!(ui.input("task-cancel", Input::Activate));
    assert!(ui.input("tasks-list", Input::Open(0)));
    assert!(ui.input("task-review", Input::Activate));
    advance_host(&mut ui, Some(4));
    advance_host(&mut ui, None);
    let Control::Button { action, .. } = &ui.node("task-approve").unwrap().control else {
        unreachable!()
    };
    let stale = action.clone();
    advance_host(&mut ui, Some(4));
    advance_host(&mut ui, None);
    assert!(ui.node("task-request").is_none());
    ui.dispatch(stale);
    assert!(ui.take_requests().iter().all(|r| r.delay().is_some()));
}

#[test]
fn task_returning_to_same_row_invalidates_an_earlier_send() {
    for owner in [true, false] {
        let mut ui = window(state(owner), |_| panic!("unexpected write"));
        assert!(ui.input("tasks-list", Input::Open(0)));
        assert!(ui.input("task-draft", Input::Edit("Original".into())));
        let key = if owner { "task-send" } else { "task-propose" };
        let stale = button_action(&ui, key);
        press(&mut ui, "tasks-back");
        assert!(ui.input("tasks-list", Input::Open(0)));
        assert!(ui.input("task-draft", Input::Edit("Unreviewed replacement".into())));
        ui.dispatch(stale);
        assert!(
            ui.take_requests().is_empty(),
            "a stale task action submitted the replacement draft"
        );
        assert_eq!(draft(&ui).0, "Unreviewed replacement");
        press(&mut ui, key);
        assert_eq!(ui.take_requests().len(), 1);
    }
}

#[test]
fn task_declined_write_keeps_wrapped_draft_readable_in_a_compact_view() {
    for owner in [true, false] {
        let mut ui = window(state(owner), |_| Ok(Outcome::Rejected));
        ui.resize(352., 375.);
        assert!(ui.input("tasks-list", Input::Open(0)));
        assert_eq!(ui.node("task-draft").unwrap().bounds.height, 44.);
        let text = "Quarterly review\nCafé checklist\nTokyo notes";
        assert!(ui.input("task-draft", Input::Edit(text.into())));
        let submit = if owner { "task-send" } else { "task-propose" };
        press(&mut ui, submit);
        complete(&mut ui);
        assert_eq!(draft(&ui).0, text);
        let height = ui.node("task-draft").unwrap().bounds.height;
        assert!(
            height >= 68.,
            "declined task draft was clipped at {height} pt"
        );
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("task-draft", Input::Edit("Café note\n".repeat(5000))));
        assert!(ui.node("task-draft").unwrap().bounds.height <= 120.);
        assert!(ui.input("task-draft", Input::Edit("Short".into())));
        assert_eq!(ui.node("task-draft").unwrap().bounds.height, 44.);
    }
}
