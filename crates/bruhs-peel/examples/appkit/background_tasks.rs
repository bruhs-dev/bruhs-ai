use super::mac::{
    control, enter, find_control, press, save_window, schedule_driver, send_key, test_window,
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{Backend, Page, Read, Snapshot, Task},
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
    fn stop(&self, id: &str) -> Result<(), String> {
        self.advance(id, 0);
        Ok(())
    }
    fn dismiss(&self, id: &str) -> Result<(), String> {
        self.advance(id, 1);
        Ok(())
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
