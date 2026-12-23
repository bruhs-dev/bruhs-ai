use super::{
    creation::{capture, row_name},
    mac::{control, enter, find_control, press, schedule_driver, send_key, test_window},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSWindow,
};
use objc2_foundation::{NSIndexSet, NSSize};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

#[cfg(feature = "test-support")]
#[path = "task_planning/dates.rs"]
mod dates;

#[path = "task_planning/columns.rs"]
mod columns;

#[path = "task_planning/fit.rs"]
mod fit;

#[path = "task_planning/recurrence.rs"]
mod recurrence;

#[path = "task_planning/returning.rs"]
pub(crate) mod returning;

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    deadline: Instant,
}

fn choose(window: &NSWindow, key: &str, label: &str) {
    let list = control(window, key)
        .downcast::<NSTableView>()
        .expect("task list");
    let index = (0..list.numberOfRows())
        .find(|i| row_name(&list, *i).contains(label))
        .unwrap_or_else(|| panic!("{label} in {key}"));
    assert!(window.makeFirstResponder(Some(&list)));
    list.selectRowIndexes_byExtendingSelection(
        &NSIndexSet::indexSetWithIndex(index.try_into().expect("row index")),
        false,
    );
    enter(window);
}

fn fixture() -> Value {
    #[cfg(feature = "test-support")]
    let light = dates::light();
    #[cfg(not(feature = "test-support"))]
    let light = false;
    json!({
        "appearance":{"scheme": if light {"light"} else {"dark"}},
        "threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],
        "work_items":[
            {"id":"visual-task","title":"Review offline draft","description":"Check selection and focus.",
             "priority":"high","status":"backlog","updated_at":1,
             "planning":{"dependency_ids":["source","missing"],"time_block_event_ids":["a","b"],"future":"kept"}},
            {"id":"source","title":"Check sources","status":"backlog","priority":"high","updated_at":2},
            {"id":"style","title":"Review style","status":"backlog","priority":"high","updated_at":3}
        ]
    })
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
        let has = |key| find_control(w, key).is_some();
        let chip = |key, title: &str| {
            let button = control(w, key);
            assert_eq!(
                button
                    .accessibilityLabel()
                    .expect("dependency action")
                    .to_string(),
                format!("Remove dependency: {title}")
            );
        };
        let scheduled = || {
            let field = control(w, "task-focus-blocks")
                .downcast::<NSTextField>()
                .expect("focus blocks");
            assert_eq!(
                field.stringValue().to_string(),
                "Scheduled in 2 focus block(s)"
            );
            let measure = NSTextField::labelWithString(
                &field.stringValue(),
                objc2_foundation::MainThreadMarker::new().expect("AppKit main thread"),
            );
            measure.setFont(field.font().as_deref());
            let width = measure.cell().expect("measurement").cellSize().width;
            println!(
                "Focus block summary needs {width} pt, has {} pt",
                field.frame().size.width
            );
            assert!(width > 0. && width <= field.frame().size.width);
        };
        let snap = |name| capture(w, &self.dir, name);
        match step {
            0 => {
                if !has("apps") {
                    return Some(step);
                }
                press(w, "apps");
                choose(w, "apps-list", "Tasks");
            }
            1 => {
                if !has("task-list") {
                    return Some(step);
                }
                choose(w, "task-list", "Review offline draft");
            }
            2 => {
                if !has("task-dependency-1") {
                    return Some(step);
                }
                scheduled();
                chip("task-dependency-0", "Check sources");
                chip("task-dependency-1", "Missing task");
                let first = control(w, "task-dependency-0").frame();
                let second = control(w, "task-dependency-1").frame();
                assert_eq!(first.origin.y, second.origin.y);
                assert!(first.origin.x + first.size.width <= second.origin.x);
                println!("Dependency chips aligned. Keyboard review enabled.");
                snap("dependencies-wide");
                press(w, "task-dependencies");
            }
            3 => {
                assert!(focused("task-add-dependency"));
                snap("picker-wide");
                enter(w);
                assert!(focused("task-dependencies"));
                chip("task-dependency-1", "Missing task");
                press(w, "task-dependencies");
                send_key(w, "\u{1b}", 53, Mod::empty());
                assert!(focused("task-dependencies"));
                send_key(w, "\u{f701}", 125, Mod::empty());
                assert!(focused("task-dependency-0"));
                send_key(w, "\u{f703}", 124, Mod::empty());
                assert!(focused("task-dependency-1"));
                send_key(w, " ", 49, Mod::empty());
            }
            4 => {
                assert!(focused("task-dependencies"));
                assert!(!has("task-dependency-1"));
                chip("task-dependency-0", "Check sources");
                snap("removed-wide");
                press(w, "task-dependencies");
                assert!(focused("task-add-dependency"));
                let list = control(w, "task-add-dependency")
                    .downcast::<NSTableView>()
                    .expect("dependency picker");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*list)
                        .expect("dependency picker name")
                        .to_string(),
                    "Add dependency"
                );
                assert_eq!(list.numberOfRows(), 3);
                assert_eq!(list.selectedRow(), 0);
                for _ in 0..2 {
                    send_key(w, "\u{f701}", 125, Mod::Function);
                }
                assert_eq!(list.selectedRow(), 2);
                enter(w);
            }
            5 => {
                assert!(focused("task-dependencies"));
                chip("task-dependency-1", "Review style");
                scheduled();
                snap("added-wide");
                w.setContentSize(NSSize::new(610., 570.));
                press(w, "task-planning");
            }
            6 => {
                chip("task-dependency-0", "Check sources");
                chip("task-dependency-1", "Review style");
                scheduled();
                snap("added-narrow");
                press(w, "task-dependencies");
                snap("picker-narrow");
                send_key(w, "\u{1b}", 53, Mod::empty());
                assert!(focused("task-dependencies"));
                send_key(w, "\t", 48, Mod::empty());
                assert!(focused("task-dependency-0"));
                press(w, "task-dependency-0");
            }
            7 => {
                assert!(focused("task-dependencies"));
                chip("task-dependency-0", "Review style");
                assert!(!has("task-dependency-1"));
                scheduled();
                snap("updated-narrow");
                press(w, "task-planning-close");
                assert!(focused("task-planning"));
            }
            8 => {
                let read = |name: &str| {
                    serde_json::from_slice::<Value>(
                        &fs::read(self.root.path().join(name)).expect("read fixture"),
                    )
                    .expect("parse fixture")
                };
                let saved = read("workspace");
                let planning = &saved["work_items"][0]["planning"];
                if planning["dependency_ids"] != json!(["style"]) {
                    return Some(step);
                }
                assert_eq!(planning["time_block_event_ids"], json!(["a", "b"]));
                assert_eq!(planning["future"], "kept");
                let original = fixture();
                assert_eq!(read("source"), original);
                for index in [1, 2] {
                    assert_eq!(saved["work_items"][index], original["work_items"][index]);
                }
                println!("Verified named task changes and retained focus blocks");
            }
            _ => return self.advance_recurrence(w, step),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Task planning fixture stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(120)).expect("interval"),
                    move || self.drive(next),
                )
                .expect("schedule");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Task planning passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let source = root.path().join("source");
    fs::write(&source, fixture().to_string())?;
    #[cfg(feature = "test-support")]
    let model =
        bruhs_peel::open_planning_fixture(&source, &root.path().join("workspace"), dates::now())?;
    #[cfg(not(feature = "test-support"))]
    let model = bruhs_peel::open_workspace_copy(&source, &root.path().join("workspace"))?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            root,
            dir,
            deadline: Instant::now() + Duration::from_secs(22),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 1100, model)
}
