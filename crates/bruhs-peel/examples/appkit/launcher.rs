use super::{
    creation::{assert_visible, capture},
    mac::{
        control, draft, drag_panel, enter, find_control, press, schedule_driver, send_key,
        test_window,
    },
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags as Mod, NSScrollView, NSTableView,
    NSTextInputClient, NSWindow,
};
use objc2_foundation::{NSRange, NSSize, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn fixture(root: bruhs_os::temp::TempDir, project: &Path) -> std::io::Result<impl peel::App> {
    let data = root.path().to_owned();
    let services = DesktopServices::from(FileStore::new(
        move |_, _| panic!("unexpected upload in fixture {}", root.path().display()),
        |_| false,
    ));
    desktop_with_files(
        Some(&data),
        Some(project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        super::chat::with_tools(services),
        |_| unreachable!(),
    )
}

fn tab(window: &NSWindow, key: &str, name: &str) -> Retained<NSButton> {
    let view = control(window, key)
        .downcast::<NSButton>()
        .expect("panel button");
    let cell = view.cell().expect("AppKit cell");
    assert!(view.isEnabled() && cell.isAccessibilityElement());
    assert_eq!(
        cell.accessibilityLabel().expect("spoken name").to_string(),
        name
    );
    assert_eq!(view.accessibilityLabel().expect("label").to_string(), name);
    let required = cell.cellSize().width;
    println!(
        "Panel action {key} = {name}, frame {:?}, visible {:?}, cell width {required}",
        view.frame(),
        view.visibleRect()
    );
    if matches!(key, "panel-files" | "panel-diff") {
        assert!(required <= view.frame().size.width, "clipped {key}");
    }
    view
}

fn menu(window: &NSWindow, dir: &Path, frame: &str) {
    let add = tab(window, "panel-add", "Add panel tab");
    assert_visible(&add, "add");
    assert!(window.makeFirstResponder(Some(&add)));
    enter(window);
    assert!(find_control(window, "panel-diff").is_none());
    assert!(find_control(window, "panel-files").is_none());
    for key in ["panel-terminal", "panel-preview", "panel-tasks"] {
        assert_visible(&control(window, key), key);
    }
    capture(window, dir, frame);
    send_key(window, "\u{f701}", 125, Mod::Function);
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "panel-tasks")));
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "panel-add")));
}

fn reopen(root: &Path) -> bool {
    let Some(path) = fs::read_dir(root.join("peel"))
        .expect("fixture storage")
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
    else {
        return false;
    };
    let bytes = fs::read(&path).expect("saved state");
    let saved: serde_json::Value = serde_json::from_slice(&bytes).expect("checkpoint");
    if saved["right_panel_width"].as_f64() != Some(640.) {
        return false;
    }
    let snapshot = bruhs_os::temp::tempdir().expect("snapshot root");
    let copy = snapshot.path();
    fs::create_dir_all(copy.join("peel")).expect("snapshot");
    fs::write(
        copy.join("peel")
            .join(path.file_name().expect("fixture file")),
        bytes,
    )
    .expect("checkpoint copy");
    let mut ui = peel::Session::new(
        fixture(snapshot, &root.join("Orchard")).expect("restored session"),
        1280.,
        740.,
    );
    assert!(ui.input("panel-toggle", peel::Input::Activate));
    assert!(ui.node("panel-launcher").is_some());
    assert_eq!(
        ui.node("panel-resize").expect("restored divider").bounds.x,
        636.
    );
    println!("Reopened saved width 640 without starting any services");
    true
}

