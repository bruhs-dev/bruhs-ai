use super::mac::{
    control, draft, enter, find_control, save_window, schedule_driver, send_key, test_window,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::*;
use objc2_foundation::{NSRange, NSString};
use std::{path::PathBuf, time::Duration};

pub fn run(folder: Option<PathBuf>) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let model = super::chat::turn_diff(root.path())?;
    if let Some(path) = &folder {
        std::fs::create_dir_all(path)?;
    }
    schedule_driver(folder.is_some(), move || {
        if std::panic::catch_unwind(|| {
            let window = test_window();
            let editor = draft(&window);
            assert!(window.makeFirstResponder(Some(&editor)));
            assert!(super::mac::shortcut(&window, "p", 35, false));
            assert_eq!(editor.string().to_string(), "@");
            send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
            assert!(find_control(&window, "mention-status").is_none());
            // SAFETY: Both ranges are valid UTF-16 positions in this synthetic editor.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("🍊 review  before lunch"),
                    NSRange::new(0, 1),
                );
                editor.setSelectedRange(NSRange::new("🍊 review ".encode_utf16().count(), 0));
                editor.insertText_replacementRange(
                    &NSString::from_str("@src/"),
                    NSRange::new("🍊 review ".encode_utf16().count(), 0),
                );
            }
            assert_eq!(editor.string().to_string(), "🍊 review @src/ before lunch");
            assert_eq!(
                NSTextInputClient::selectedRange(&*editor),
                NSRange::new("🍊 review @src/".encode_utf16().count(), 0)
            );
            assert!(find_control(&window, "mention-status").is_some());
            poll(folder, 0);
        })
        .is_err()
        {
            std::process::exit(1);
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

fn poll(folder: Option<PathBuf>, attempts: usize) {
    let next = DispatchTime::try_from(Duration::from_millis(30)).expect("delay");
    DispatchQueue::main()
        .after(next, move || {
            if std::panic::catch_unwind(|| {
                let window = test_window();
                if find_control(&window, "draft-mentions").is_none() {
                    assert!(attempts < 100, "missing file results");
                    return poll(folder, attempts + 1);
                }
                let editor = draft(&window);
                assert_eq!(
                    control(&window, "send")
                        .downcast::<NSButton>()
                        .expect("mention insert button")
                        .title()
                        .to_string(),
                    "Insert"
                );
                send_key(&window, "\u{f701}", 125, NSEventModifierFlags::empty());
                assert!(window.firstResponder().as_deref() == Some(&*editor));
                if let Some(path) = &folder {
                    save_window(&window, &path.join("picker.png"));
                }
                enter(&window);
                assert_eq!(
                    editor.string().to_string(),
                    "🍊 review @src/café.rs before lunch"
                );
                assert_eq!(
                    NSTextInputClient::selectedRange(&*editor),
                    NSRange::new("🍊 review @src/café.rs".encode_utf16().count(), 0)
                );
                assert!(window.firstResponder().as_deref() == Some(&*editor));
                assert!(find_control(&window, "draft-mentions").is_none());
                if let Some(path) = &folder {
                    save_window(&window, &path.join("inserted.png"));
                }
                println!(
                    "AppKit mention shortcut, cancel, keyboard insertion, caret and focus passed"
                );
                std::process::exit(0);
            })
            .is_err()
            {
                std::process::exit(1);
            }
        })
        .expect("schedule picker check");
}
