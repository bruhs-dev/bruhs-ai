use super::mac::{
    control, draft, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
    test_window,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextInputClient,
    NSTextView, NSWindow,
};
use objc2_foundation::{NSRange, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const DRAFT: &str = "Review the orchard plan 🍊";
const NOTE: &str = "Orchard notes";
const CLIP: &str = "Weather forecast";
const TASK: &str = "Check the irrigation schedule";

pub(super) fn replace(view: &NSTextView, text: &str) {
    // SAFETY: The test owns this focused editor. Replace its entire UTF-16 range.
    unsafe {
        view.insertText_replacementRange(
            &NSString::from_str(text),
            NSRange::new(0, view.string().length()),
        );
    }
}

pub(super) fn type_field(window: &NSWindow, key: &str, label: &str, text: &str) {
    let field = control(window, key)
        .downcast::<NSTextField>()
        .expect("input");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*field)
            .expect("field label")
            .to_string(),
        label
    );
    let editor = field
        .currentEditor()
        .unwrap_or_else(|| panic!("{key} lost focus"))
        .downcast::<NSTextView>()
        .expect("field editor");
    replace(&editor, text);
}

pub(super) fn row_name(table: &NSTableView, row: isize) -> String {
    let cell = table
        .viewAtColumn_row_makeIfNecessary(0, row, true)
        .expect("result");
    cell.accessibilityLabel()
        .expect("accessible row name")
        .to_string()
}

fn results(window: &NSWindow, query: &str, labels: &[&str]) {
    assert!(shortcut(window, "k", 40, false));
    type_field(
        window,
        "command-query",
        "Search commands and threads",
        query,
    );
    let table = control(window, "command-results")
        .downcast::<NSTableView>()
        .expect("commands");
    assert_eq!(
        table.numberOfRows(),
        isize::try_from(labels.len()).expect("row count")
    );
    assert_eq!(table.selectedRow(), 0);
    for (row, label) in (0..).zip(labels) {
        let name = row_name(&table, row);
        assert!(name.contains(label), "expected {label} in {name}");
    }
}

pub(super) fn capture(window: &NSWindow, directory: &Path, name: &str) {
    save_view(
        &window.contentView().expect("content"),
        &directory.join(format!("{name}.png")),
    );
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Chat,
    Document,
    SavedDocument,
    SavedClip,
    Board,
    Search,
    SearchDocument,
    CommandRecords,
    ReopenCommands,
    CommandClip,
}