struct Scene {
    root: PathBuf,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "panel-content",
            "panel-files-list",
            "panel-content",
            "panel-files-list",
            "panel-files-list",
            "panel-launcher",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let resize = |width| w.setContentSize(NSSize::new(width, 740.));
        let split = || control(w, "panel-resize").frame().origin.x;
        match step {
            0 => {
                let editor = draft(w);
                assert!(w.makeFirstResponder(Some(&editor)));
                // SAFETY: The insertion replaces an empty range in this synthetic draft.
                unsafe {
                    editor.insertText_replacementRange(
                        &NSString::from_str("keep 🍊"),
                        NSRange::new(0, 0),
                    );
                }
                editor.setSelectedRange(NSRange::new(5, 2));
                press(w, "panel-toggle");
                assert_eq!(split(), 736.);
                for (width, frame) in [(1280., "wide-launcher"), (768., "compact-launcher")] {
                    resize(width);
                    for key in [
                        "panel-launcher",
                        "panel-terminal",
                        "panel-diff",
                        "panel-files",
                        "panel-preview",
                        "panel-tasks",
                    ] {
                        assert_visible(&control(w, key), key);
                    }
                    capture(w, &self.dir, frame);
                }
                resize(1280.);
                send_key(w, "d", 2, Mod::empty());
            }
            1 => {
                press(w, "panel-add");
                send_key(w, "f", 3, Mod::empty());
            }
            2 => {
                let list = control(w, "panel-files-list")
                    .downcast::<NSTableView>()
                    .expect("project files");
                assert_eq!(list.numberOfRows(), 1);
                assert_visible(&tab(w, "panel-files", "Files panel, selected"), "files");
                assert_visible(&tab(w, "panel-remove", "Close Files tab"), "remove");
                assert_visible(
                    &tab(w, "panel-remove-diff", "Close Diff tab"),
                    "remove diff",
                );
                capture(w, &self.dir, "wide-files");
                menu(w, &self.dir, "wide-menu");
                drag_panel(w, 742., 642.);
                assert_eq!(split(), 636.);
                capture(w, &self.dir, "wide-resized");
                resize(768.);
                assert_eq!(split(), 604.);
                let files = tab(w, "panel-files", "Files panel, selected");
                assert_visible(&files, "compact files");
                assert_visible(&tab(w, "panel-remove", "Close Files tab"), "compact remove");
                assert_visible(&tab(w, "panel-close", "Close panel"), "compact close");
                capture(w, &self.dir, "compact-files");
                menu(w, &self.dir, "compact-menu");
                let scroll = control(w, "panel-tabs-files")
                    .downcast::<NSScrollView>()
                    .expect("horizontal strip");
                assert_eq!(
                    scroll.accessibilityLabel().expect("strip").to_string(),
                    "Panel tabs"
                );
                let doc = scroll.documentView().expect("tab buttons");
                println!(
                    "Panel tabs {:?} document {:?}",
                    scroll.frame(),
                    doc.visibleRect()
                );
                assert_eq!(doc.visibleRect().origin.y, 0.);
                assert_eq!(doc.visibleRect().origin.x, 0.);
                assert!(w.makeFirstResponder(Some(&*control(w, "panel-files"))));
                send_key(w, "\u{f703}", 124, Mod::Function);
                let diff = tab(w, "panel-diff", "Diff panel");
                assert!(w.firstResponder().as_deref() == Some(&*diff));
                assert!(doc.visibleRect().origin.x > 0.);
                assert_eq!(doc.visibleRect().origin.y, 0.);
                assert_visible(&diff, "revealed diff");
                capture(w, &self.dir, "compact-keyboard");
                enter(w);
            }
            3 => {
                assert_visible(&tab(w, "panel-diff", "Diff panel, selected"), "active Diff");
                assert!(w.makeFirstResponder(Some(&*control(w, "panel-diff"))));
                send_key(w, "\u{f703}", 124, Mod::Function);
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "panel-files")));
                send_key(w, " ", 49, Mod::empty());
            }
            4 => {
                assert_visible(
                    &tab(w, "panel-files", "Files panel, selected"),
                    "active Files",
                );
                resize(1280.);
                assert_eq!(split(), 636.);
                let close = tab(w, "panel-remove-diff", "Close Diff tab");
                let _ = close
                    .cell()
                    .expect("close action")
                    .accessibilityPerformPress();
            }
            5 => {
                if find_control(w, "panel-diff").is_some() {
                    return Some(step);
                }
                tab(w, "panel-files", "Files panel, selected");
                resize(640.);
                assert!(find_control(w, "panel-resize").is_none());
                capture(w, &self.dir, "overlay-files");
                let close = tab(w, "panel-remove", "Close Files tab");
                assert!(w.makeFirstResponder(Some(&close)));
                enter(w);
            }
            6 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "panel-terminal")));
                assert!(find_control(w, "panel-remove").is_none());
                resize(1280.);
                assert_eq!(split(), 636.);
                press(w, "panel-close");
            }
            7 => {
                let editor = draft(w);
                assert!(w.firstResponder().as_deref() == Some(&*editor));
                assert_eq!(editor.string().to_string(), "keep 🍊");
                assert_eq!(
                    NSTextInputClient::selectedRange(&*editor),
                    NSRange::new(5, 2)
                );
                if !reopen(&self.root) {
                    return Some(step);
                }
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "Launcher stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(95)).expect("delay"),
                    move || self.drive(next),
                )
                .expect("schedule driver");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit panel launcher passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let data = root.path().to_owned();
    let model = fixture(root, &project)?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            root: data,
            dir,
            deadline: Instant::now() + Duration::from_secs(40),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 740, model)
}
