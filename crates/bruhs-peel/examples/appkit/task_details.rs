use super::{
    creation::{capture, replace, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton, NSEventModifierFlags, NSTableView, NSTextView};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "task-projects",
            "task-list",
            "task-source-meeting",
            "meeting-linked-tasks",
            "meeting-file-options",
            "meeting-folders",
            "meeting-history",
            "meeting-summary",
            "meeting-history",
            "meeting-linked-tasks",
            "task-change-project",
            "task-project-options",
            "task-reveal",
            "task-list",
            "board-todo",
            "task-reveal",
            "board-done",
            "task-reveal",
            "remove-prompt",
            "task-reveal",
            "task-list",
            "task-body",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let snap = |name| capture(w, &self.dir, name);
        let table = |key| control(w, key).downcast::<NSTableView>().expect("table");
        let choose = |key, index| {
            let list = table(key);
            assert!(w.makeFirstResponder(Some(&list)));
            list.selectRowIndexes_byExtendingSelection(
                &objc2_foundation::NSIndexSet::indexSetWithIndex(index),
                false,
            );
            enter(w);
        };
        let body = || {
            control(w, "task-body")
                .downcast::<NSTextView>()
                .expect("task editor")
        };
        let command = |name| {
            assert!(shortcut(w, "k", 40, false));
            type_field(w, "command-query", "Search commands and threads", name);
            enter(w);
        };
        let reveal = |label: &str, description: &str, name| {
            let reveal = control(w, "task-reveal");
            assert_eq!(
                reveal
                    .accessibilityLabel()
                    .expect("reveal label")
                    .to_string(),
                label
            );
            let editor = body();
            assert!(w.makeFirstResponder(Some(&editor)));
            replace(&editor, description);
            snap(name);
            press(w, "task-reveal");
        };
        match step {
            0 => {
                let editor = draft(w);
                assert!(w.makeFirstResponder(Some(&editor)));
                replace(&editor, "Keep this draft");
                command("Tasks");
            }
            1 => choose("task-projects", 0),
            2 => {
                assert_eq!(table("task-list").numberOfRows(), 1);
                choose("task-list", 0);
            }
            3 => {
                let source = control(w, "task-source-meeting")
                    .downcast::<NSButton>()
                    .expect("source button");
                if !source.isEnabled() {
                    return Some(step);
                }
                assert_eq!(
                    source
                        .accessibilityLabel()
                        .expect("source label")
                        .to_string(),
                    "Open source meeting: Irrigation review"
                );
                snap("source");
                press(w, "task-source-meeting");
            }
            4 => {
                let tasks = table("meeting-linked-tasks");
                assert_eq!(tasks.numberOfRows(), 1);
                let summary = control(w, "meeting-summary")
                    .downcast::<NSTextView>()
                    .expect("saved recording");
                assert!(w.firstResponder().as_deref() == Some(&*summary));
                assert!(summary.string().to_string().contains("30m 0s"));
                assert!(find_control(w, "meeting-history").is_none());
                control(w, "meeting-notes");
                snap("meeting");
                press(w, "meeting-file");
            }
            5 => {
                assert_eq!(table("meeting-file-options").numberOfRows(), 1);
                snap("file");
                choose("meeting-file-options", 0);
            }
            6 => {
                if find_control(w, "meeting-file-cancel").is_some() {
                    return Some(step);
                }
                choose("meeting-folders", 0);
            }
            7 => {
                assert_eq!(table("meeting-history").numberOfRows(), 1);
                snap("folder");
                choose("meeting-history", 0);
            }
            8 => {
                control(w, "meeting-linked-tasks");
                send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
            }
            9 => {
                let history = table("meeting-history");
                assert_eq!(history.selectedRow(), 0);
                assert!(w.firstResponder().as_deref() == Some(&*history));
                enter(w);
            }
            10 => {
                choose("meeting-linked-tasks", 0);
            }
            11 => {
                assert_eq!(body().string().to_string(), "Visit the north field.");
                snap("original");
                press(w, "task-change-project");
            }
            12 => choose("task-project-options", 2),
            13 => {
                control(w, "task-empty");
                reveal("Show this task in the list", "Check for leaks.", "moved");
            }
            14 => {
                let list = table("task-list");
                assert_eq!(list.selectedRow(), 0);
                assert_eq!(list.numberOfRows(), 2);
                assert!(w.firstResponder().as_deref() == Some(&*list));
                snap("revealed");
                press(w, "task-mode-board");
                press(w, "task-hide");
            }
            15 => {
                assert_eq!(table("board-todo").numberOfRows(), 2);
                snap("board");
                press(w, "task-done");
            }
            16 => {
                assert!(find_control(w, "board-done").is_none());
                assert_eq!(body().string().to_string(), "Check for leaks.");
                reveal(
                    "Show this task on the board",
                    "All lines checked.",
                    "completed",
                );
            }
            17 => {
                let done = table("board-done");
                assert_eq!(done.selectedRow(), 0);
                assert_eq!(table("board-todo").numberOfRows(), 2);
                assert_eq!(table("board-todo").selectedRow(), -1);
                assert!(w.firstResponder().as_deref() == Some(&*done));
                snap("both");
                press(w, "task-cancel");
            }
            18 => {
                snap("canceled");
                press(w, "task-delete");
            }
            19 => {
                snap("confirmation");
                press(w, "remove-cancel");
            }
            20 => press(w, "task-reveal"),
            21 => {
                assert_eq!(table("task-list").selectedRow(), 0);
                assert_eq!(table("task-list").numberOfRows(), 3);
                assert_eq!(body().string().to_string(), "All lines checked.");
                snap("list");
                choose("task-list", 2);
            }
            22 => {
                assert_eq!(body().string().to_string(), "Check for leaks.");
                let data: serde_json::Value = serde_json::from_slice(
                    &fs::read(self.root.path().join("desktop.json")).expect("read workspace"),
                )
                .expect("workspace JSON");
                let items = &data["work_items"];
                if items[0]["status"] != "canceled" || data["task_view_mode"] != "list" {
                    return Some(step);
                }
                assert_eq!(items.as_array().expect("work items").len(), 3);
                assert_eq!(items[0]["description"], "All lines checked.");
                assert_eq!(items[0]["planning"]["future"], "kept");
                assert_eq!(
                    data["meeting_folders"][0]["items"],
                    serde_json::json!([{"kind":"meeting","id":"walk"}])
                );
                assert_eq!(items[0]["source"]["meeting_id"], "walk");
                assert_eq!(items[0]["source"]["title"], "Before rename");
                assert_eq!(items[2]["source"], items[0]["source"]);
                assert_eq!(
                    data["meeting_cache"]["records"]["walk"]["title"],
                    "Irrigation review"
                );
                assert_eq!(items[1]["description"], "Keep this task.");
                assert_eq!(items[2]["due_date"], "2026-12-21");
                assert_eq!(items[2]["project_id"], "team");
                assert_eq!(
                    items[2]["planning"]["time_block_event_ids"],
                    serde_json::json!([])
                );
                snap("next");
                command("Threads");
            }
            23 => {
                assert_eq!(draft(w).string().to_string(), "Keep this draft");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Task details stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(120)).expect("step interval"),
                    move || self.drive(next),
                )
                .expect("schedule task details");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Task details passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop.json");
    let project = root.path().join("Orchard");
    fs::create_dir_all(&project)?;
    fs::create_dir_all(&dir)?;
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "threads":[],"projects":[{"id":"garden","name":"Orchard"},{"id":"team","name":"Crew"}],
            "meeting_folders":[{"id":"orchard","name":"Orchard"}],
            "meeting_cache":{"records":{
                "other":{"id":"other","title":"Irrigation review","started_at_ms":1797534000000_u64,"ended_at_ms":1797535800000_u64,"status":"ended","created_at":2,"updated_at":2},
                "walk":{"id":"walk","title":"Irrigation review","started_at_ms":1797447600000_u64,"ended_at_ms":1797449400000_u64,"status":"ended","created_at":1,"updated_at":1}
            }},
            "work_items":[
                {"id":"visit","title":"Inspect the irrigation lines","project_id":"garden","status":"todo",
                 "source":{"kind":"meeting","meeting_id":"walk","title":"Before rename"},
                 "priority":"high","description":"Visit the north field.","updated_at":1,
                 "due_date":"2026-12-18","planning":{"recurrence":"weekdays","time_block_event_ids":["walk"],"future":"kept"}},
                {"id":"seed","title":"Check the seed order","project_id":"team","status":"todo",
                 "priority":"low","description":"Keep this task.","updated_at":2}
            ]
        }))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            root,
            dir,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 900, model)
}
