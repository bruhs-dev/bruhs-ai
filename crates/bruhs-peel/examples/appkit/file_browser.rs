use super::mac::{
    control, enter, find_control, press, save_window, schedule_driver, send_key, test_window,
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{Backend, Entry, Page, Read, Snapshot},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView,
};
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const GONE: &str = "Project folder changed or is unavailable. Choose the folder again.";

#[derive(Clone, Default)]
struct Tree(Arc<AtomicBool>);

impl Backend for Tree {
    fn supports_api(&self) -> bool {
        true
    }
    fn supports_databases(&self) -> bool {
        true
    }
    fn read(&self, root: &str, read: Read) -> Result<Page, String> {
        assert!(Path::new(root).ends_with("Orchard"));
        if self.0.load(Ordering::Relaxed) {
            return Err(GONE.into());
        }
        let item = |path: &str| Entry {
            name: path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .expect("filename")
                .into(),
            path: path.trim_end_matches('/').into(),
            directory: path.ends_with('/'),
        };
        Ok(match read {
            Read::Folder(path) => Page::Folder(match path.as_str() {
                "" => vec![
                    item("empty/"),
                    item("src/"),
                    item("Café notes.md"),
                    item("README.md"),
                ],
                "empty" => vec![],
                "src" => vec![item("src/lib.rs"), item("src/orchard 🍊.rs")],
                _ => unreachable!(),
            }),
            Read::File(path) if path == "src/orchard 🍊.rs" => Page::Source {
                body: "fn orchard() { /* 🍊 */ }".into(),
                note: String::new(),
            },
            _ => unreachable!(),
        })
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

fn drive(step: usize, start: Instant, dir: PathBuf, tree: Tree) {
    let window = test_window();
    let w = &*window;
    let snap = |name: &str| save_window(w, &dir.join(name));
    let present = |key| find_control(w, key).is_some();
    let value = |key| {
        control(w, key)
            .downcast::<NSTextField>()
            .expect("label")
            .stringValue()
            .to_string()
    };
    let pick = |count, index, name: &str| {
        let list = control(w, "panel-files-list")
            .downcast::<NSTableView>()
            .expect("file table");
        assert_eq!(list.numberOfRows(), count);
        let cell = list
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("mounted file");
        assert!(
            cell.accessibilityLabel()
                .is_some_and(|s| s.to_string().contains(name)),
            "missing file name {name}"
        );
        assert!((cell.frame().size.height - 32.).abs() <= 2.);
        assert!(w.makeFirstResponder(Some(&list)));
        send_key(w, "\u{f729}", 115, Mod::Function);
        for _ in 0..index {
            send_key(w, "\u{f701}", 125, Mod::Function);
        }
        assert_eq!(list.selectedRow(), index);
        enter(w);
    };
    let next = match step {
        0 => {
            press(w, "panel-toggle");
            send_key(w, "f", 3, Mod::empty());
            1
        }
        1 if present("panel-files-list") => {
            assert_eq!(value("panel-path"), "Project");
            snap("root.png");
            pick(4, 0, "empty");
            2
        }
        2 if present("panel-note") => {
            assert_eq!(value("panel-note"), "This folder is empty.");
            snap("empty.png");
            press(w, "panel-up");
            3
        }
        3 if present("panel-files-list") => {
            pick(4, 1, "src");
            4
        }
        4 if present("panel-files-list") && value("panel-path") == "src" => {
            snap("source.png");
            tree.0.store(true, Ordering::Relaxed);
            press(w, "panel-refresh");
            5
        }
        5 if present("panel-error") => {
            assert_eq!(value("panel-error"), GONE);
            assert!(!present("panel-files-list") && !present("panel-content"));
            let alert = control(w, "panel-error")
                .downcast::<NSTextField>()
                .expect("error field");
            assert_eq!(
                alert.lineBreakMode(),
                objc2_app_kit::NSLineBreakMode::ByWordWrapping
            );
            let wrapping = NSTextField::wrappingLabelWithString(
                &alert.stringValue(),
                objc2::MainThreadMarker::new().expect("main thread"),
            );
            wrapping.setFont(alert.font().as_deref());
            wrapping.setPreferredMaxLayoutWidth(alert.frame().size.width);
            assert!(wrapping.intrinsicContentSize().height <= alert.frame().size.height);
            snap("failed.png");
            tree.0.store(false, Ordering::Relaxed);
            press(w, "panel-refresh");
            6
        }
        6 if present("panel-files-list") => {
            pick(2, 1, "orchard 🍊.rs");
            7
        }
        7 if present("panel-content") => {
            let text = control(w, "panel-content")
                .downcast::<NSTextView>()
                .expect("source");
            assert_eq!(text.string().to_string(), "fn orchard() { /* 🍊 */ }");
            snap("opened.png");
            println!("AppKit project file browser passed");
            std::process::exit(0);
        }
        _ => step,
    };
    assert!(
        start.elapsed() < Duration::from_secs(12),
        "file browser step {step}"
    );
    let due = DispatchTime::try_from(Duration::from_millis(85)).expect("delay");
    DispatchQueue::main()
        .after(due, move || drive(next, start, dir, tree))
        .expect("next step");
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let orchard = root.path().join("Orchard");
    std::fs::create_dir(&orchard)?;
    let tree = Tree::default();
    let model = desktop_with_files(
        None,
        Some(&orchard),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
            .with_panel(tree.clone()),
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || drive(0, Instant::now(), directory, tree));
    peel::run("Peel checks", 1280, 820, model)
}
