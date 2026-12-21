use super::{
    connections::{hold, select},
    control,
    preferences::{activate, button, spoken},
    row, visible_label,
};
use bruhs_models::{
    mobile::tasks::{Task, TaskSnapshot},
    Uuid,
};
use bruhs_peel::companion::{
    paired::{Computer, Launch, Paired},
    tasks::{Connection, Outcome, Pending, Request, State},
};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::NSString;
use objc2_ui_kit::*;
use serde_json::json;
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

static READS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn mode() -> Option<&'static str> {
    ["task-board", "task-guest", "task-pending", "task-live"]
        .into_iter()
        .find(|name| std::env::args().any(|a| a.strip_prefix("--") == Some(*name)))
}

fn state(mode: &str) -> State {
    let row = |id: &str, title: &str, status: &str| -> Task {
        serde_json::from_value(json!({
         "id":id,"title":title,"project_path":"/demo","working_path":"/demo","model":"codex/default","permission_mode":"default","state":status,
         "live_output":"Checking the test data.",
         "messages":[{"role":"user","text":"Update the weekly report.","at":1},{"role":"assistant","text":"I found two entries for Tuesday.","at":2}],
         "approvals":[{"id":"first","tool":"Edit","input":{"file":"report.md"}},{"id":"second","tool":"Read","input":{"file":"notes.md"}}]
      })).expect("synthetic task")
    };
    let tasks = vec![
        row("report", "Weekly report", "waiting_approval"),
        row("garden", "Garden schedule", "completed"),
        row("inventory", "Inventory check", "running"),
        row("cafe", "Café guide for Tokyo", "waiting_child"),
    ];
    State {
        snapshot: Arc::new(TaskSnapshot {
            tasks,
            can_control: mode != "task-guest",
        }),
        pending: (mode == "task-pending").then(|| Pending {
            id: Uuid::from_u128(70),
            description: "Send message".into(),
            at: 70,
        }),
    }
}

fn host(mode: &'static str) -> Computer {
    Computer::task_host("Test server".into(), move || {
        Ok(Connection {
            name: "Test server".into(),
            initial: state(mode),
            drafts: Default::default(),
            perform: Arc::new(move |request| match request {
                Request::Refresh if mode == "task-live" => {
                    let reads = READS.fetch_add(1, Ordering::SeqCst);
                    let mut next = state(mode);
                    let tasks = Arc::get_mut(&mut next.snapshot).expect("unique task fixture");
                    match reads {
                        0 => tasks.tasks[0].live_output = "Running sample".into(),
                        1 => tasks.tasks[0].live_output = "Ready after resume".into(),
                        2 => tasks.can_control = false,
                        _ => panic!("unbounded task host refresh"),
                    }
                    Ok(Outcome::Loaded(next))
                }
                Request::Refresh => Ok(Outcome::Loaded(state(mode))),
                Request::Acknowledge(id) => {
                    assert_eq!(mode, "task-pending");
                    assert_eq!(id, Uuid::from_u128(70));
                    Ok(Outcome::Loaded(state("task-board")))
                }
                Request::Submit(..) => panic!("unexpected task submission"),
            }),
            save_draft: Arc::new(|id, _| {
                assert_eq!(id, "report");
                Ok(())
            }),
        })
    })
}

pub(super) fn app(mode: &'static str) -> Paired {
    Paired::new(move || Ok(vec![host(mode)]))
        .with_pairing(|_| panic!("unexpected pairing"))
        .with_restore(move || Ok(Launch::Resume(host(mode))))
}

#[derive(Clone, Copy)]
enum Stage {
    Board,
    Detail,
    Keyboard,
    Inspect,
    First,
    Second,
    Restored,
    Prompt,
    Choices,
    Select,
    Folder,
    Isolated,
    New,
    Form,
    Review,
    Refreshed,
    Cleared,
    Exit,
    Hosts,
}

