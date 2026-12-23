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

#[path = "file_browser/links.rs"]
mod links;
use objc2_foundation::{NSPoint, NSRange, NSSize};
use std::sync::atomic::AtomicUsize;
const GONE: &str = "Project folder changed or is unavailable. Choose the folder again.";

#[derive(Clone, Default)]
struct Tree {
    unavailable: Arc<AtomicBool>,
    guides: Arc<AtomicBool>,
    revisions: Arc<AtomicUsize>,
    first_line: Arc<AtomicUsize>,
}

fn lines() -> String {
    (1..=160)
        .map(|n| format!("Line {n:03}  Orchard 🍊\n"))
        .collect()
}

fn position(view: &NSTextView) -> usize {
    let visible = view.visibleRect();
    let at = view.characterIndexForInsertionAtPoint(NSPoint::new(16., visible.origin.y + 8.));
    let line = view
        .string()
        .to_string()
        .encode_utf16()
        .take(at)
        .filter(|v| *v == 10)
        .count()
        + 1;
    println!("Reading line {line} at {visible:?}");
    line
}

fn check_top_line(view: &NSTextView, expected: usize) {
    let index = view
        .string()
        .to_string()
        .split_inclusive('\n')
        .take(expected - 1)
        .map(|s| s.encode_utf16().count())
        .sum();
    // SAFETY: The live read-only text view owns both objects on the main thread.
    let (manager, container) = unsafe {
        (
            view.layoutManager().expect("layout"),
            view.textContainer().expect("container"),
        )
    };
    let glyph = manager.glyphIndexForCharacterAtIndex(index);
    let bounds =
        manager.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container);
    let top = view.textContainerOrigin().y + bounds.origin.y - view.visibleRect().origin.y;
    let center = top + bounds.size.height / 2.;
    println!(
        "Line {expected} first glyph at {top}, center {center}, viewport {:?}",
        view.visibleRect()
    );
    assert!(
        (0.0..18.).contains(&center),
        "Expected line {expected} in the top rendered row"
    );
}

