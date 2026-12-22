use super::*;
use objc2_app_kit::NSTextView;
use std::{ffi::OsString, io, path::Path, process::Command};

const TITLE: &str = "Review offline draft";
const BODY: &str = "Review the second copy.";

fn fixture() -> Value {
    json!({
        "task_view_mode":"board","selected_work_item_id":"first",
        "threads":[{"id":"chat","title":"Hello","project_name":"","messages":[]}],
        "work_items":[
            {"id":"first","title":TITLE,"description":"Already checked.","priority":"low",
             "status":"done","updated_at":1},
            {"id":"second","title":TITLE,"description":BODY,"priority":"high",
             "status":"todo","updated_at":2,"due_date":"2026-12-18",
             "planning":{"recurrence":"weekdays","future":"kept"}}
        ]
    })
}

fn verify(saved: &Path) -> bool {
    let data: Value =
        serde_json::from_slice(&fs::read(saved).expect("private copy")).expect("saved workspace");
    let tasks = &data["work_items"];
    if tasks[1]["status"] != "done" {
        return false;
    }
    let mut original = fixture();
    let expected = &mut original["work_items"];
    expected[1]["status"] = json!("done");
    expected[1]["updated_at"] = tasks[1]["updated_at"].clone();
    assert_eq!(
        tasks, expected,
        "The drag changed a different record or generated an extra recurrence"
    );
    assert_eq!(data["task_view_mode"], "board");
    assert_eq!(data["selected_work_item_id"], "first");
    true
}

fn check_footer(window: &NSWindow) {
    let footer = control(window, "notice")
        .downcast::<NSTextField>()
        .expect("workspace copy notice");
    let measure = NSTextField::labelWithString(
        &footer.stringValue(),
        objc2_foundation::MainThreadMarker::new().expect("AppKit main thread"),
    );
    measure.setFont(footer.font().as_deref());
    let needed = measure.cell().expect("footer measurement").cellSize().width;
    let available = footer
        .bounds()
        .size
        .width
        .min(footer.visibleRect().size.width);
    println!("Offline copy footer needs {needed} pt, has {available} pt");
    assert!(
        needed > 0. && needed <= available,
        "Clipped offline copy footer"
    );
    let hint = footer.toolTip().expect("copy help").to_string();
    assert_eq!(
        hint,
        footer
            .accessibilityLabel()
            .expect("copy accessibility label")
            .to_string()
    );
    assert!(hint.contains("saved") && hint.contains("drafts stay in memory"));
}

struct Return {
    _root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    saved: PathBuf,
    restarted: bool,
    deadline: Instant,
}

impl Return {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let has = |key| find_control(w, key).is_some();
        let table = |key| {
            control(w, key)
                .downcast::<NSTableView>()
                .expect("task column")
        };
        let done = || table("board-done");
        let selected = || {
            assert_eq!(done().selectedRow(), 1);
            assert_eq!(
                control(w, "task-body")
                    .downcast::<NSTextView>()
                    .expect("task description")
                    .string()
                    .to_string(),
                BODY
            );
        };
        let tasks = || {
            press(w, "apps");
            choose(w, "apps-list", "Tasks");
        };
        let capture = |name| super::capture(w, &self.dir, name);
        match step {
            0 => {
                if !has("apps") {
                    return Some(step);
                }
                tasks();
            }
            1 => {
                if !has("board-todo") {
                    return Some(step);
                }
                assert!(!has("task-body"));
                assert_eq!(done().selectedRow(), -1);
                let todo = table("board-todo");
                assert_eq!(todo.selectedRow(), -1);
                if self.restarted {
                    assert_eq!(todo.numberOfRows(), 0);
                    assert_eq!(done().numberOfRows(), 2);
                    assert!(row_name(&done(), 0).contains(TITLE));
                    assert!(row_name(&done(), 1).contains(TITLE));
                    capture("restart");
                    assert!(w.makeFirstResponder(Some(&done())));
                    for _ in 0..2 {
                        send_key(w, "\u{f701}", 125, Mod::Function);
                    }
                    enter(w);
                    selected();
                    capture("reopened");
                    w.setContentSize(NSSize::new(420., 510.));
                    assert!(has("task-body"));
                    capture("reopened-compact");
                    check_footer(w);
                    w.setContentSize(NSSize::new(390., 400.));
                    capture("reopened-short");
                    check_footer(w);
                    press(w, "task-detail-close");
                    assert!(w.firstResponder().as_deref() == Some(&*done()));
                    assert!(done().visibleRect().size.width > 100.);
                    println!("Relaunch opened an unselected board and keyboard Return reopened the moved duplicate by its saved row");
                    return None;
                }
                choose(w, "board-todo", TITLE);
            }
            2 => {
                assert_eq!(table("board-todo").selectedRow(), 0);
                capture("selected");
                for cancel in [true, false] {
                    super::super::dock::move_card(
                        w,
                        "board-todo",
                        "board-done-title",
                        cancel,
                        "▲  Review offline draft",
                    );
                    if cancel {
                        assert_eq!(table("board-todo").selectedRow(), 0);
                        assert_eq!(done().numberOfRows(), 1);
                        assert!(has("task-body"));
                    }
                }
                selected();
            }
            3 => {
                selected();
                capture("dropped");
                assert!(
                    w.firstResponder().as_deref() == Some(&*done()),
                    "Selected drag lost keyboard focus"
                );
                enter(w);
                assert!(!has("task-body"));
                enter(w);
                selected();
                press(w, "tasks-chat");
            }
            4 => {
                assert!(has("draft"));
                tasks();
            }
            5 => {
                selected();
                assert!(
                    w.firstResponder().as_deref() == Some(&*done()),
                    "Tasks did not return to the moved card"
                );
                capture("returned");
            }
            6 => {
                if !verify(&self.saved) {
                    return Some(step);
                }
                println!("Moving a selected card preserved keyboard focus, record identity and the sibling task");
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
                "Task return stalled at step {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(150)).expect("interval"),
                    move || self.drive(next),
                )
                .expect("schedule");
            return;
        }
        drop(self);
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(crate) fn run(mut args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let dir = PathBuf::from(args.next().expect("capture directory"));
    fs::create_dir_all(&dir)?;
    let root = bruhs_os::temp::tempdir()?;
    let source = root.path().join("source");
    let (saved, restarted) = if let Some(destination) = args.next() {
        fs::write(&source, fixture().to_string())?;
        (PathBuf::from(destination), false)
    } else {
        let status = Command::new(std::env::current_exe()?)
            .arg("--task-return")
            .arg(&dir)
            .arg(&source)
            .status()?;
        assert!(status.success(), "Task drag probe failed");
        assert!(verify(&source));
        (root.path().join("reopened"), true)
    };
    let model = bruhs_peel::open_workspace_copy(&source, &saved)?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Return {
            _root: root,
            dir,
            saved,
            restarted,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1600, 950, model)
}