fn board(root: &UIView, list: &UITableView, mode: &str) {
    assert_eq!(list.numberOfRowsInSection(0), 4);
    assert!(list.indexPathForSelectedRow().is_none());
    let first = row(list, 0);
    assert!(first.isAccessibilityElement(root.mtm()));
    assert_eq!(
        first
            .accessibilityLabel(root.mtm())
            .expect("task status")
            .to_string(),
        "Weekly report, Needs approval"
    );
    visible_label(&first, "Weekly report");
    visible_label(&first, "Needs approval");
    assert_eq!(spoken(root, "tasks-back"), "Connections");
    assert_eq!(spoken(root, "tasks-refresh"), "Refresh");
    assert!(list.frame().size.height >= 44.);
    println!(
        "TASK_LIST {mode} list={:?} row={:?}",
        list.frame().size,
        first.frame().size
    );
    if mode == "task-guest" {
        assert!(control(root, "task-new").is_none());
    } else {
        assert_eq!(button(root, "task-new").isEnabled(), mode != "task-pending");
    }
    if mode == "task-pending" {
        assert!(spoken(root, "task-pending").contains("Send message"));
        assert!(!button(root, "task-ack").isEnabled());
    }
}

const DRAFT: &str = "Review Tuesday's café visit.";

fn editor(root: &UIView, key: &str) -> Retained<UITextView> {
    control(root, key)
        .expect("text control")
        .downcast::<UITextView>()
        .expect("text view")
}

fn write(root: &UIView, key: &str, label: &str) {
    let field = editor(root, key);
    assert_eq!(spoken(root, key), label);
    let pane = field
        .superview()
        .expect("task content")
        .downcast::<UIScrollView>()
        .expect("task scroll");
    pane.scrollRectToVisible_animated(field.frame(), false);
    assert!(field.becomeFirstResponder());
    field.insertText(&NSString::from_str(DRAFT));
}

fn keyboard(root: &UIView, key: &str) {
    let field = editor(root, key);
    assert!(field.isFirstResponder());
    assert_eq!(field.text().to_string(), DRAFT);
    let frame = field.convertRect_toView(field.bounds(), Some(root));
    let guide = root.keyboardLayoutGuide().layoutFrame();
    println!("TASK_EDIT {key} frame={frame:?} keyboard={guide:?}");
    assert!(frame.size.height >= 44.);
    if guide.size.height > 0. && guide.origin.y > 0. {
        assert!(
            frame.origin.y + frame.size.height <= guide.origin.y + 1.,
            "keyboard covered {key}"
        );
    }
    assert!(field.resignFirstResponder());
}

fn selected(root: &UIView, key: &str, expected: bool) {
    let view = button(root, key);
    // SAFETY: UIKit's trait constants live for the process.
    let flag = unsafe { UIAccessibilityTraitSelected };
    assert_eq!(
        view.accessibilityTraits(root.mtm()) & flag != 0,
        expected,
        "selection {key}"
    );
    assert!(spoken(root, key).ends_with(if expected {
        "radio button, selected"
    } else {
        "radio button, not selected"
    }));
}

