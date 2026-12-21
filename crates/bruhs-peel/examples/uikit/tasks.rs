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
use objc2::MainThreadOnly;
use objc2_ui_kit::*;
use serde_json::json;
use std::{cell::Cell, sync::Arc};

pub(super) fn mode() -> Option<&'static str> {
    ["task-board", "task-guest", "task-pending"]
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

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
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
            activate(root, "tasks-back");
            match mode {
                "task-guest" => Stage::Exit,
                "task-pending" => Stage::Review,
                _ => Stage::New,
            }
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
