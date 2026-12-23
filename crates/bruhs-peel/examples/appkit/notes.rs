use super::{
    creation::{capture, replace, type_field},
    local_inbox,
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags, NSTableView, NSTextField, NSTextInputClient, NSTextView,
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "search-results",
            "meeting-transcript",
            "agenda-title",
            "agenda-body",
            "note-keep-editing",
            "agenda-title",
            "meeting-transcript",
            "meeting-notes",
            "agenda-list",
            "note-recording",
            "meeting-summary",
            "note-recording",
            "note-restore-link",
            "note-content",
            "agenda-list",
            "note-content",
            "agenda-body",
            "note-keep-editing",
            "agenda-body",
            "note-content",
            "agenda-list",
            "search-results",
            "note-content",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let snap = |key| capture(w, &self.dir, key);
        let workspace = || {
            let data: serde_json::Value = serde_json::from_slice(
                &fs::read(self.root.path().join("desktop.json")).expect("read workspace"),
            )
            .expect("workspace JSON");
            assert_eq!(data["meeting_cache"]["private"], "kept");
            data
        };
        let all = || workspace()["meeting_notes"].clone();
        let saved = || all()[0].clone();
        let escape = || send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
        match step {
            0 => {
                let editor = draft(w);
                assert!(w.makeFirstResponder(Some(&editor)));
                send_key(w, "\t", 48, NSEventModifierFlags::empty());
                assert!(w.firstResponder().as_deref() == Some(&*editor));
                assert!(editor.string().to_string().contains('\t'));
                replace(&editor, "Keep this draft");
                assert!(shortcut(w, "f", 3, true));
                local_inbox::type_field(w, "search-query", "trellis");
            }
            1 => enter(w),
            2 => {
                let transcript = control(w, "meeting-transcript")
                    .downcast::<NSTextView>()
                    .expect("transcript");
                assert!(transcript.string().to_string().contains("Order a trellis"));
                snap("transcript");
                press(w, "meeting-new-linked-note");
            }
            3 => {
                type_field(w, "agenda-title", "Title", "Orchard review");
                let body = control(w, "agenda-body")
                    .downcast::<NSTextView>()
                    .expect("note editor");
                assert!(w.makeFirstResponder(Some(&body)));
                replace(
                    &body,
                    "Confirm planting dates with Jules.\n\nOrder supplies before Friday 🍊",
                );
            }
            4 => {
                snap("editor");
                press(w, "agenda-cancel");
            }
            5 => {
                snap("discard");
                press(w, "note-keep-editing");
            }
            6 => {
                let title = control(w, "agenda-title")
                    .downcast::<NSTextField>()
                    .expect("title");
                assert_eq!(title.stringValue().to_string(), "Orchard review");
                press(w, "agenda-save");
            }
            7 => {
                if saved()["recording_id"] != "april" {
                    return Some(step);
                }
                assert!(saved()["body"]
                    .as_str()
                    .expect("body")
                    .contains("Friday 🍊"));
                snap("returned");
                press(w, "meeting-summary-close");
            }
            8 => press(w, "meeting-notes"),
            9 => {
                let list = control(w, "agenda-list")
                    .downcast::<NSTableView>()
                    .expect("notes");
                assert_eq!(list.numberOfRows(), 3);
                assert!(w.makeFirstResponder(Some(&list)));
                enter(w);
            }
            10 => {
                let recording = control(w, "note-recording")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("recording");
                if !recording.isEnabled() {
                    return Some(step);
                }
                snap("linked");
                press(w, "note-edit");
                local_inbox::type_field(w, "agenda-title", "Orchard review · revised");
                snap("reopened");
                press(w, "note-recording");
            }
            11 => {
                assert!(find_control(w, "meeting-new-linked-note").is_none());
                snap("recording");
                press(w, "meeting-summary-close");
            }
            12 => {
                let title = control(w, "agenda-title")
                    .downcast::<NSTextField>()
                    .expect("title");
                assert_eq!(title.stringValue().to_string(), "Orchard review · revised");
                press(w, "note-unlink");
            }
            13 => {
                assert_eq!(saved()["recording_id"], "april");
                snap("unlinked");
                press(w, "agenda-save");
            }
            14 => {
                let note = saved();
                if !note["recording_id"].is_null() || note["title"] != "Orchard review · revised" {
                    return Some(step);
                }
                assert!(find_control(w, "note-recording").is_none());
                assert!(find_control(w, "note-restore-link").is_none());
                control(w, "note-save-status");
                press(w, "agenda-cancel");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "note-content")));
                escape();
            }
            15 => {
                let list = control(w, "agenda-list")
                    .downcast::<NSTableView>()
                    .expect("notes");
                assert!(w.firstResponder().as_deref() == Some(&*list));
                list.selectRowIndexes_byExtendingSelection(
                    &objc2_foundation::NSIndexSet::indexSetWithIndex(2),
                    false,
                );
                enter(w);
            }
            16 => {
                let content = control(w, "note-content")
                    .downcast::<NSTextView>()
                    .expect("note body");
                assert!(w.firstResponder().as_deref() == Some(&*content));
                assert!(content.string().to_string().contains("Jules"));
                // SAFETY: The AppKit view owns its nonempty fixture storage. No effective range is requested.
                let font = unsafe {
                    content
                        .textStorage()
                        .expect("saved note storage")
                        .attribute_atIndex_effectiveRange(
                            objc2_app_kit::NSFontAttributeName,
                            0,
                            std::ptr::null_mut(),
                        )
                        .expect("saved note font")
                        .downcast::<objc2_app_kit::NSFont>()
                        .expect("font type")
                };
                assert_eq!(font.fontName().to_string(), "MonaspaceNeon-Regular");
                assert_eq!(font.pointSize(), 14.);
                println!("AppKit verified the saved note uses the 14 pt Neon interface fallback");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*content)
                        .expect("note name")
                        .to_string(),
                    "Meeting note content"
                );
                assert!(find_control(w, "note-recording").is_none());
                let edited = control(w, "note-edited")
                    .downcast::<NSTextField>()
                    .expect("edited date");
                assert!(edited
                    .stringValue()
                    .to_string()
                    .starts_with("Edited 2026-04-"));
                snap("detail");
                let edit = control(w, "note-edit");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*edit)
                        .expect("edit label")
                        .to_string(),
                    "Edit note"
                );
                assert!(w.makeFirstResponder(Some(&edit)));
                send_key(w, " ", 49, NSEventModifierFlags::empty());
            }
            17 => {
                let title = control(w, "agenda-title")
                    .downcast::<NSTextField>()
                    .expect("inline title");
                assert!(title.currentEditor().is_some());
                let saved = control(w, "note-content")
                    .downcast::<NSTextView>()
                    .expect("saved note below the editor");
                let body = control(w, "agenda-body")
                    .downcast::<NSTextView>()
                    .expect("inline note body");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*body)
                        .expect("draft label")
                        .to_string(),
                    "Notes"
                );
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*saved)
                        .expect("saved label")
                        .to_string(),
                    "Meeting note content"
                );
                assert_eq!(body.string(), saved.string());
                assert!(saved.visibleRect().size.height > 65.);
                snap("edit");
                type_field(w, "agenda-title", "Title", "Wednesday draft");
                send_key(w, "\t", 48, NSEventModifierFlags::empty());
                assert!(w.firstResponder().as_deref() == Some(&*body));
                // SAFETY: Replace the first ASCII character in the focused AppKit fixture.
                unsafe {
                    body.setMarkedText_selectedRange_replacementRange(
                        &objc2_foundation::NSString::from_str("水"),
                        objc2_foundation::NSRange::new(1, 0),
                        objc2_foundation::NSRange::new(0, 1),
                    );
                }
                assert!(NSTextInputClient::hasMarkedText(&*body));
                send_key(w, "\t", 48, NSEventModifierFlags::empty());
                assert!(
                    w.firstResponder().as_deref() == Some(&*body),
                    "Intercepted Tab during composition"
                );
                NSTextInputClient::unmarkText(&*body);
                replace(&body, "Wednesday planting list 🍊");
                assert!(saved.string().to_string().contains("Jules"));
                w.setContentSize(objc2_foundation::NSSize::new(390., 480.));
                send_key(w, "\t", 48, NSEventModifierFlags::empty());
                let save = control(w, "agenda-save");
                assert!(w.firstResponder().as_deref() == Some(&*save));
                assert!(save.visibleRect().size.height >= 31.);
                assert_eq!(body.string().to_string(), "Wednesday planting list 🍊");
                snap("compact-edit");
                send_key(w, "\t", 48, NSEventModifierFlags::Shift);
                assert!(w.firstResponder().as_deref() == Some(&*body));
                send_key(w, "\t", 48, NSEventModifierFlags::Shift);
                assert!(title.currentEditor().is_some());
                let back = control(w, "note-back");
                assert!(w.makeFirstResponder(Some(&back)));
                send_key(w, " ", 49, NSEventModifierFlags::empty());
                let list = control(w, "agenda-list")
                    .downcast::<NSTableView>()
                    .expect("note list retained");
                assert_eq!(list.selectedRow(), 2);
                assert!(w.firstResponder().as_deref() == Some(&*list));
                assert!(all()[2]["body"]
                    .as_str()
                    .expect("original")
                    .contains("Jules"));
                enter(w);
                w.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
                let title = control(w, "agenda-title")
                    .downcast::<NSTextField>()
                    .expect("resumed title");
                assert!(title.currentEditor().is_some());
                assert_eq!(title.stringValue().to_string(), "Wednesday draft");
                let resumed = control(w, "agenda-body")
                    .downcast::<NSTextView>()
                    .expect("resumed edit");
                assert_eq!(resumed.string().to_string(), "Wednesday planting list 🍊");
                snap("resumed");
                println!("AppKit inline note keyboard, accessibility, compact save visibility, Back and unsaved draft restoration passed");
                type_field(w, "agenda-title", "Title", "");
                press(w, "agenda-save");
                control(w, "agenda-error");
                snap("invalid");
                escape();
            }
            18 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "note-keep-editing")));
                press(w, "note-keep-editing");
            }
            19 => {
                let body = control(w, "agenda-body")
                    .downcast::<NSTextView>()
                    .expect("retained text");
                assert_eq!(body.string().to_string(), "Wednesday planting list 🍊");
                local_inbox::type_field(w, "agenda-title", "Orchard review");
                press(w, "agenda-cancel");
                snap("keep");
                press(w, "note-pause");
                snap("retained");
                press(w, "note-back");
                assert!(all()[2]["body"]
                    .as_str()
                    .expect("original note")
                    .contains("Jules"));
                press(w, "note-resume");
                let resumed = control(w, "agenda-body")
                    .downcast::<NSTextView>()
                    .expect("resumed draft");
                assert_eq!(resumed.string().to_string(), "Wednesday planting list 🍊");
                press(w, "agenda-save");
            }
            20 => {
                let notes = all();
                if notes[2]["body"] != "Wednesday planting list 🍊" {
                    return Some(step);
                }
                assert_eq!(notes[2]["id"], "april");
                assert_eq!(notes[1]["body"], "Leave the existing plan alone.");
                assert!(notes[2]["recording_id"].is_null());
                let editor = control(w, "agenda-body")
                    .downcast::<NSTextView>()
                    .expect("saved editor");
                let contents = || {
                    control(w, "note-content")
                        .downcast::<NSTextView>()
                        .expect("saved content")
                        .string()
                        .to_string()
                };
                let text = "Wednesday planting list 🍊";
                assert_eq!(contents(), text);
                assert_eq!(editor.string().to_string(), text);
                let status = control(w, "note-save-status")
                    .downcast::<NSTextField>()
                    .expect("save status");
                assert!(status.stringValue().to_string().contains("applied locally"));
                assert!(status.visibleRect().size.height >= 18.);
                snap("saved");
                assert!(w.makeFirstResponder(Some(&editor)));
                let revision = "Wednesday planting list 🍊\nOrder two trees.";
                replace(&editor, revision);
                assert_eq!(contents(), text);
                assert!(find_control(w, "note-save-status").is_none());
                send_key(w, "\t", 48, NSEventModifierFlags::empty());
                let save = control(w, "agenda-save");
                assert!(w.firstResponder().as_deref() == Some(&*save));
                send_key(w, " ", 49, NSEventModifierFlags::empty());
                assert!(w.firstResponder().as_deref() == Some(&*save));
                assert!(std::ptr::eq(
                    &*editor,
                    &*control(w, "agenda-body")
                        .downcast::<NSTextView>()
                        .expect("same editor")
                ));
                assert_eq!(contents(), revision);
                assert_eq!(editor.string().to_string(), revision);
                control(w, "note-save-status");
                snap("saved-again");
                send_key(w, "\t", 48, NSEventModifierFlags::Shift);
                assert!(w.firstResponder().as_deref() == Some(&*editor));
                escape();
                assert!(find_control(w, "note-discard").is_none());
                assert!(find_control(w, "agenda-body").is_none());
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "note-content")));
                w.setContentSize(objc2_foundation::NSSize::new(460., 480.));
                snap("compact");
                escape();
            }
            21 => {
                let notes = all();
                if notes[2]["body"] != "Wednesday planting list 🍊\nOrder two trees." {
                    return Some(step);
                }
                assert_eq!(notes[2]["id"], "april");
                assert_eq!(notes[2]["created_at"], 1775664000000_i64);
                assert_eq!(notes[1]["body"], "Leave the existing plan alone.");
                println!("AppKit repeat save preserved editor identity, keyboard focus, updated saved content and original note ID");
                let list = control(w, "agenda-list")
                    .downcast::<NSTableView>()
                    .expect("returned list");
                assert_eq!(list.selectedRow(), 2);
                assert!(w.firstResponder().as_deref() == Some(&*list));
                w.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
                assert!(shortcut(w, "f", 3, true));
                local_inbox::type_field(w, "search-query", "Wednesday planting list");
            }
            22 => enter(w),
            23 => {
                let content = control(w, "note-content")
                    .downcast::<NSTextView>()
                    .expect("search result");
                assert_eq!(
                    content.string().to_string(),
                    "Wednesday planting list 🍊\nOrder two trees."
                );
                assert!(find_control(w, "note-recording").is_none());
                snap("restored");
                press(w, "note-file");
                local_inbox::type_field(w, "meeting-folder-name", "Orchard");
                snap("folder");
                press(w, "meeting-folder-save");
                control(w, "note-content");
                println!("AppKit note identity, validation, edit recovery, row selection and Search passed");
                assert!(shortcut(w, "k", 40, false));
                type_field(w, "command-query", "Search commands and threads", "Threads");
                enter(w);
            }
            24 => {
                let data = workspace();
                let folder = &data["meeting_folders"][0];
                if folder.is_null() {
                    return Some(step);
                }
                assert_eq!(folder["name"], "Orchard");
                assert_eq!(
                    folder["items"],
                    serde_json::json!([{"kind":"note","id":"april"}])
                );
                assert_eq!(draft(w).string().to_string(), "Keep this draft");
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
                "Linked meeting notes stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(120)).expect("step interval"),
                    move || self.drive(next),
                )
                .expect("schedule linked notes");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Linked notes passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop.json");
    let project = root.path().join("Orchard");
    fs::create_dir_all(&project)?;
    fs::create_dir_all(&dir)?;
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "threads":[],"meeting_notes":[
            {"id":"other","title":"Orchard review","body":"Leave the existing plan alone.","created_at":1,"updated_at":2},
            {"id":"april","title":"Orchard review","body":"Confirm planting dates with Jules.\n\nOrder supplies before Friday 🍊","created_at":1775664000000_i64,"updated_at":1775664000000_i64}
        ],"meeting_cache":{"private":"kept","records":{
                "april":{"id":"april","title":"Planning review","started_at_ms":1775664000000.0,"created_at":1,"updated_at":1,"status":"ended"},
                "may":{"id":"may","title":"Planning review","started_at_ms":1778256000000.0,"created_at":2,"updated_at":2,"status":"ended"}
            },"transcripts":{"april":[
                {"id":"a","meeting_id":"april","start_ms":0,"end_ms":1000,"text":"Confirm the planting schedule","confidence":0.98,"partial":false},
                {"id":"b","meeting_id":"april","start_ms":61000,"end_ms":62000,"text":"Order a trellis","confidence":0.96,"partial":false}
            ]}}
        }))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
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
            dir,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 820, model)
}
