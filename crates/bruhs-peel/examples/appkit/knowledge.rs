use super::{
    creation::{capture, replace, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    KnowledgeCitation, KnowledgeDocument, KnowledgeLink, KnowledgeLinkKind, SourceClip,
};
use bruhs_os::state_file::{acquire_lock, StateLock};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_peel::panel::{Backend, Page, Read, Snapshot};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSTextView,
};
use objc2_foundation::NSSize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

const DRAFT: &str = "Review the frost plan";
const ORIGINAL: &str = "Graft branches in early spring.";
const REVISED: &str = "Graft branches in early spring. 🍊";

fn row_name(table: &NSTableView, row: isize) -> String {
    let cell = table
        .viewAtColumn_row_makeIfNecessary(0, row, true)
        .expect("row");
    if let Some(name) = cell.accessibilityLabel() {
        return name.to_string();
    }
    let title = cell
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|view| view.downcast::<NSTextField>().ok())
        .find(|field| field.isAccessibilityElement() && !field.isHidden())
        .expect("visible accessible title");
    title.stringValue().to_string()
}

static VISITS: AtomicUsize = AtomicUsize::new(0);
struct Preview;
impl Backend for Preview {
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        unreachable!()
    }
    fn tasks(
        &self,
        _: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Snapshot>>> {
        Box::pin(std::future::pending())
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn open_preview(&self, url: &str) -> Result<(), String> {
        assert_eq!(url, "https://forecast.invalid");
        VISITS.fetch_add(1, Ordering::SeqCst);
        Err("private service error".into())
    }
}

struct EmptyBoards;
impl bruhs_peel::chat::BoardStorage for EmptyBoards {
    fn list(&self, _: &str) -> Result<Vec<bruhs_models::whiteboard::BoardSummary>, String> {
        Ok(Vec::new())
    }
    fn open(&self, _: &str, _: &str) -> Result<bruhs_peel::chat::OpenedBoard, String> {
        unreachable!()
    }
    fn create(
        &self,
        _: &str,
        _: bruhs_models::whiteboard::PortableBoard,
    ) -> Result<bruhs_peel::chat::OpenedBoard, String> {
        unreachable!()
    }
}

struct Scene {
    root: bruhs_os::temp::TempDir,
    directory: PathBuf,
    deadline: Instant,
    lock: Option<StateLock>,
}

impl Scene {
    fn advance(&mut self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "knowledge-search",
            "knowledge-title",
            "knowledge-related-search",
            "knowledge-title",
            "knowledge-save-line",
            "knowledge-edit-error",
            "knowledge-title",
            "knowledge-title",
            "knowledge-related-search",
            "clip-title",
            "draft",
            "knowledge-search",
            "clip-title",
            "draft",
            "knowledge-search",
            "knowledge-open-error",
            "clip-author",
            "clip-title",
            "board-status",
            "clip-title",
            "board-status",
            "clip-title",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() || find_control(w, "knowledge-saving").is_some() {
            return Some(step);
        }
        let check_detail = |expected: &str| {
            let title = control(w, "knowledge-title")
                .downcast::<NSTextField>()
                .expect("document title");
            assert!(
                title.currentEditor().is_some(),
                "Document title did not receive keyboard focus"
            );
            let body = control(w, "knowledge-body")
                .downcast::<NSTextView>()
                .expect("document body");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*body)
                    .expect("document label")
                    .to_string(),
                "Document body"
            );
            assert!(
                title.stringValue().to_string() == expected
                    || body.string().to_string() == expected,
                "Wrong document: {} / {}",
                title.stringValue(),
                body.string()
            );
            assert!(find_control(w, "knowledge-edit").is_none());
            assert!(find_control(w, "knowledge-cancel").is_none());
        };
        let field = |key: &str| {
            control(w, key)
                .downcast::<NSTextField>()
                .expect("field")
                .stringValue()
                .to_string()
        };
        let results = || {
            control(w, "knowledge-list")
                .downcast::<NSTableView>()
                .expect("native Knowledge results")
        };
        let search =
            |text: &str| type_field(w, "knowledge-search", "Search knowledge or #tag", text);
        let visible_result = |index| {
            let table = results();
            let row = table.rectOfRow(index);
            let visible = table.visibleRect();
            assert!(
                row.origin.y >= visible.origin.y - 2.
                    && row.origin.y + row.size.height
                        <= visible.origin.y + visible.size.height + 2.,
                "Knowledge row {index} clipped after resize. Row {row:?} visible {visible:?}"
            );
        };
        let check_weather = |index| {
            let list = results();
            let name = row_name(&list, index);
            for text in [
                "Sources, 1",
                "Open source Weather",
                "forecast.invalid",
                "Mild overnight",
            ] {
                assert!(name.contains(text), "{name} omitted {text}");
            }
        };
        let check_source = || {
            let title = control(w, "clip-title")
                .downcast::<NSTextField>()
                .expect("source title");
            assert!(
                title.currentEditor().is_some(),
                "Source title did not receive keyboard focus"
            );
            assert_eq!(field("clip-title"), "Weather");
            let excerpt = control(w, "clip-excerpt")
                .downcast::<NSTextView>()
                .expect("source excerpt");
            assert_eq!(excerpt.string().to_string(), "Mild overnight");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*excerpt)
                    .expect("excerpt label")
                    .to_string(),
                "Source excerpt"
            );
            for (key, label) in [
                ("clip-published", "Publication date"),
                ("clip-tags", "Source tags, comma separated"),
            ] {
                let field = control(w, key)
                    .downcast::<NSTextField>()
                    .expect("source metadata");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*field)
                        .expect("metadata label")
                        .to_string(),
                    label
                );
            }
            assert!(find_control(w, "knowledge-edit").is_none());
        };
        let check_navigation = || {
            for (key, name) in [
                ("knowledge-all", "All, 4"),
                ("knowledge-documents", "Documents, 3"),
                ("knowledge-sources", "Sources, 1"),
                ("knowledge-folder", "Choose project folder…"),
                ("board-library", "Library"),
                ("board-index", "Whiteboards"),
            ] {
                let button = control(w, key)
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("Knowledge navigation button");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*button)
                        .expect("navigation label")
                        .to_string(),
                    name,
                    "Knowledge control {key}"
                );
            }
        };
        let capture = |name| capture(w, &self.directory, name);
        let path = self.root.path().join("desktop.json");
        match step {
            0 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                replace(&chat, DRAFT);
                super::library::navigate(w, "Knowledge");
            }
            1 => {
                w.setContentSize(NSSize::new(1140., 730.));
                let list = results();
                assert_eq!(list.numberOfRows(), 4);
                check_weather(3);
                capture("results-all");
                search("forecast");
                assert_eq!(list.numberOfRows(), 2);
                assert!(row_name(&list, 0).contains("Documents, 1"));
                check_weather(1);
                capture("results-two");
                send_key(w, "\u{f701}", 125, Mod::Function);
                assert_eq!(list.selectedRow(), 1);
                w.setContentSize(NSSize::new(354., 390.));
                assert_eq!(results().selectedRow(), 1);
                capture("results-selected");
                visible_result(0);
                visible_result(1);
                enter(w);
                check_source();
                press(w, "knowledge-back");
                let list = results();
                assert_eq!(list.selectedRow(), 1);
                assert!(
                    w.firstResponder().as_deref() == Some(&*list),
                    "Return did not focus the opened source row"
                );
                send_key(w, "\u{f700}", 126, Mod::Function);
                assert_eq!(list.selectedRow(), 0);
                press(w, "knowledge-all");
                search("not in this library");
                assert!(find_control(w, "knowledge-list").is_none());
                assert_eq!(
                    field("knowledge-empty-documents"),
                    "No documents match yet."
                );
                assert_eq!(
                    field("knowledge-empty-sources"),
                    "Save a web source to cite it later."
                );
                capture("results-empty");
                search("forecast.invalid");
                check_weather(0);
                assert_eq!(field("knowledge-documents-count"), "0");
                capture("results-source-only");
                visible_result(0);
                search("#Spring");
                capture("results-document-only");
                visible_result(0);
                w.setContentSize(NSSize::new(1140., 730.));
                check_navigation();
                let list = results();
                assert_eq!(list.numberOfRows(), 1);
                let name = row_name(&list, 0);
                for text in [
                    "Documents, 1",
                    "Open document Orchard plan",
                    "Check the forecast before planting.",
                    "#spring",
                ] {
                    assert!(name.contains(text), "{name} omitted {text}");
                }
                assert_eq!(field("knowledge-sources-count"), "0");
                capture("document-matched");
                println!("AppKit Knowledge results passed");
                enter(w);
            }
            2 => {
                check_detail("Orchard plan");
                press(w, "knowledge-backlinks");
            }
            3 => {
                let list = control(w, "knowledge-related")
                    .downcast::<NSTableView>()
                    .expect("backlinks");
                assert_eq!(list.numberOfRows(), 2);
                assert!(row_name(&list, 0).contains("Citrus"));
                capture("backlinks");
                type_field(w, "knowledge-related-search", "Filter by title", "citrus");
                assert_eq!(list.numberOfRows(), 1);
                enter(w);
            }
            4 => {
                check_detail(ORIGINAL);
                capture("inline-open");
            }
            5 => {
                assert_eq!(field("knowledge-save-line"), "Saved locally");
                enter(w);
                let body = control(w, "knowledge-body")
                    .downcast::<NSTextView>()
                    .expect("editor");
                assert!(w.firstResponder().as_deref() == Some(&*body));
                replace(&body, REVISED);
                assert_eq!(field("knowledge-save-line"), "Unsaved changes");
                press(w, "knowledge-preview-toggle");
                let preview = control(w, "knowledge-document-preview")
                    .downcast::<NSTextView>()
                    .expect("inline Markdown preview");
                assert!(preview.string().to_string().contains(REVISED));
                capture("inline-preview");
                send_key(w, "\u{1b}", 53, Mod::empty());
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "knowledge-body")));
                send_key(w, "\u{1b}", 53, Mod::empty());
                press(w, "knowledge-resume");
                assert_eq!(field("knowledge-save-line"), "Unsaved changes");
                self.lock = Some(acquire_lock(&path).expect("lock synthetic workspace"));
                assert!(shortcut(w, "s", 1, false));
            }
            6 => {
                drop(self.lock.take());
                assert!(field("knowledge-edit-error").contains("busy"));
                assert_eq!(
                    control(w, "knowledge-body")
                        .downcast::<NSTextView>()
                        .expect("retained editor")
                        .string()
                        .to_string(),
                    REVISED
                );
                assert_eq!(
                    field("knowledge-save-line"),
                    "Not saved. Your changes are kept."
                );
                capture("retry");
                w.setContentSize(NSSize::new(354., 390.));
                let text = control(w, "knowledge-body");
                assert!(
                    text.visibleRect().size.height >= 48.,
                    "The recovery notice clips the draft"
                );
                for key in ["knowledge-save-line", "knowledge-edit-error"] {
                    let notice = control(w, key).downcast::<NSTextField>().expect("notice");
                    let shown = notice.visibleRect();
                    let bounds = notice.bounds();
                    assert!(
                        shown.origin.y <= bounds.origin.y + 1.
                            && shown.origin.y + shown.size.height
                                >= bounds.origin.y + bounds.size.height - 1.,
                        "{key} is clipped in the short reader"
                    );
                    assert!(
                        notice.fittingSize().height <= bounds.size.height + 1.,
                        "{key} needs more space for the recovery notice"
                    );
                }
                capture("retry-short");
                w.setContentSize(NSSize::new(1140., 730.));
                assert!(shortcut(w, "s", 1, false));
            }
            7 => {
                check_detail(REVISED);
                assert_eq!(field("knowledge-save-line"), "Saved locally");
                capture("inline-saved");
                let saved: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).expect("saved workspace"))
                        .expect("saved JSON");
                let doc = &saved["knowledge_documents"][1];
                assert_eq!(doc["body_markdown"], REVISED);
                assert_eq!(doc["versions"][0]["body_markdown"], ORIGINAL);
                assert_eq!(doc["versions"].as_array().expect("history").len(), 1);
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            8 => {
                w.setContentSize(NSSize::new(1280., 820.));
                check_detail("Orchard plan");
                assert_eq!(field("knowledge-search"), "#Spring");
                capture("returned");
                press(w, "knowledge-backlinks");
                press(w, "knowledge-linked-sources");
                w.setContentSize(NSSize::new(540., 640.));
            }
            9 => {
                let list = control(w, "knowledge-related")
                    .downcast::<NSTableView>()
                    .expect("citations");
                assert_eq!(list.numberOfRows(), 1);
                assert!(row_name(&list, 0).contains("Weather"));
                assert!(w.makeFirstResponder(Some(&list)));
                send_key(w, "\u{f729}", 115, Mod::Function);
                enter(w);
            }
            10 => {
                check_source();
                capture("source");
                w.setContentSize(NSSize::new(354., 390.));
                capture("source-short");
                type_field(
                    w,
                    "clip-title",
                    "Source title, required",
                    "Temporary change",
                );
                send_key(w, "\u{1b}", 53, Mod::empty());
                capture("source-discard");
                press(w, "knowledge-resume");
                assert_eq!(field("clip-title"), "Temporary change");
                press(w, "knowledge-back");
                press(w, "knowledge-discard");
                check_detail("Orchard plan");
                press(w, "library-chat");
            }
            11 => {
                let chat = draft(w);
                assert_eq!(chat.string().to_string(), DRAFT);
                assert!(
                    chat.undoManager().expect("draft undo manager").canUndo(),
                    "Inline preview lost the original draft history"
                );
                w.setContentSize(NSSize::new(1140., 730.));
                super::library::navigate(w, "Knowledge");
            }
            12 => {
                assert!(find_control(w, "knowledge-title").is_none());
                assert_eq!(field("knowledge-search"), "#Spring");
                capture("document-filter");
                press(w, "knowledge-sources");
                type_field(
                    w,
                    "knowledge-search",
                    "Search knowledge or #tag",
                    "forecast.invalid",
                );
                check_weather(0);
                capture("source-filter");
                enter(w);
            }
            13 => {
                check_source();
                check_navigation();
                capture("source-detail");
                assert!(find_control(w, "knowledge-list").is_none());
                press(w, "library-chat");
            }
            14 => {
                assert_eq!(draft(w).string().to_string(), DRAFT);
                super::library::navigate(w, "Knowledge");
            }
            15 => {
                assert!(find_control(w, "knowledge-title").is_none());
                assert_eq!(field("knowledge-search"), "forecast.invalid");
                check_weather(0);
                capture("source-returned");
                w.setContentSize(NSSize::new(1280., 820.));
                enter(w);
                check_source();
                let split_started = Instant::now();
                let check_create = || {
                    for (key, name, minimum) in [
                        ("knowledge-new-document", "New document", 110.),
                        ("knowledge-new-source", "Web clip", 80.),
                    ] {
                        let button = control(w, key)
                            .downcast::<objc2_app_kit::NSButton>()
                            .expect("create control");
                        assert_eq!(button.title().to_string(), name);
                        assert!(button.isEnabled());
                        assert!(button.visibleRect().size.width >= minimum);
                    }
                };
                check_create();
                check_weather(0);
                assert_eq!(results().selectedRow(), 0);
                assert!(results().visibleRect().size.width >= 250.);
                capture("source-reopened");
                press(w, "knowledge-all");
                search("forecast");
                assert_eq!(results().numberOfRows(), 2);
                assert_eq!(results().selectedRow(), 1);
                assert_eq!(field("clip-title"), "Weather");
                check_weather(1);
                visible_result(0);
                visible_result(1);
                capture("source-search");
                press(w, "knowledge-documents");
                search("Citrus");
                assert_eq!(results().numberOfRows(), 1);
                assert!(row_name(&results(), 0).contains("Open document Citrus trees"));
                assert_eq!(field("clip-title"), "Weather");
                capture("source-documents");
                enter(w);
                check_detail(REVISED);
                check_create();
                assert_eq!(results().selectedRow(), 0);
                capture("document-detail");
                w.setContentSize(NSSize::new(1140., 730.));
                capture("document-detail-narrow");
                w.setContentSize(NSSize::new(354., 390.));
                for key in [
                    "knowledge-links",
                    "knowledge-citations",
                    "knowledge-backlinks",
                    "knowledge-history",
                ] {
                    let tool = control(w, key)
                        .downcast::<objc2_app_kit::NSButton>()
                        .expect("document tool");
                    let needed = tool.cell().expect("button cell").cellSize().width;
                    let actual = tool.visibleRect().size.width;
                    assert!(
                        actual >= needed,
                        "{key} needs {needed} points, got {actual}"
                    );
                }
                capture("inline-short");
                w.setContentSize(NSSize::new(1280., 820.));
                check_detail(REVISED);
                println!("AppKit Knowledge inline passed");
                press(w, "knowledge-sources");
                search("forecast.invalid");
                check_weather(0);
                assert!(find_control(w, "knowledge-title").is_some());
                capture("document-sources");
                enter(w);
                check_source();
                assert_eq!(results().selectedRow(), 0);
                println!(
                    "AppKit Knowledge split passed in {:?} including five captures",
                    split_started.elapsed()
                );
                assert_eq!(VISITS.load(Ordering::SeqCst), 0);
                press(w, "knowledge-original");
            }
            16 => {
                assert_eq!(VISITS.load(Ordering::SeqCst), 1);
                assert_eq!(
                    field("knowledge-open-error"),
                    "Couldn’t open the original link."
                );
                check_source();
                capture("source-open-failure");
            }
            17 => {
                assert_eq!(field("clip-title"), "Weather");
                assert_eq!(field("clip-url"), "https://forecast.invalid");
                for key in ["clip-title", "clip-url", "clip-source-name"] {
                    assert!(
                        control(w, key)
                            .downcast::<NSTextField>()
                            .expect("clip field")
                            .currentEditor()
                            .is_some(),
                        "expected focus on {key}"
                    );
                    send_key(w, "\t", 48, Mod::empty());
                }
                type_field(w, "clip-author", "Author", "Mina López");
                assert_eq!(field("clip-author"), "Mina López");
                let save = control(w, "knowledge-save")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("source save");
                assert!(save.isEnabled());
                assert_eq!(save.title().to_string(), "Save source");
                assert!(find_control(w, "knowledge-list").is_none());
                assert!(find_control(w, "knowledge-search").is_none());
                capture("source-metadata");
                assert!(shortcut(w, "s", 1, false));
            }
            18 => {
                check_source();
                assert!(find_control(w, "knowledge-open-error").is_none());
                assert!(find_control(w, "knowledge-original").is_some());
                let saved: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).expect("saved workspace"))
                        .expect("saved JSON");
                let clip = &saved["source_clips"][0];
                assert_eq!(clip["author"], "Mina López");
                assert_eq!(clip["captured_at_ms"], 4);
                assert_eq!(clip["id"], saved["knowledge_documents"][1]["id"]);
                assert_eq!(saved["knowledge_documents"][1]["body_markdown"], REVISED);
                assert_eq!(VISITS.load(Ordering::SeqCst), 1);
                assert_eq!(field("clip-author"), "Mina López");
                check_weather(0);
                assert_eq!(results().selectedRow(), 0);
                capture("source-saved");
                println!("AppKit saved source page passed");
                check_navigation();
                press(w, "board-index");
            }
            19 => {
                capture("whiteboards");
                press(w, "board-library");
            }
            20 => {
                check_source();
                check_navigation();
                assert_eq!(field("clip-author"), "Mina López");
                w.setContentSize(NSSize::new(540., 640.));
                press(w, "knowledge-folder");
                let filter = control(w, "project-filter")
                    .downcast::<NSTextField>()
                    .expect("workspace chooser");
                assert!(filter.currentEditor().is_some());
                capture("compact-picker");
                send_key(w, "\u{1b}", 53, Mod::empty());
                assert!(find_control(w, "project-filter").is_none());
                press(w, "board-index");
            }
            21 => {
                capture("whiteboards-compact");
                press(w, "board-library");
            }
            22 => {
                check_source();
                assert_eq!(field("clip-author"), "Mina López");
                capture("source-compact-return");
                press(w, "library-chat");
            }
            23 => {
                println!("AppKit Knowledge navigation passed");
                assert_eq!(draft(w).string().to_string(), DRAFT);
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(mut self, step: usize) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(
                Instant::now() < self.deadline,
                "Knowledge stalled at {step}"
            );
            self.advance(step)
        }));
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(45)).expect("wait"),
                    move || self.drive(next),
                )
                .expect("schedule");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Knowledge backlinks passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop.json");
    let source = SourceClip::new("Weather", "https://forecast.invalid", "Mild overnight", 4);
    let mut plan = KnowledgeDocument::new("Orchard plan", "Check the forecast before planting.", 8);
    plan.tags = vec!["spring".into()];
    plan.citations.push(KnowledgeCitation {
        clip_id: source.id.clone(),
        locator: "March".into(),
        note: String::new(),
    });
    let linked = |title, body| {
        let mut doc = KnowledgeDocument::new(title, body, 5);
        doc.links.push(KnowledgeLink {
            kind: KnowledgeLinkKind::Document,
            target_id: plan.id.clone(),
            label: plan.title.clone(),
        });
        doc
    };
    let mut citrus = linked("Citrus trees", ORIGINAL);
    citrus.id.clone_from(&source.id);
    let herbs = linked("Herb garden", "Sow parsley under cover.");
    fs::write(
        &path,
        serde_json::to_vec(
            &serde_json::json!({"threads":[],"knowledge_documents":[plan,citrus,herbs],"source_clips":[source]}),
        )?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_panel(Preview)
        .with_boards(EmptyBoards)
        .with_desktop_workspace(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            root,
            directory,
            deadline: Instant::now() + Duration::from_secs(14),
            lock: None,
        }
        .drive(0)
    });
    peel::run("Peel checks", 1140, 730, model)
}