impl Backend for Tree {
    fn supports_api(&self) -> bool {
        true
    }
    fn supports_databases(&self) -> bool {
        true
    }
    fn read(&self, root: &str, read: Read) -> Result<Page, String> {
        assert!(Path::new(root).ends_with("Orchard"));
        if self.unavailable.load(Ordering::Relaxed) {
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
                "src" if self.guides.load(Ordering::Relaxed) => {
                    vec![item("src/guide.rs"), item("src/notes.html")]
                }
                "src" => vec![item("src/lib.rs"), item("src/orchard 🍊.rs")],
                _ => unreachable!(),
            }),
            Read::File(path) if path == "src/guide.rs" => {
                let mut body = lines();
                if matches!(self.revisions.fetch_add(1, Ordering::Relaxed), 1 | 2) {
                    body.insert_str(0, "Updated 🍊 ");
                }
                Page::Source {
                    body,
                    note: String::new(),
                }
            }
            Read::File(path) if path == "src/notes.html" => Page::Source {
                body: "<h1>Orchard</h1>\n<script>ignored()</script>".into(),
                note: concat!(
                    "Scripts and neighboring files are not loaded. ",
                    "This preview shows the first 256 KiB."
                )
                .into(),
            },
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
    let source = || {
        control(w, "panel-content")
            .downcast::<NSTextView>()
            .expect("source")
    };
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
            tree.unavailable.store(true, Ordering::Relaxed);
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
            tree.unavailable.store(false, Ordering::Relaxed);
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
            w.setContentSize(NSSize::new(768., 820.));
            70
        }
        70 => {
            assert_eq!(value("panel-path"), "orchard 🍊.rs");
            snap("opened-compact.png");
            w.setContentSize(NSSize::new(1280., 820.));
            tree.guides.store(true, Ordering::Relaxed);
            press(w, "panel-files");
            8
        }
        8 if present("panel-files-list") => {
            pick(2, 0, "guide.rs");
            9
        }
        9 if present("panel-content") => {
            let text = source();
            assert_eq!(text.string().to_string(), lines());
            assert!(text
                .accessibilityLabel()
                .expect("file name")
                .to_string()
                .contains("guide.rs"));
            assert_eq!(position(&text), 1);
            snap("reading.png");
            w.setContentSize(NSSize::new(768., 820.));
            90
        }
        90 => {
            assert_eq!(position(&source()), 1);
            snap("reading-compact.png");
            w.setContentSize(NSSize::new(1280., 820.));
            91
        }
        91 => {
            let text = source();
            let start = lines()
                .split_inclusive('\n')
                .take(115)
                .collect::<String>()
                .encode_utf16()
                .count();
            text.scrollRangeToVisible(NSRange::new(start, 8));
            text.setSelectedRange(NSRange::new(start, 8));
            10
        }
        10 => {
            let text = source();
            assert_eq!(text.selectedRange().length, 8);
            let line = position(&text);
            assert!(line > 40);
            tree.first_line.store(line, Ordering::Relaxed);
            snap("before-refresh.png");
            check_top_line(&text, line);
            press(w, "panel-refresh");
            11
        }
        11 if present("panel-content") => {
            let text = source();
            assert!(text.string().to_string().starts_with("Updated 🍊 "));
            snap("refreshed.png");
            let expected = tree.first_line.load(Ordering::Relaxed);
            check_top_line(&text, expected);
            assert_eq!(position(&text), expected);
            press(w, "panel-files");
            12
        }
        12 if present("panel-files-list") => {
            press(w, "panel-file");
            13
        }
        13 if present("panel-content") => {
            let text = source();
            snap("returned.png");
            let expected = tree.first_line.load(Ordering::Relaxed);
            check_top_line(&text, expected);
            assert_eq!(position(&text), expected);
            w.setContentSize(NSSize::new(768., 820.));
            14
        }
        14 => {
            let text = source();
            snap("returned-compact.png");
            let expected = tree.first_line.load(Ordering::Relaxed);
            check_top_line(&text, expected);
            w.setContentSize(NSSize::new(1280., 820.));
            press(w, "panel-files");
            15
        }
        15 if present("panel-files-list") => {
            pick(2, 1, "notes.html");
            16
        }
        16 if present("panel-content") => {
            assert_eq!(position(&source()), 1, "new file starts at the top");
            assert!(source()
                .string()
                .to_string()
                .contains("<script>ignored()</script>"));
            snap("html.png");
            w.setContentSize(NSSize::new(768., 820.));
            17
        }
        17 => {
            let note = control(w, "panel-note")
                .downcast::<NSTextField>()
                .expect("notice");
            let message = note.stringValue();
            assert!(message.to_string().contains("256 KiB"));
            let wrapping = NSTextField::wrappingLabelWithString(
                &message,
                objc2::MainThreadMarker::new().expect("main"),
            );
            wrapping.setFont(note.font().as_deref());
            wrapping.setPreferredMaxLayoutWidth(note.frame().size.width);
            let required = wrapping.intrinsicContentSize().height;
            println!("Preview notice {required} in {:?}", note.frame());
            assert!(required <= note.frame().size.height);
            snap("html-compact.png");
            w.setContentSize(NSSize::new(1280., 820.));
            press(w, "panel-close");
            links::launch(w);
            18
        }
        18 if present("board-list") => {
            let list = control(w, "board-list")
                .downcast::<NSTableView>()
                .expect("board list");
            assert!(w.makeFirstResponder(Some(&list)));
            send_key(w, "\u{f729}", 115, Mod::Function);
            enter(w);
            19
        }
        19 if present("board-surface") => {
            links::follow(w);
            20
        }
        20 if present("panel-content") => {
            let text = source();
            let expected = lines()
                .split_inclusive('\n')
                .take(87)
                .collect::<String>()
                .encode_utf16()
                .count();
            let count = lines()
                .lines()
                .skip(87)
                .take(2)
                .collect::<Vec<_>>()
                .join("\n")
                .encode_utf16()
                .count();
            assert_eq!(text.selectedRange(), NSRange::new(expected, count));
            assert!(position(&text) > 1, "jump to linked lines");
            assert_eq!(value("panel-path"), "src/guide.rs:88–89");
            snap("linked.png");
            w.setContentSize(NSSize::new(768., 820.));
            21
        }
        21 => {
            assert_eq!(value("panel-path"), "src/guide.rs:88–89");
            assert_eq!(
                source().selectedRange().length,
                lines()
                    .lines()
                    .skip(87)
                    .take(2)
                    .collect::<Vec<_>>()
                    .join("\n")
                    .encode_utf16()
                    .count()
            );
            assert!(position(&source()) > 1);
            snap("linked-compact.png");
            println!("AppKit project file browser passed");
            std::process::exit(0);
        }
        _ => step,
    };
    assert!(
        start.elapsed() < Duration::from_secs(25),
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
            .with_boards(tree.clone())
            .with_panel(tree.clone()),
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || drive(0, Instant::now(), directory, tree));
    peel::run("Peel checks", 1280, 820, model)
}
