use super::*;
use objc2_app_kit::NSButton;
use std::sync::atomic::{AtomicUsize, Ordering};

const LOCAL: &str = "Local copy";
const OTHER: &str = "Edited in another window";

pub(super) struct Writer {
    store: Store,
    version: u64,
    attempts: AtomicUsize,
}

impl Writer {
    pub(super) fn new(store: Store, version: u64) -> Self {
        Self {
            store,
            version,
            attempts: AtomicUsize::new(0),
        }
    }
}

impl BoardSave for Writer {
    fn put_asset(
        &self,
        _: &bruhs_models::whiteboard::Asset,
        _: &bruhs_models::whiteboard::AssetPayload,
    ) -> Result<(), String> {
        panic!("unexpected image write")
    }

    fn save(&self, document: Arc<BoardDocument>) -> Result<(), String> {
        let boards = self.store.boards.lock().expect("stored boards");
        let stored = &boards[4].board;
        assert_eq!(stored.id, document.id);
        assert_ne!(stored.revision, self.version);
        assert_eq!(stored.title, OTHER);
        assert!(document.shapes.values().any(|s| s.text == LOCAL));
        drop(boards);
        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(attempt <= 2, "only autosave and one explicit retry");
        Err(format!(
            "Attempt {attempt}: this board changed in another window."
        ))
    }
}

fn action(w: &NSWindow, key: &str, title: &str) {
    let button = control(w, key)
        .downcast::<NSButton>()
        .expect("recovery button");
    assert!(button.isEnabled() && !button.isHiddenOrHasHiddenAncestor());
    assert_eq!(button.title().to_string(), title);
    let name = NSAccessibility::accessibilityLabel(&*button)
        .expect("recovery action")
        .to_string();
    assert!(name.contains(title), "{name}");
    let width = button.bounds().size.width;
    let measure = NSTextField::labelWithString(
        &button.title(),
        MainThreadMarker::new().expect("main thread"),
    );
    measure.setFont(button.font().as_deref());
    let required = measure.cell().expect("button label").cellSize().width;
    println!("{key} needs {required} pt, has {width} pt");
    assert!(width >= required);
}

impl Scene {
    pub(super) fn recover(&self, step: usize, w: &NSWindow) -> Option<usize> {
        let shown = |key| find_control(w, key).is_some();
        match step {
            17 => {
                if !shown("board-list") {
                    return Some(step);
                }
                let list = control(w, "board-list")
                    .downcast::<NSTableView>()
                    .expect("catalog");
                let target = (0..list.numberOfRows())
                    .find(|i| row_name(&list, *i).contains("Mermaid board"))
                    .expect("import");
                assert!(w.makeFirstResponder(Some(&list)));
                for _ in 0..list.numberOfRows() {
                    if list.selectedRow() == target {
                        break;
                    }
                    if list.selectedRow() < target {
                        send_key(w, "\u{f701}", 125, Mod::Function)
                    } else {
                        send_key(w, "\u{f700}", 126, Mod::Function)
                    }
                }
                assert_eq!(list.selectedRow(), target);
                enter(w);
            }
            18 => {
                if !shown("board-surface") {
                    return Some(step);
                }
                focused(w, "board-surface");
                check_label(w, "board-status", "Saved");
                let mut stored = self.store.boards.lock().expect("stored boards");
                let external = &mut Arc::make_mut(&mut stored[4]).board;
                external.title = OTHER.into();
                external.revision += 1;
                drop(stored);
                send_key(w, "\t", 48, Mod::empty());
                press(w, "board-edit");
                let editor = control(w, "board-dialog-editor")
                    .downcast::<NSTextView>()
                    .expect("shape editor");
                super::super::creation::replace(&editor, LOCAL);
                press(w, "board-dialog-apply");
            }
            19 | 20 => {
                if !shown("board-retry-save") {
                    return Some(step);
                }
                let notice = control(w, "board-notice")
                    .downcast::<NSTextField>()
                    .expect("save failure")
                    .stringValue()
                    .to_string();
                assert!(
                    notice.contains(&format!("Attempt {}", step - 18)),
                    "{notice}"
                );
                assert!(!control(w, "board-back")
                    .downcast::<NSButton>()
                    .expect("back")
                    .isEnabled());
                if step == 19 {
                    for (name, width, height) in [
                        ("wide", 1280., 900.),
                        ("compact", 640., 570.),
                        ("narrow", 610., 570.),
                    ] {
                        w.setContentSize(NSSize::new(width, height));
                        if shown("board-fit") {
                            press(w, "board-fit");
                        }
                        check_label(w, "board-status", "Unsaved");
                        action(w, "board-retry-save", "Retry save");
                        action(w, "board-save-copy", "Save a copy");
                        let canvas = control(w, "board-surface");
                        let name_ax = canvas.accessibilityLabel().expect("canvas").to_string();
                        assert!(
                            name_ax.contains("Save failed") && name_ax.contains(LOCAL),
                            "{name_ax}"
                        );
                        println!("Recovery {name} canvas {:?}", canvas.bounds().size);
                        capture(w, &self.directory, &format!("save-failed-{name}"));
                    }
                    let retry = control(w, "board-retry-save");
                    assert!(w.makeFirstResponder(Some(&retry)));
                    send_key(w, " ", 49, Mod::empty());
                } else {
                    press(w, "board-save-copy");
                }
            }
            21 => {
                if shown("board-save-copy") {
                    return Some(step);
                }
                focused(w, "board-surface");
                check_label(w, "board-status", "Saved");
                let boards = self.store.boards.lock().expect("board storage");
                assert_eq!(boards.len(), 6);
                let original = &boards[4].board;
                let copy = &boards[5].board;
                assert_ne!(copy.id, original.id);
                assert_eq!(original.title, OTHER);
                assert_eq!(copy.title, "Mermaid board");
                assert_eq!(copy.revision, 0);
                assert!(!copy.agent_read);
                assert_eq!(original.shapes.len(), copy.shapes.len());
                assert!(original.shapes.values().all(|shape| shape.text != LOCAL));
                assert!(copy.shapes.values().any(|shape| shape.text == LOCAL));
                drop(boards);
                capture(w, &self.directory, "recovered");
                println!("One explicit retry, one private copy, other-window revision and local edits preserved");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
}