fn approval(root: &UIView, tool: &str, position: u8, file: &str) {
    let text = editor(root, "task-request");
    assert!(text.text().to_string().contains(file));
    assert!(text.contentOffset().y <= 1.);
    for (button, label) in [("task-approve", "Approve"), ("task-deny", "Deny")] {
        assert_eq!(
            spoken(root, button),
            format!("{label} {tool}, request {position} of 2")
        );
    }
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    if mode == "task-live" {
        return lifecycle(root);
    }
    thread_local! {static STAGE:Cell<Stage>=const{Cell::new(Stage::Board)};}
    let capture = |name| hold("TASK_READY", "--capture-tasks", name);
    let next = match STAGE.get() {
        Stage::Board => {
            let list = control(root, "tasks-list")?
                .downcast::<UITableView>()
                .ok()?;
            if mode != "task-guest" && capture(mode) {
                return None;
            }
            board(root, &list, mode);
            select(&list, 0);
            Stage::Detail
        }
        Stage::Detail => {
            control(root, "task-draft")?;
            if mode != "task-pending"
                && capture(if mode == "task-guest" {
                    mode
                } else {
                    "task-detail"
                })
            {
                return None;
            }
            assert_eq!(spoken(root, "tasks-back"), "Back");
            assert_eq!(spoken(root, "task-title"), "Weekly report");
            if mode == "task-guest" {
                for key in [
                    "task-review",
                    "task-send",
                    "task-side",
                    "task-verify",
                    "task-cancel",
                ] {
                    assert!(control(root, key).is_none(), "guest has {key}");
                }
                assert!(!button(root, "task-propose").isEnabled());
            } else {
                assert!(!button(root, "task-send").isEnabled());
                assert_eq!(
                    button(root, "task-verify").isEnabled(),
                    mode != "task-pending"
                );
            }
            let history = editor(root, "task-history");
            let contents = history.text().to_string();
            assert!(contents.starts_with("user\nUpdate the weekly report."));
            assert!(contents.ends_with("Checking the test data."));
            assert!(history.contentOffset().y <= 1.);
            write(
                root,
                "task-draft",
                if mode == "task-guest" {
                    "Proposal"
                } else {
                    "Message"
                },
            );
            Stage::Keyboard
        }
        Stage::Keyboard => {
            keyboard(root, "task-draft");
            let submit = if mode == "task-guest" {
                "task-propose"
            } else {
                "task-send"
            };
            assert_eq!(button(root, submit).isEnabled(), mode != "task-pending");
            Stage::Inspect
        }
        Stage::Inspect => {
            if mode == "task-board" {
                activate(root, "task-review");
                Stage::First
            } else {
                activate(root, "tasks-back");
                if mode == "task-guest" {
                    Stage::Exit
                } else {
                    Stage::Review
                }
            }
        }
        Stage::First => {
            approval(root, "Edit", 1, "report.md");
            assert!(!button(root, "task-previous-approval").isEnabled());
            activate(root, "task-next-approval");
            Stage::Second
        }
        Stage::Second => {
            approval(root, "Read", 2, "notes.md");
            assert!(!button(root, "task-next-approval").isEnabled());
            assert!(button(root, "task-previous-approval").isEnabled());
            activate(root, "tasks-back");
            Stage::Restored
        }
        Stage::Restored => {
            assert_eq!(editor(root, "task-draft").text().to_string(), DRAFT);
            activate(root, "tasks-back");
            Stage::New
        }
        Stage::New => {
            control(root, "task-new")?;
            activate(root, "task-new");
            Stage::Form
        }
        Stage::Form => {
            control(root, "task-create")?;
            if capture("task-form") {
                return None;
            }
            assert_eq!(spoken(root, "task-title"), "Title");
            selected(root, "task-ask", true);
            selected(root, "task-worktree", true);
            write(root, "task-prompt", "Task instructions");
            Stage::Prompt
        }
        Stage::Prompt => {
            keyboard(root, "task-prompt");
            Stage::Choices
        }
        Stage::Choices => {
            activate(root, "task-plan");
            Stage::Select
        }
        Stage::Select => {
            selected(root, "task-ask", false);
            selected(root, "task-plan", true);
            activate(root, "task-shared");
            Stage::Folder
        }
        Stage::Folder => {
            selected(root, "task-worktree", false);
            selected(root, "task-shared", true);
            assert!(control(root, "task-base").is_none());
            assert!(spoken(root, "task-folder-warning").contains("current folder"));
            activate(root, "task-worktree");
            Stage::Isolated
        }
        Stage::Isolated => {
            selected(root, "task-worktree", true);
            assert_eq!(spoken(root, "task-base"), "Worktree base branch");
            assert!(button(root, "task-create").isEnabled());
            assert_eq!(editor(root, "task-prompt").text().to_string(), DRAFT);
            activate(root, "task-cancel");
            Stage::Exit
        }
        Stage::Review => {
            control(root, "tasks-list")?;
            assert!(!button(root, "task-ack").isEnabled());
            activate(root, "tasks-refresh");
            Stage::Refreshed
        }
        Stage::Refreshed => {
            if control(root, "task-busy").is_some() || !button(root, "task-ack").isEnabled() {
                return None;
            }
            assert!(!button(root, "task-new").isEnabled());
            activate(root, "task-ack");
            Stage::Cleared
        }
        Stage::Cleared => {
            if control(root, "task-pending").is_some() {
                return None;
            }
            assert!(button(root, "task-new").isEnabled());
            Stage::Exit
        }
        Stage::Exit => {
            control(root, "tasks-list")?;
            activate(root, "tasks-back");
            Stage::Hosts
        }
        Stage::Hosts => {
            let hosts = control(root, "hosts")?.downcast::<UITableView>().ok()?;
            assert_eq!(hosts.numberOfRowsInSection(0), 1);
            return Some(mode);
        }
    };
    STAGE.set(next);
    None
}