fn advance(step: Step, directory: &Path, workspace: &Path) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Document | Step::SavedDocument | Step::SearchDocument => "knowledge-title",
        Step::Board => "board-surface",
        Step::Search => "search-results",
        Step::SavedClip | Step::CommandClip => "clip-title",
        Step::CommandRecords | Step::ReopenCommands => "command-results",
    };
    if find_control(window, ready).is_none() || find_control(window, "knowledge-saving").is_some() {
        return Some(step);
    }
    match step {
        Step::Chat => {
            let editor = draft(window);
            assert!(window.makeFirstResponder(Some(&editor)));
            replace(&editor, DRAFT);
            let sidebar_focused = || {
                find_control(window, "filter")
                    .expect("workspace sidebar not mounted")
                    .downcast::<NSTextField>()
                    .expect("sidebar search")
                    .currentEditor()
                    .is_some()
            };
            send_key(window, "\u{f709}", 97, Mod::Function);
            assert!(sidebar_focused(), "F6 did not focus sidebar search");
            send_key(window, "\u{f709}", 97, Mod::Function | Mod::Shift);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            results(
                window,
                "workspace area",
                &[
                    "Focus next workspace area, F6",
                    "Focus previous workspace area, Shift+F6",
                ],
            );
            capture(window, directory, "workspace-focus");
            enter(window);
            assert!(sidebar_focused(), "Focus next lost the original responder");
            results(
                window,
                "Focus previous workspace area",
                &["Focus previous workspace area, Shift+F6"],
            );
            enter(window);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            assert_eq!(editor.string().to_string(), DRAFT);
            results(
                window,
                "shells, no thread needed",
                &["Terminal, shells, no thread needed"],
            );
            enter(window);
            assert!(find_control(window, "draft").is_none());
            let shell = control(window, "terminal")
                .downcast::<NSTextView>()
                .expect("terminal");
            assert_eq!(
                shell
                    .accessibilityLabel()
                    .expect("Terminal label")
                    .to_string(),
                "Terminal"
            );
            assert!(window.firstResponder().as_deref() == Some(&*shell));
            send_key(window, "orchard", 31, Mod::empty());
            assert_eq!(shell.string().to_string(), "orchard");
            capture(window, directory, "terminal");
            send_key(window, "\u{f709}", 97, Mod::Function);
            capture(window, directory, "terminal-focus");
            assert!(sidebar_focused(), "F6 did not leave the terminal");
            assert_eq!(shell.string().to_string(), "orchard");
            send_key(window, "\u{f709}", 97, Mod::Function | Mod::Shift);
            assert!(window.firstResponder().as_deref() == Some(&*shell));
            press(window, "terminal-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            assert!(find_control(window, "terminal").is_none());
            results(
                window,
                "Knowledge",
                &[
                    "Knowledge, documents & sources",
                    "New document, Markdown note",
                    "Save web clip, source & excerpt",
                ],
            );
            capture(window, directory, "knowledge-results");
            send_key(window, "\u{f701}", 125, Mod::Function);
            enter(window);
            Some(Step::Document)
        }
        Step::Document => {
            type_field(window, "knowledge-title", "Document title", NOTE);
            enter(window);
            let body = control(window, "knowledge-body")
                .downcast::<NSTextView>()
                .expect("document body");
            assert!(window.firstResponder().as_deref() == Some(&*body));
            replace(&body, "Check the forecast before watering.");
            capture(window, directory, "document");
            assert!(shortcut(window, "s", 1, false));
            Some(Step::SavedDocument)
        }
        Step::SavedDocument => {
            results(
                window,
                "Save web clip",
                &["Save web clip, source & excerpt"],
            );
            enter(window);
            type_field(window, "clip-title", "Source title, required", CLIP);
            send_key(window, "\t", 48, Mod::empty());
            type_field(
                window,
                "clip-url",
                "Source URL, required",
                "https://forecast.invalid",
            );
            capture(window, directory, "web-clip");
            assert!(shortcut(window, "s", 1, false));
            Some(Step::SavedClip)
        }
        Step::SavedClip => {
            let data: serde_json::Value =
                serde_json::from_slice(&fs::read(workspace).expect("workspace"))
                    .expect("saved records");
            assert_eq!(data["knowledge_documents"][0]["title"], NOTE);
            assert_eq!(data["source_clips"][0]["title"], CLIP);
            results(window, "New task", &["New task, create"]);
            enter(window);
            type_field(window, "task-title", "Task title", TASK);
            capture(window, directory, "task");
            enter(window);
            let list = control(window, "task-list")
                .downcast::<NSTableView>()
                .expect("task list");
            assert!(row_name(&list, 0).contains(TASK));
            results(
                window,
                "New whiteboard",
                &["New whiteboard, draw and link a project diagram"],
            );
            enter(window);
            Some(Step::Board)
        }
        Step::Board => {
            let canvas = control(window, "board-surface");
            assert!(window.firstResponder().as_deref() == Some(&*canvas));
            capture(window, directory, "whiteboard");
            press(window, "board-chat");
            let editor = draft(window);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            assert_eq!(editor.string().to_string(), DRAFT);
            results(
                window,
                "everything, instantly",
                &["Search, everything, instantly"],
            );
            enter(window);
            type_field(
                window,
                "search-query",
                bruhs_models::search_copy::PLACEHOLDER,
                "forecast",
            );
            Some(Step::Search)
        }
        Step::Search => {
            let table = control(window, "search-results")
                .downcast::<NSTableView>()
                .expect("search results");
            assert_eq!(table.numberOfRows(), 2);
            assert!(row_name(&table, 0).contains(CLIP));
            assert!(row_name(&table, 1).contains(NOTE));
            assert_eq!(table.selectedRow(), 0);
            send_key(window, "\u{f701}", 125, Mod::Function);
            assert_eq!(table.selectedRow(), 1);
            capture(window, directory, "workspace-search");
            enter(window);
            Some(Step::SearchDocument)
        }
        Step::SearchDocument => {
            assert!(shortcut(window, "f", 3, true));
            type_field(
                window,
                "search-query",
                bruhs_models::search_copy::PLACEHOLDER,
                "irrigation",
            );
            let table = control(window, "search-results")
                .downcast::<NSTableView>()
                .expect("task search");
            assert!(row_name(&table, 0).contains(TASK));
            capture(window, directory, "workspace-search-task");
            send_key(window, "\u{1b}", 53, Mod::empty());
            assert!(find_control(window, "search-results").is_none());
            send_key(window, "\u{1b}", 53, Mod::empty());
            assert_eq!(draft(window).string().to_string(), DRAFT);
            let mut data: serde_json::Value =
                serde_json::from_slice(&fs::read(workspace).expect("workspace"))
                    .expect("saved records");
            let note = bruhs_models::CaptureRecord::new(
                bruhs_models::CaptureKind::MessageDraft,
                "Forecast reminder\nPack a raincoat.",
                1,
            )
            .expect("draft");
            data["captures"] = serde_json::json!([note]);
            fs::write(workspace, serde_json::to_vec(&data).expect("test data")).expect("fixture");
            assert!(shortcut(window, "k", 40, false));
            type_field(
                window,
                "command-query",
                "Search commands and threads",
                "forecast",
            );
            Some(Step::CommandRecords)
        }
        Step::CommandRecords => {
            let table = control(window, "command-results")
                .downcast::<NSTableView>()
                .expect("command records");
            assert_eq!(table.numberOfRows(), 3);
            for (i, label) in [
                "Conversation: Forecast reminder",
                "Clip: Weather forecast",
                "Document: Orchard notes",
            ]
            .into_iter()
            .enumerate()
            {
                let name = row_name(&table, isize::try_from(i).expect("native row index"));
                assert!(name.contains(label), "expected {label} in {name}");
            }
            assert_eq!(table.selectedRow(), 0);
            capture(window, directory, "command-records");
            enter(window);
            let editor = control(window, "capture-text")
                .downcast::<NSTextView>()
                .expect("editable capture");
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            assert_eq!(
                editor.string().to_string(),
                "Forecast reminder\nPack a raincoat."
            );
            capture(window, directory, "command-record-detail");
            let before = fs::read(workspace).expect("workspace");
            replace(&editor, "This change is not saved");
            send_key(window, "\u{1b}", 53, Mod::empty());
            assert_eq!(fs::read(workspace).expect("unchanged workspace"), before);
            let chat = draft(window);
            assert!(window.firstResponder().as_deref() == Some(&*chat));
            assert_eq!(chat.string().to_string(), DRAFT);
            assert!(shortcut(window, "k", 40, false));
            type_field(
                window,
                "command-query",
                "Search commands and threads",
                "forecast",
            );
            Some(Step::ReopenCommands)
        }
        Step::ReopenCommands => {
            let table = control(window, "command-results")
                .downcast::<NSTableView>()
                .expect("command records");
            assert_eq!(table.numberOfRows(), 3);
            assert!(row_name(&table, 1).contains(CLIP));
            assert_eq!(table.selectedRow(), 0);
            let field = control(window, "command-query")
                .downcast::<NSTextField>()
                .expect("command query");
            assert!(field.currentEditor().is_some());
            assert_eq!(field.stringValue().to_string(), "forecast");
            send_key(window, "\u{f701}", 125, Mod::Function);
            enter(window);
            Some(Step::CommandClip)
        }
        Step::CommandClip => {
            let detail = control(window, "clip-title")
                .downcast::<NSTextField>()
                .expect("opened source");
            assert!(detail.currentEditor().is_some());
            assert_eq!(detail.stringValue().to_string(), CLIP);
            capture(window, directory, "command-clip-detail");
            press(window, "library-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            None
        }
    }
}

fn drive(root: bruhs_os::temp::TempDir, directory: PathBuf, step: Step, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "palette stalled at {step:?}");
        advance(step, &directory, &root.path().join("desktop.json"))
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(40)).expect("wait");
        DispatchQueue::main()
            .after(delay, move || drive(root, directory, next, deadline))
            .expect("schedule palette check");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit palette creation passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_boards(crate::board_fixture::store(&project)?);
    let model = desktop_with_files(
        None,
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        crate::chat::with_tools(services),
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        drive(
            root,
            directory,
            Step::Chat,
            Instant::now() + Duration::from_secs(12),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}

pub(super) fn assert_visible(view: &objc2_app_kit::NSView, key: &str) {
    let visible = view.visibleRect();
    let bounds = view.bounds();
    assert!(
        bounds.size.width > 0.
            && bounds.size.height > 0.
            && visible.origin.x <= bounds.origin.x
            && visible.origin.y <= bounds.origin.y
            && visible.origin.x + visible.size.width >= bounds.origin.x + bounds.size.width
            && visible.origin.y + visible.size.height >= bounds.origin.y + bounds.size.height,
        "clipped {key}: {visible:?} does not cover {bounds:?}"
    );
}
