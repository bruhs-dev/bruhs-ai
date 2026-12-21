use super::{
    creation::{capture, row_name},
    mac::{control, enter, find_control, press, schedule_driver, send_key, test_window},
};
use bruhs_models::whiteboard::{BoardDocument, BoardSummary, PortableBoard};
use bruhs_peel::chat::{desktop_with_files, BoardStorage, DesktopServices, FileStore, OpenedBoard};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSSize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TITLES: [&str; 3] = ["Architecture", "Orchard backlog", "Release map"];

#[derive(Clone)]
struct Store {
    project: String,
    boards: Arc<Mutex<Vec<Arc<PortableBoard>>>>,
}
impl BoardStorage for Store {
    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
        assert_eq!(project, self.project);
        Ok(self
            .boards
            .lock()
            .expect("boards")
            .iter()
            .map(|b| b.board.summary())
            .collect())
    }
    fn open(&self, project: &str, id: &str) -> Result<OpenedBoard, String> {
        assert_eq!(project, self.project);
        let data = self
            .boards
            .lock()
            .expect("boards")
            .iter()
            .find(|b| b.board.id == id)
            .cloned()
            .ok_or("Missing board")?;
        Ok(OpenedBoard { data, writer: None })
    }
    fn create(&self, project: &str, board: PortableBoard) -> Result<OpenedBoard, String> {
        assert_eq!(project, self.project);
        assert_eq!(board.board.project_path, project);
        board.validate().expect("valid fixture board");
        let data = Arc::new(board);
        self.boards.lock().expect("boards").push(data.clone());
        Ok(OpenedBoard { data, writer: None })
    }
}
struct Scene {
    _root: bruhs_os::temp::TempDir,
    store: Store,
    deadline: Instant,
    directory: PathBuf,
}
fn title(window: &NSWindow) -> String {
    control(window, "board-title")
        .downcast::<NSTextField>()
        .expect("title")
        .stringValue()
        .to_string()
}
fn launch(window: &NSWindow) {
    press(window, "apps");
    let apps = control(window, "apps-list")
        .downcast::<NSTableView>()
        .expect("apps");
    let row = (0..apps.numberOfRows())
        .find(|i| row_name(&apps, *i).contains("Whiteboard"))
        .expect("Whiteboard app");
    for _ in 0..apps.numberOfRows() {
        if apps.selectedRow() == row {
            break;
        }
        send_key(window, "\u{f701}", 125, Mod::Function);
    }
    assert_eq!(apps.selectedRow(), row);
    enter(window);
}
fn focused(window: &NSWindow, key: &str) {
    assert!(
        window.firstResponder().as_deref() == Some(&*control(window, key)),
        "{key}"
    );
}
fn check_header(w: &NSWindow) {
    for (key, expected) in [("board-status", "Read only"), ("board-title", TITLES[1])] {
        let label = control(w, key)
            .downcast::<NSTextField>()
            .expect("board label");
        let text = label.stringValue();
        assert_eq!(text.to_string(), expected);
        let measuring = NSTextField::labelWithString(
            &text,
            MainThreadMarker::new().expect("AppKit main thread"),
        );
        measuring.setFont(label.font().as_deref());
        let required = measuring
            .cell()
            .expect("label measurement")
            .cellSize()
            .width;
        let available = label.bounds().size.width;
        println!("{key} needs {required} pt, has {available} pt");
        assert!(
            required <= available,
            "{key} clipped: {required} pt in {available} pt"
        );
    }
}
impl Scene {
    fn pair(&self, w: &NSWindow, name: &str) {
        capture(w, &self.directory, &format!("{name}-wide"));
        if name == "board" {
            check_header(w);
        }
        w.setContentSize(NSSize::new(610., 570.));
        assert!(find_control(w, "board-library").is_none());
        capture(w, &self.directory, &format!("{name}-narrow"));
        if name == "board" {
            check_header(w);
        }
        w.setContentSize(NSSize::new(1280., 900.));
    }
    fn advance(&self, step: usize) -> Option<usize> {
        let w = test_window();
        let shown = |key| find_control(&w, key).is_some();
        match step {
            0 => launch(&w),
            1 => {
                if !shown("board-empty-new") {
                    return Some(step);
                }
                assert!(shown("board-library"));
                assert_eq!(
                    control(&w, "board-choose-project")
                        .accessibilityLabel()
                        .expect("project")
                        .to_string(),
                    "Orchard"
                );
                self.pair(&w, "empty");
                press(&w, "board-tools");
                let commands = control(&w, "board-commands")
                    .downcast::<NSTableView>()
                    .expect("catalog commands");
                assert_eq!(commands.numberOfRows(), 3);
                send_key(&w, "\u{1b}", 53, Mod::empty());
                for (n, title) in (0..).zip(TITLES) {
                    let board = BoardDocument::empty(
                        format!("00000000-0000-4000-8000-00000000000{n}"),
                        self.store.project.clone(),
                        title.into(),
                        100 - n,
                    );
                    self.store
                        .create(
                            &self.store.project,
                            PortableBoard {
                                board,
                                payloads: Default::default(),
                            },
                        )
                        .expect("seed");
                }
                press(&w, "board-refresh");
            }
            2 => {
                if !shown("board-list") {
                    return Some(step);
                }
                let list = control(&w, "board-list")
                    .downcast::<NSTableView>()
                    .expect("boards");
                assert_eq!(list.numberOfRows(), 3);
                for (i, title) in (0..).zip(TITLES) {
                    let name = row_name(&list, i);
                    assert!(name.contains(title) && name.contains("0 shapes"), "{name}");
                }
                self.pair(&w, "populated");
                focused(&w, "board-list");
                send_key(&w, "\u{f701}", 125, Mod::Function);
                assert_eq!(list.selectedRow(), 1);
                enter(&w);
            }
            3 => {
                if !shown("board-surface") {
                    return Some(step);
                }
                focused(&w, "board-surface");
                assert_eq!(title(&w), TITLES[1]);
                self.pair(&w, "board");
                press(&w, "board-file");
                capture(&w, &self.directory, "file");
                let search = control(&w, "board-command-search")
                    .downcast::<NSTextField>()
                    .expect("search");
                assert!(search.currentEditor().is_some());
                super::native::search(&search, "Import Mermaid");
                enter(&w);
                assert!(shown("board-dialog-editor"));
                capture(&w, &self.directory, "mermaid");
                send_key(&w, "\u{1b}", 53, Mod::empty());
                focused(&w, "board-surface");
                press(&w, "board-library");
            }
            4 => {
                if !shown("board-index") {
                    return Some(step);
                }
                assert!(shown("knowledge-search"));
                press(&w, "board-index");
                assert_eq!(title(&w), TITLES[1]);
                focused(&w, "board-surface");
                press(&w, "board-chat");
                launch(&w);
            }
            5 => {
                assert_eq!(title(&w), TITLES[1]);
                focused(&w, "board-surface");
                press(&w, "board-back");
            }
            6 => {
                if !shown("board-list") {
                    return Some(step);
                }
                press(&w, "board-new");
            }
            7 => {
                if !shown("board-surface") {
                    return Some(step);
                }
                assert_eq!(title(&w), "Untitled board");
                assert_eq!(self.store.boards.lock().expect("boards").len(), 4);
                focused(&w, "board-surface");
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
                "Board library stalled at {step}"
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
            println!("AppKit board library passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(directory: PathBuf) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    let store = Store {
        project: project.canonicalize()?.to_string_lossy().into_owned(),
        boards: Arc::default(),
    };
    let path = root.path().join("desktop.json");
    fs::write(&path, br#"{"threads":[]}"#)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_history(path)
        .with_boards(store.clone());
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_: &Path| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            _root: root,
            store,
            deadline: Instant::now() + Duration::from_secs(30),
            directory,
        }
        .drive(0);
    });
    peel::run("Peel checks", 1280, 900, model)
}