fn lifecycle(root: &UIView) -> Option<&'static str> {
    enum Step {
        Open,
        Edit,
        Watch,
        Inactive(Instant),
        Resume,
        Recheck,
        Revoked,
    }
    thread_local! {static STEP:Cell<Step>=const{Cell::new(Step::Open)};}
    let scene = root.window()?.windowScene()?;
    let delegate = scene.delegate().expect("scene delegate");
    let reads = READS.load(Ordering::SeqCst);
    let current = STEP.replace(Step::Open);
    let next = match current {
        Step::Open => {
            let list = control(root, "tasks-list")?
                .downcast::<UITableView>()
                .ok()?;
            select(&list, 0);
            Step::Edit
        }
        Step::Edit => {
            write(root, "task-draft", "Message");
            Step::Watch
        }
        Step::Watch => {
            let draft = editor(root, "task-draft");
            assert!(draft.isFirstResponder());
            assert_eq!(draft.text().to_string(), DRAFT);
            if !editor(root, "task-history")
                .text()
                .to_string()
                .contains("Running sample")
            {
                Step::Watch
            } else {
                assert_eq!(reads, 1);
                delegate.sceneWillResignActive(&scene);
                Step::Inactive(Instant::now())
            }
        }
        Step::Inactive(start) => {
            assert_eq!(reads, 1, "task host refreshed while inactive");
            assert!(control(root, "task-draft").is_none());
            if start.elapsed() < Duration::from_millis(4250) {
                Step::Inactive(start)
            } else {
                println!(
                    "TASK_LIVE inactive_ms={} reads={reads}",
                    start.elapsed().as_millis()
                );
                delegate.sceneDidBecomeActive(&scene);
                Step::Resume
            }
        }
        Step::Resume => {
            if !editor(root, "task-history")
                .text()
                .to_string()
                .contains("Ready after resume")
            {
                Step::Resume
            } else {
                assert_eq!(reads, 2);
                assert_eq!(editor(root, "task-draft").text().to_string(), DRAFT);
                assert!(button(root, "task-send").isEnabled());
                delegate.sceneWillResignActive(&scene);
                Step::Recheck
            }
        }
        Step::Recheck => {
            assert_eq!(reads, 2);
            delegate.sceneDidBecomeActive(&scene);
            Step::Revoked
        }
        Step::Revoked => {
            if control(root, "error").is_some() {
                assert_eq!(reads, 3);
                for key in ["task-draft", "task-history", "tasks-list", "task-send"] {
                    assert!(control(root, key).is_none());
                }
                println!("TASK_LIVE role_lost=true reads={reads} sends=0");
                return Some("task-live");
            }
            Step::Revoked
        }
    };
    STEP.set(next);
    None
}
