use super::{
    creation::{capture, row_name},
    mac::{control, enter, find_control, press, schedule_driver, send_key, test_window},
};
use bruhs_models::whiteboard::{BoardDocument, BoardSummary, PortableBoard};
use bruhs_peel::chat::{
    desktop_with_files, BoardSave, BoardStorage, DesktopServices, FileStore, OpenedBoard,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView, NSWindow,
};
use objc2_foundation::{MainThreadMarker, NSSize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[path = "board_library/proposals.rs"]
pub(super) mod proposals;
#[path = "board_library/recovery.rs"]
mod recovery;

const TITLES: [&str; 3] = ["Architecture", "Orchard backlog", "Release map"];

#[derive(Clone)]
struct Store {
    project: String,
    boards: Arc<Mutex<Vec<Arc<PortableBoard>>>>,
}

impl BoardSave for Store {
    fn put_asset(
        &self,
        _: &bruhs_models::whiteboard::Asset,
        _: &bruhs_models::whiteboard::AssetPayload,
    ) -> Result<(), String> {
        panic!("No assets in this fixture")
    }
    fn save(&self, document: Arc<BoardDocument>) -> Result<(), String> {
        assert_eq!(document.project_path, self.project);
        let mut boards = self.boards.lock().expect("boards");
        let board = boards
            .iter_mut()
            .find(|b| b.board.id == document.id)
            .expect("saved board");
        assert_eq!(board.board.title, TITLES[1]);
        Arc::make_mut(board).board.clone_from(&document);
        drop(boards);
        Ok(())
    }
}
fn click_blank(window: &NSWindow) {
    use objc2_app_kit::{NSEvent, NSEventType};
    let canvas = control(window, "board-surface");
    let point = canvas.convertPoint_toView(objc2_foundation::NSPoint::new(4., 4.), None);
    let event = |kind| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,point,Mod::empty(),0.,window.windowNumber(),None,1,1,1.
    ).expect("blank canvas click")
    };
    canvas.mouseDown(&event(NSEventType::LeftMouseDown));
    canvas.mouseUp(&event(NSEventType::LeftMouseUp));
    assert!(find_control(window, "board-edit").is_none());
}

fn edit_with_pointer(w: &NSWindow) {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    click_blank(w);
    let canvas = control(w, "board-surface");
    let height = canvas.bounds().size.height;
    let point = canvas.convertPoint_toView(NSPoint::new(107., height * 0.5 - 22.), None);
    let event = |kind, point, count| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,point,Mod::empty(),0.,w.windowNumber(),None,1,count,1.
        ).expect("shape click")
    };
    canvas.mouseDown(&event(NSEventType::LeftMouseDown, point, 1));
    assert_eq!(canvas.bounds().size.height, height);
    canvas.mouseDragged(&event(
        NSEventType::LeftMouseDragged,
        NSPoint::new(point.x + 32., point.y + 12.),
        1,
    ));
    assert_eq!(canvas.bounds().size.height, height);
    assert!(canvas
        .accessibilityLabel()
        .expect("shape accessibility label")
        .to_string()
        .contains("1 selected: Collect"));
    canvas.mouseUp(&event(NSEventType::LeftMouseUp, point, 1));
    assert_eq!(canvas.bounds().size.height, height - 36.);
    click_blank(w);
    assert_eq!(canvas.bounds().size.height, height);
    canvas.mouseDown(&event(NSEventType::LeftMouseDown, point, 1));
    canvas.mouseUp(&event(NSEventType::LeftMouseUp, point, 1));
    assert_eq!(canvas.bounds().size.height, height - 36.);
    canvas.mouseDown(&event(NSEventType::LeftMouseDown, point, 2));
    focused(w, "board-dialog-editor");
    println!("Pointer drag held at {height} pt. Double-click opened Collect after a 36 pt selection row appeared.");
}

