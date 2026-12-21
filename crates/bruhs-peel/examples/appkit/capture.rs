use super::mac::{
    control, draft, find_control, press, save_view, schedule_driver, shortcut, test_window,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSTextInputClient, NSTextView};
use objc2_foundation::{NSRange, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "capture/reopen.rs"]
mod reopen;

const CHAT: &str = "Prepare the orchard review 🍊";
const DESTINATIONS: [(&str, &str); 5] = [
    ("task", "work_items"),
    ("note", "knowledge_documents"),
    ("event", "calendar_events"),
    ("contact", "people_cache"),
    ("message", "inbox_conversations"),
];

fn fill(editor: &NSTextView, text: &str) {
    assert!(editor.string().is_empty());
    // SAFETY: This synthetic editor belongs to the main thread and has an empty insertion range.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(text), NSRange::new(0, 0));
    }
}

fn advance(directory: &Path, workspace: &Path, index: usize) -> Option<usize> {
    if index > DESTINATIONS.len() {
        return reopen::advance(directory, workspace, index);
    }
    let window = test_window();
    if find_control(&window, "draft").is_none() || find_control(&window, "capture-saving").is_some()
    {
        return Some(index);
    }
    assert!(find_control(&window, "capture-error").is_none());
    let chat = draft(&window);
    if index == 0 {
        assert!(window.makeFirstResponder(Some(&chat)));
        fill(&chat, CHAT);
    } else {
        assert_eq!(chat.string().to_string(), CHAT);
        assert!(window.firstResponder().as_deref() == Some(&*chat));
        let disk: serde_json::Value =
            serde_json::from_slice(&fs::read(workspace).expect("saved workspace"))
                .expect("valid capture fixture");
        let (kind, table) = DESTINATIONS[index - 1];
        let capture = &disk["captures"][0];
        assert_eq!(
            disk["captures"].as_array().expect("capture list").len(),
            index + 2
        );
        let target = if kind == "contact" {
            &disk[table]["records"][0]
        } else {
            &disk[table][0]
        };
        assert!(capture["target_id"].is_string());
        assert_eq!(target["id"], capture["target_id"]);
        if kind == "message" {
            assert_eq!(target["messages"][0]["send_state"], "draft");
            assert_eq!(target["participants"][0]["address"], "");
        }
        println!("AppKit {kind} link and chat focus passed");
    }
    let Some((kind, _)) = DESTINATIONS.get(index) else {
        return reopen::advance(directory, workspace, index);
    };
    assert!(shortcut(&window, " ", 49, true));
    press(&window, &format!("capture-{kind}"));
    let editor = control(&window, "capture-text")
        .downcast::<NSTextView>()
        .expect("capture text");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    fill(
        &editor,
        match *kind {
            "task" => "Order new irrigation tubing\nCheck the west field first.",
            "note" => "Orchard planning\nLeave two rows clear for the late harvest.",
            "event" => "Walk the orchard\nMeet at the south gate.",
            "contact" => "Alex Morgan\nHorticulture team",
            _ => "Harvest schedule\nCan we pick the early oranges this Friday?",
        },
    );
    save_view(
        &window.contentView().expect("content"),
        &directory.join(format!("{kind}.png")),
    );
    if index == 0 {
        use objc2_app_kit::{NSAccessibility, NSButton, NSCellImagePosition, NSEventModifierFlags};
        let typed = editor.string().to_string();
        window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
        let cancel = control(&window, "capture-cancel");
        let submit = control(&window, "capture-save");
        for target in [&cancel, &submit] {
            super::mac::send_key(&window, "\t", 48, NSEventModifierFlags::empty());
            assert_eq!(
                editor.string().to_string(),
                typed,
                "Tab modified the capture draft"
            );
            assert!(
                window.firstResponder().as_deref() == Some(&**target),
                "Tab missed a capture action"
            );
            super::creation::assert_visible(target, "capture action");
        }
        for (name, _) in DESTINATIONS {
            let button = control(&window, &format!("capture-{name}"))
                .downcast::<NSButton>()
                .expect("type tab");
            assert!(button.image().is_some());
            assert_eq!(
                button.imagePosition(),
                NSCellImagePosition::ImageAbove,
                "Capture icon should sit above its label"
            );
            assert_eq!(
                button
                    .accessibilityLabel()
                    .expect("capture type")
                    .to_string(),
                button.title().to_string()
            );
        }
        save_view(
            &window.contentView().expect("content"),
            &directory.join("keyboard.png"),
        );
        super::mac::enter(&window);
        window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
    } else {
        press(&window, "capture-save");
    }
    Some(index + 1)
}

fn drive(root: bruhs_os::temp::TempDir, directory: PathBuf, index: usize, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "capture stalled at {index}");
        advance(&directory, &root.path().join("desktop.json"), index)
    });
    if let Ok(Some(next)) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(80)).expect("fixture delay"),
                move || drive(root, directory, next, deadline),
            )
            .expect("schedule capture check");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit global capture passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    let path = root.path().join("desktop.json");
    reopen::seed(&path)?;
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
    schedule_driver(true, move || {
        drive(root, directory, 0, Instant::now() + Duration::from_secs(15))
    });
    peel::run("Peel checks", 1280, 820, model)
}
