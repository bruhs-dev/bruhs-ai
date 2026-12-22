use super::mac::{
    control, enter, find_control, press, save_window, schedule_driver, send_key, test_window,
};
use bruhs_models::EpochMs;
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{Backend, Page, Read, Snapshot, Task, TaskDetails, TaskListing},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags as Mod, NSTableView, NSTextView,
};
use std::{
    future::{poll_fn, Future},
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Poll, Waker},
    time::{Duration, Instant},
};

#[derive(Default)]
struct State {
    version: u64,
    watcher: Option<Waker>,
}

#[derive(Clone, Default)]
struct Jobs(Arc<Mutex<State>>);

impl Jobs {
    fn advance(&self, id: &str, expected: u64) {
        assert_eq!(id, "check");
        let wake = {
            let mut state = self.0.lock().expect("task state");
            assert_eq!(state.version, expected, "duplicate task command");
            state.version += 1;
            state.watcher.take()
        };
        if let Some(waker) = wake {
            waker.wake();
        }
    }
}

impl Backend for Jobs {
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        unreachable!()
    }
    fn tasks(&self, after: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        let jobs = self.clone();
        Box::pin(poll_fn(move |cx| {
            let mut state = jobs.0.lock().expect("task state");
            let version = state.version;
            if after == Some(version) {
                state.watcher = Some(cx.waker().clone());
                return Poll::Pending;
            }
            drop(state);
            let mut tasks = vec![Task {
                id: "index".into(),
                label: "Index the project".into(),
                status: "Shell · Running".into(),
                running: true,
                log: "Indexing files".into(),
            }];
            if version < 2 {
                tasks.insert(
                    0,
                    Task {
                        id: "check".into(),
                        label: "Verify the build".into(),
                        status: if version == 0 {
                            "Shell · Running"
                        } else {
                            "Shell · Stopped"
                        }
                        .into(),
                        running: version == 0,
                        log: "Checking orchard 🍊\nResolving dependencies".into(),
                    },
                );
            }
            Poll::Ready(Snapshot { version, tasks })
        }))
    }
    fn task_listing(&self, after: Option<u64>) -> Pin<Box<dyn Future<Output = TaskListing>>> {
        let update = self.tasks(after);
        Box::pin(async move {
            let mut listing = TaskListing::from(update.await);
            let now = EpochMs::now();
            for task in &listing.snapshot.tasks {
                if task.running {
                    listing.details.insert(
                        task.id.clone(),
                        TaskDetails {
                            timestamp: Some(now),
                            subtitle: None,
                        },
                    );
                }
            }
            if listing.snapshot.version == 3 {
                for (id, label, status, age) in [
                    (
                        "team",
                        "Verify the build",
                        "Teamwork · Running",
                        Some(300_000),
                    ),
                    ("agent", "Audit apples", "Agent · Done", Some(3_456_000_000)),
                    ("sub", "Check sizes", "Subagent · Failed", Some(3_600_000)),
                    ("shell", "Inspect logs", "Shell · Stopped", None),
                ] {
                    listing.snapshot.tasks.push(Task {
                        id: id.into(),
                        label: label.into(),
                        status: status.into(),
                        running: id == "team",
                        log: "Private output".into(),
                    });
                    listing.details.insert(
                        id.into(),
                        TaskDetails {
                            subtitle: (id == "team").then(|| "Grove, model, orchard".into()),
                            timestamp: age.map(|ms| {
                                EpochMs::new(now.as_millis() - ms).expect("fixture timestamp")
                            }),
                        },
                    );
                }
            }
            listing
        })
    }

    fn stop(&self, id: &str) -> Result<(), String> {
        self.advance(id, 0);
        Ok(())
    }
    fn dismiss(&self, id: &str) -> Result<(), String> {
        self.advance(id, 1);
        Ok(())
    }
}

fn check_rows(table: &NSTableView, compact: bool) {
    let width = table.bounds().size.width;
    assert_eq!(width < 360., compact, "task list width {width}");
    for (index, kind, label, status, age) in [
        (1, "Shell", "Index the project", "Running", "now"),
        (2, "Teamwork", "Verify the build", "Running", "5m"),
        (4, "Agent", "Audit apples", "Done", "40d"),
        (5, "Subagent", "Check sizes", "Failed", "1h"),
        (6, "Shell", "Inspect logs", "Stopped", ""),
    ] {
        let row = table
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("job");
        let parts = row.subviews();
        let text = parts.objectAtIndex(0);
        let name = text.accessibilityLabel().expect("task name").to_string();
        let mut expected = format!("{kind}  {label}");
        if !age.is_empty() {
            expected.push_str(&format!(", {age}"));
        }
        expected.push_str(&format!(", {status}"));
        if index == 2 {
            expected.push_str(", Grove, model, orchard");
        }
        assert_eq!(name, expected);
        let command = if status == "Running" {
            "Stop"
        } else {
            "Dismiss"
        };
        let button = parts
            .objectAtIndex(1)
            .downcast::<NSButton>()
            .expect("row button");
        assert!(button.isEnabled() && !button.isHidden());
        assert_eq!(
            button
                .cell()
                .expect("task action")
                .accessibilityLabel()
                .expect("task action name")
                .to_string(),
            format!("{command} {label}")
        );
        assert_eq!(button.image().is_some(), compact || command == "Dismiss");
        let body = text.frame();
        let action = button.frame();
        println!("Task {name}, list {width}, content {body:?}, {command} {action:?}");
        assert!(body.size.width >= 94. && body.origin.x + body.size.width <= action.origin.x);
        assert!(action.origin.x + action.size.width <= width - 16. && action.size.width >= 24.);
        assert!(body.size.height >= if compact { 76. } else { 48. });
    }
}