fn populate(board: &mut BoardDocument) {
    use bruhs_models::whiteboard::{Color, Endpoint, Point, Rect, Shape, ShapeKind};
    for (z, key, x, title, kind, fill) in [
        (
            0,
            "collect",
            0.,
            "Collect",
            ShapeKind::Rectangle,
            Color::rgb(33, 54, 52),
        ),
        (
            1,
            "review",
            238.,
            "Review",
            ShapeKind::Ellipse,
            Color::rgb(67, 47, 35),
        ),
        (
            2,
            "ship",
            476.,
            "Ship",
            ShapeKind::Rectangle,
            Color::rgb(49, 45, 74),
        ),
    ] {
        let mut shape = Shape::node(
            key.into(),
            kind,
            Rect::new(x, 0., 160., 90.),
            z,
            title.into(),
        );
        shape.style.fill = Some(fill);
        board.shapes.insert(key.into(), shape);
    }
    for (z, key, from, to) in [
        (3, "first", "collect", "review"),
        (4, "second", "review", "ship"),
    ] {
        let mut edge = Shape::node(
            key.into(),
            ShapeKind::Arrow {
                start: Endpoint::bound(from.into(), Point::new(1., 0.5)),
                end: Endpoint::bound(to.into(), Point::new(0., 0.5)),
            },
            Rect::default(),
            z,
            String::new(),
        );
        edge.style.fill = None;
        board.shapes.insert(key.into(), edge);
    }
    board.validate().expect("valid Orchard scene");
}
impl BoardStorage for Store {
    fn agent_board(&self, project: &str, id: &str) -> Result<BoardDocument, String> {
        assert_eq!(project, self.project);
        self.boards
            .lock()
            .expect("boards")
            .iter()
            .find(|item| item.board.id == id)
            .map(|item| item.board.clone())
            .ok_or_else(|| "Unknown board".into())
    }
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
        let writer = (data.board.title == TITLES[1] && !data.board.shapes.is_empty())
            .then(|| Arc::new(self.clone()) as Arc<dyn BoardSave>);
        let writer = if data.board.title == "Mermaid board" {
            Some(
                Arc::new(recovery::Writer::new(self.clone(), data.board.revision))
                    as Arc<dyn BoardSave>,
            )
        } else {
            writer
        };
        Ok(OpenedBoard { data, writer })
    }
    fn create(&self, project: &str, board: PortableBoard) -> Result<OpenedBoard, String> {
        assert_eq!(project, self.project);
        assert_eq!(board.board.project_path, project);
        board.validate().expect("valid fixture board");
        let data = Arc::new(board);
        self.boards.lock().expect("boards").push(data.clone());
        self.open(project, &data.board.id)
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
pub(super) fn launch(window: &NSWindow) {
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
fn sharing(w: &NSWindow, name: &str, enabled: bool) {
    let button = control(w, "board-share")
        .downcast::<objc2_app_kit::NSButton>()
        .expect("agent access");
    assert_eq!(button.title().to_string(), name);
    assert_eq!(button.isEnabled(), enabled);
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*button)
            .expect("agent access action")
            .to_string(),
        name
    );
    let min = bruhs_ui::controls::Controls::small_width(name, false);
    assert!(button.bounds().size.width >= f64::from(min));
}
fn check_header(w: &NSWindow) {
    sharing(w, "Share with agents", false);
    check_label(w, "board-revision", "Another window owns this board");
    for (key, expected) in [("board-status", "Read only"), ("board-title", TITLES[1])] {
        check_label(w, key, expected);
    }
}
fn check_label(w: &NSWindow, key: &str, expected: &str) {
    let label = control(w, key)
        .downcast::<NSTextField>()
        .expect("board label");
    let text = label.stringValue();
    assert_eq!(text.to_string(), expected);
    let measuring =
        NSTextField::labelWithString(&text, MainThreadMarker::new().expect("AppKit main thread"));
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
fn check_footer(directory: &Path) {
    use objc2_app_kit::NSBitmapImageRep;
    use objc2_foundation::NSData;
    let read = |name: &str| {
        let bytes = fs::read(directory.join(format!("{name}-wide.png"))).expect("saved board");
        NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&bytes)).expect("board pixels")
    };
    let before = read("selected");
    let after = read("files");
    let (width, height) = (before.pixelsWide(), before.pixelsHigh());
    assert_eq!((after.pixelsWide(), after.pixelsHigh()), (width, height));
    let scale = height / 900;
    assert!(scale > 0);
    for y in (height - 32 * scale..height).step_by(4) {
        for x in (0..width).step_by(4) {
            assert_eq!(
                before.colorAtX_y(x, y).expect("hint pixel"),
                after.colorAtX_y(x, y).expect("File hint pixel"),
                "Board drawing covered the keyboard hints at {x}, {y}"
            );
        }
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
    fn saved(&self, revision: u64) -> bool {
        let w = test_window();
        let status = control(&w, "board-status")
            .downcast::<NSTextField>()
            .expect("status");
        status.stringValue().to_string() == "Saved"
            && self.store.boards.lock().expect("boards")[1].board.revision == revision
    }
    fn review(&self, w: &NSWindow, size: &str) {
        let snap = |name: &str| capture(w, &self.directory, &format!("{name}-{size}"));
        sharing(w, "Share with agents", true);
        check_label(w, "board-status", "Saved");
        check_label(w, "board-title", TITLES[1]);
        check_label(w, "board-hint-next", "Tab: next shape");
        check_label(w, "board-hint-edit", "Enter: edit");
        check_label(w, "board-hint-create", "R then Enter: create");
        let height = control(w, "board-surface").bounds().size.height;
        assert!(find_control(w, "board-redo").is_none());
        snap("canvas");
        send_key(w, "\t", 48, Mod::empty());
        let surface = control(w, "board-surface");
        let label = surface
            .accessibilityLabel()
            .expect("canvas label")
            .to_string();
        assert!(label.contains("1 selected: Collect"), "{label}");
        assert_eq!(surface.bounds().size.height, height - 36.);
        check_label(w, "board-selection-title", "Selection");
        snap("selected");
        for (key, dialog) in [
            ("board-edit", "board-dialog-editor"),
            ("board-connect", "board-dialog-field"),
            ("board-link", "board-link-types"),
        ] {
            press(w, key);
            assert!(find_control(w, dialog).is_some(), "{dialog}");
            send_key(w, "\u{1b}", 53, Mod::empty());
            focused(w, "board-surface");
        }
        let menu = || {
            control(w, "board-commands")
                .downcast::<NSTableView>()
                .expect("file actions")
        };
        let field = || {
            control(w, "board-command-search")
                .downcast::<NSTextField>()
                .expect("file search")
        };
        press(w, "board-file");
        check_label(w, "board-title", TITLES[1]);
        let search = field();
        assert!(search.currentEditor().is_some());
        let all = menu();
        assert_eq!(all.numberOfRows(), 7);
        assert_eq!(all.rowHeight(), 28.);
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*search)
                .expect("File search label")
                .to_string(),
            "Search commands"
        );
        let width = search.bounds().size.width + 22.;
        assert!(
            (all.bounds().size.width - width).abs() <= 1.,
            "File actions {:?} vs {width}",
            all.bounds().size
        );
        assert!((control(w, "board-dialog-cancel").bounds().size.width - width).abs() <= 1.);
        for (i, name) in (0..).zip([
            "Import board",
            "Import Mermaid",
            "Export Mermaid",
            "Export portable JSON",
            "Export SVG",
            "Export PNG",
            "Save a copy",
        ]) {
            let actual = row_name(&all, i);
            assert!(actual.contains(name), "File row {i}: {actual} vs {name}");
        }
        snap("files");
        if size == "wide" {
            check_footer(&self.directory);
        }
        check_label(w, "board-hint-next", "Tab: next shape");
        check_label(w, "board-hint-create", "R then Enter: create");
        super::native::search(&search, "Export");
        let exports = menu();
        assert_eq!(exports.numberOfRows(), 4);
        send_key(w, "\u{f701}", 125, Mod::empty());
        assert_eq!(exports.selectedRow(), 1);
        assert!(row_name(&exports, 1).contains("Export portable JSON"));
        snap("exports");
        send_key(w, "\u{1b}", 53, Mod::empty());
        focused(w, "board-surface");
        press(w, "board-file");
        super::native::search(&field(), "no matching action");
        assert!(find_control(w, "board-commands").is_none());
        check_label(w, "board-command-empty", "No matching commands");
        press(w, "board-dialog-cancel");
        focused(w, "board-surface");
        press(w, "board-file");
        super::native::search(&field(), "Import Mermaid");
        assert_eq!(menu().numberOfRows(), 1);
        assert!(row_name(&menu(), 0).contains("Import Mermaid"));
        enter(w);
        let editor = control(w, "board-dialog-editor")
            .downcast::<NSTextView>()
            .expect("Mermaid editor");
        assert_eq!(
            editor.string().to_string(),
            "flowchart LR\n  Browser --> API\n  API --> Database"
        );
        super::creation::replace(&editor, "unsupported syntax");
        press(w, "board-dialog-apply");
        assert!(find_control(w, "board-dialog-error").is_some());
        assert_eq!(editor.string().to_string(), "unsupported syntax");
        super::creation::replace(
            &editor,
            "flowchart LR\n  Browser --> API\n  API --> Database",
        );
        press(w, "board-dialog-apply");
        focused(w, "board-import-cancel");
        let preview = control(w, "board-import-preview");
        let label = preview
            .accessibilityLabel()
            .expect("preview label")
            .to_string();
        assert!(
            label.contains("5 editable shapes") && label.contains("Private copy"),
            "{label}"
        );
        assert_eq!(self.store.boards.lock().expect("boards").len(), 4);
        for key in ["board-import-cancel", "board-import-accept"] {
            assert!(
                (control(w, key).bounds().size.width - preview.bounds().size.width).abs() <= 1.
            );
        }
        snap("preview");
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
                {
                    let mut boards = self.store.boards.lock().expect("boards");
                    let board = boards
                        .iter_mut()
                        .find(|b| b.board.title == TITLES[1])
                        .expect("fixture board");
                    populate(&mut Arc::make_mut(board).board);
                    drop(boards);
                }
                press(&w, "board-back");
            }
            8 => {
                if !shown("board-list") {
                    return Some(step);
                }
                let list = control(&w, "board-list")
                    .downcast::<NSTableView>()
                    .expect("boards");
                let i = (0..list.numberOfRows())
                    .find(|i| row_name(&list, *i).contains(TITLES[1]))
                    .expect("backlog");
                assert!(row_name(&list, i).contains("5 shapes"));
                for _ in 0..list.numberOfRows() {
                    if list.selectedRow() == i {
                        break;
                    }
                    if list.selectedRow() > i {
                        send_key(&w, "\u{f700}", 126, Mod::Function);
                    } else {
                        send_key(&w, "\u{f701}", 125, Mod::Function);
                    }
                }
                assert_eq!(list.selectedRow(), i);
                enter(&w);
            }
            9 => {
                if !shown("board-surface") {
                    return Some(step);
                }
                assert_eq!(title(&w), TITLES[1]);
                w.setContentSize(NSSize::new(834., 570.));
                press(&w, "board-fit");
                sharing(&w, "Share with agents", true);
                check_label(&w, "board-hint-create", "R then Enter: create");
                capture(&w, &self.directory, "rail-canvas");
                w.setContentSize(NSSize::new(640., 570.));
                press(&w, "board-tools");
                let commands = control(&w, "board-commands")
                    .downcast::<NSTableView>()
                    .expect("commands");
                assert_eq!(
                    usize::try_from(commands.numberOfRows()).expect("number of commands"),
                    bruhs_models::whiteboard::BoardCommand::all().count()
                );
                capture(&w, &self.directory, "rail-commands");
                send_key(&w, "\u{1b}", 53, Mod::empty());
                focused(&w, "board-surface");
                for (size, width, height) in [("wide", 1280., 900.), ("narrow", 610., 570.)] {
                    w.setContentSize(NSSize::new(width, height));
                    press(&w, "board-fit");
                    focused(&w, "board-surface");
                    self.review(&w, size);
                    if size == "wide" {
                        press(&w, "board-import-cancel");
                        focused(&w, "board-surface");
                        click_blank(&w);
                    }
                }
                send_key(&w, "\u{1b}", 53, Mod::empty());
                focused(&w, "board-surface");
                edit_with_pointer(&w);
                let editor = control(&w, "board-dialog-editor")
                    .downcast::<NSTextView>()
                    .expect("shape editor");
                assert_eq!(editor.string().to_string(), "Collect");
                super::creation::replace(&editor, "Gather");
                press(&w, "board-dialog-apply");
                focused(&w, "board-surface");
            }
            10 => {
                if !self.saved(1) {
                    return Some(step);
                }
                send_key(&w, "c", 8, Mod::empty());
                super::creation::type_field(&w, "board-dialog-field", "Next node text", "Organize");
                enter(&w);
                focused(&w, "board-surface");
            }
            11 => {
                if !self.saved(2) {
                    return Some(step);
                }
                {
                    let boards = self.store.boards.lock().expect("boards");
                    let board = &boards[1].board;
                    assert_eq!(board.shapes["collect"].text, "Gather");
                    assert!(board.shapes.values().any(|s| s.text == "Organize"));
                    assert_eq!(board.shapes.len(), 7);
                    drop(boards);
                }
                press(&w, "board-fit");
                capture(&w, &self.directory, "connected-overlap");
                for (count, expected) in [(0, "Organize"), (2, "Review")] {
                    for _ in 0..count {
                        send_key(&w, "\t", 48, Mod::empty());
                    }
                    press(&w, "board-edit");
                    let editor = control(&w, "board-dialog-editor")
                        .downcast::<NSTextView>()
                        .expect("overlapping shape editor");
                    assert_eq!(editor.string().to_string(), expected);
                    send_key(&w, "\u{1b}", 53, Mod::empty());
                    focused(&w, "board-surface");
                }
                press(&w, "board-undo");
            }
            12 => {
                if !self.saved(3) {
                    return Some(step);
                }
                let redo = control(&w, "board-redo")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("redo");
                assert!(redo.isEnabled());
                assert_eq!(redo.title().to_string(), "Redo");
                capture(&w, &self.directory, "redo");
                click_blank(&w);
                send_key(&w, "\t", 48, Mod::Shift);
                let label = control(&w, "board-surface")
                    .accessibilityLabel()
                    .expect("shape")
                    .to_string();
                assert!(label.contains("1 selected: Ship"), "{label}");
                press(&w, "board-connect");
                super::creation::type_field(&w, "board-dialog-field", "Next node text", "Archive");
                enter(&w);
            }
            13 => {
                if !self.saved(4) {
                    return Some(step);
                }
                {
                    let boards = self.store.boards.lock().expect("boards");
                    let board = &boards[1].board;
                    assert_eq!(board.shapes.len(), 7);
                    assert!(!board.shapes.values().any(|s| s.text == "Organize"));
                    let next = board
                        .shapes
                        .values()
                        .find(|s| s.text == "Archive")
                        .expect("new node");
                    assert!(next.rect.x > board.shapes["ship"].rect.right());
                    drop(boards);
                }
                press(&w, "board-fit");
                capture(&w, &self.directory, "connected");
                sharing(&w, "Share with agents", true);
                press(&w, "board-share");
                focused(&w, "board-surface");
            }
            14 => {
                if !self.saved(5) {
                    return Some(step);
                }
                sharing(&w, "Stop agent sharing", true);
                {
                    let boards = self.store.boards.lock().expect("boards");
                    let board = &boards[1].board;
                    assert!(
                        bruhs_models::whiteboard::shared_board(board, &self.store.project).is_ok()
                    );
                    assert!(
                        bruhs_models::whiteboard::shared_board(board, "/fixture/elsewhere")
                            .is_err()
                    );
                    assert_eq!(boards.iter().filter(|b| b.board.agent_read).count(), 1);
                    drop(boards);
                }
                capture(&w, &self.directory, "shared");
                press(&w, "board-share");
            }
            15 => {
                if !self.saved(6) {
                    return Some(step);
                }
                sharing(&w, "Share with agents", true);
                assert!(self
                    .store
                    .boards
                    .lock()
                    .expect("boards")
                    .iter()
                    .all(|b| !b.board.agent_read));
                capture(&w, &self.directory, "private");
                press(&w, "board-file");
                let search = control(&w, "board-command-search")
                    .downcast::<NSTextField>()
                    .expect("file menu");
                super::native::search(&search, "Import Mermaid");
                enter(&w);
                press(&w, "board-dialog-apply");
                focused(&w, "board-import-cancel");
                press(&w, "board-import-accept");
            }
            16 => {
                if title(&w) != "Mermaid board" {
                    return Some(step);
                }
                focused(&w, "board-surface");
                let boards = self.store.boards.lock().expect("boards");
                assert_eq!(boards.len(), 5);
                let copy = boards.last().expect("private copy");
                assert_eq!(copy.board.shapes.len(), 5);
                assert!(!copy.board.agent_read);
                drop(boards);
                capture(&w, &self.directory, "private-copy");
                press(&w, "board-back");
            }
            _ => return self.recover(step, &w),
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