fn drive(step: usize, start: Instant, dir: PathBuf, jobs: Jobs) {
    let window = test_window();
    let w = &*window;
    let list = || {
        control(w, "panel-task-list")
            .downcast::<NSTableView>()
            .expect("task list")
    };
    let snap = |file: &str| save_window(w, &dir.join(file));
    let version = jobs.0.lock().expect("task state").version;
    let next = match step {
        0 => {
            press(w, "panel-toggle");
            send_key(w, "t", 17, Mod::empty());
            1
        }
        1 if find_control(w, "panel-task-list").is_some() => {
            let table = list();
            assert_eq!(table.numberOfRows(), 3);
            assert!(w.makeFirstResponder(Some(&table)));
            send_key(w, "\u{f729}", 115, Mod::Function);
            assert_eq!(table.selectedRow(), 1);
            send_key(w, "\u{f701}", 125, Mod::Function);
            assert_eq!(table.selectedRow(), 2);
            send_key(w, "\u{f700}", 126, Mod::Function);
            assert_eq!(table.selectedRow(), 1);
            snap("running.png");
            enter(w);
            2
        }
        2 if find_control(w, "panel-log").is_some() => {
            let text = control(w, "panel-log")
                .downcast::<NSTextView>()
                .expect("task output");
            assert!(text.string().to_string().contains("orchard 🍊"));
            snap("expanded.png");
            press(w, "panel-stop");
            3
        }
        3 if version == 1 && find_control(w, "panel-dismiss").is_some() => {
            assert!(find_control(w, "panel-stop").is_none());
            snap("stopped.png");
            let table = list();
            assert!(w.makeFirstResponder(Some(&table)));
            send_key(w, "\u{f72b}", 119, Mod::Function);
            assert_eq!(table.selectedRow(), 3);
            enter(w);
            4
        }
        4 if find_control(w, "panel-log").is_none() => {
            let row = list()
                .viewAtColumn_row_makeIfNecessary(0, 3, true)
                .expect("stopped row");
            let button = row
                .subviews()
                .to_vec()
                .into_iter()
                .filter_map(|v| v.downcast::<NSButton>().ok())
                .find(|b| !b.isHidden() && b.title().to_string() == "Dismiss")
                .expect("Dismiss button");
            let cell = button.cell().expect("Dismiss cell");
            assert_eq!(
                cell.accessibilityLabel()
                    .expect("Dismiss label")
                    .to_string(),
                "Dismiss Verify the build"
            );
            snap("recent.png");
            let _ = cell.accessibilityPerformPress();
            5
        }
        5 if version == 2 && list().numberOfRows() == 2 => {
            assert!(find_control(w, "panel-log").is_none());
            snap("dismissed.png");
            jobs.advance("check", 2);
            6
        }
        6 if version == 3 && list().numberOfRows() == 7 => {
            check_rows(&list(), false);
            snap("metadata.png");
            w.setContentSize(objc2_foundation::NSSize::new(768., 820.));
            7
        }
        7 => {
            let table = list();
            assert!(w.makeFirstResponder(Some(&table)));
            send_key(w, "\u{f729}", 115, Mod::Function);
            send_key(w, "\u{f701}", 125, Mod::Function);
            assert_eq!(table.selectedRow(), 2);
            check_rows(&table, true);
            snap("metadata-compact.png");
            w.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            8
        }
        8 => {
            let table = list();
            assert_eq!(table.selectedRow(), 2);
            check_rows(&table, false);
            snap("metadata-restored.png");
            println!("AppKit background task controls passed");
            std::process::exit(0);
        }
        _ => step,
    };
    assert!(
        start.elapsed() < Duration::from_secs(12),
        "waiting at task step {step}"
    );
    let due = DispatchTime::try_from(Duration::from_millis(75)).expect("retry delay");
    DispatchQueue::main()
        .after(due, move || drive(next, start, dir, jobs))
        .expect("schedule task driver");
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let jobs = Jobs::default();
    let orchard = root.path().join("Orchard");
    std::fs::create_dir(&orchard)?;
    let model = desktop_with_files(
        None,
        Some(&orchard),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
            .with_panel(jobs.clone()),
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || drive(0, Instant::now(), directory, jobs));
    peel::run("Peel checks", 1280, 820, model)
}
