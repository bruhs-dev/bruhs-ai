use super::mac::{control, press, test_window};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton, NSTextField, NSTextInputClient, NSTextView};
use objc2_foundation::{NSRange, NSString};
use std::{io, path::PathBuf, time::Duration};

pub fn run() -> io::Result<()> {
    let dir = bruhs_os::temp::tempdir()?;
    let home = dir.path().canonicalize()?;
    std::fs::create_dir(home.join("first"))?;
    std::fs::create_dir(home.join("other café"))?;
    let status = std::process::Command::new(std::env::current_exe()?)
        .arg("--folder-child")
        .arg(&home)
        .env("HOME", &home)
        .status()?;
    assert!(status.success(), "folder picker check failed");
    Ok(())
}

pub fn child(home: PathBuf) -> io::Result<()> {
    assert_eq!(std::env::home_dir().as_ref(), Some(&home));
    let model = bruhs_peel::chat::desktop_in(&home.join("first"), "fixture".into(), |_| {
        panic!("changing folders must not submit")
    })?;
    DispatchQueue::main().exec_async(|| check(0));
    peel::run("Peel checks", 1280, 740, model)
}

fn check(step: usize) {
    if std::panic::catch_unwind(|| advance(step)).is_err() {
        std::process::exit(1);
    }
}

fn advance(step: usize) {
    let window = test_window();
    let selection = NSRange::new(6, 2);
    if step == 0 {
        let draft = control(&window, "draft")
            .downcast::<NSTextView>()
            .expect("composer");
        // SAFETY: The test owns this empty editor on the main thread.
        unsafe {
            draft.insertText_replacementRange(&NSString::from_str("draft 🍊"), NSRange::new(0, 0))
        };
        draft.setSelectedRange(selection);
        let trigger = control(&window, "hero-project")
            .downcast::<NSButton>()
            .expect("project heading");
        assert_eq!(trigger.title().to_string(), "first");
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*trigger)
                .expect("project action")
                .to_string(),
            "Change project, first"
        );
        press(&window, "hero-project");
        press(&window, "cancel-project");
        assert_eq!(draft.selectedRange(), selection);
        assert!(window.firstResponder().as_deref() == Some(&*draft));
        press(&window, "project-crumb");
        press(&window, "browse-project");
        let path = control(&window, "project-path")
            .downcast::<NSTextField>()
            .expect("path");
        let editor = path
            .currentEditor()
            .expect("path focus")
            .downcast::<NSTextView>()
            .expect("field editor");
        let range = NSRange::new(0, editor.string().length());
        // SAFETY: Replace the entire current field editor value.
        unsafe { editor.insertText_replacementRange(&NSString::from_str("~/other café"), range) };
        press(&window, "use-folder");
    } else if !window
        .contentView()
        .expect("window")
        .subviews()
        .to_vec()
        .iter()
        .any(|v| {
            NSAccessibility::accessibilityIdentifier(&**v)
                .is_some_and(|s| s.to_string() == "peel-dialog")
        })
    {
        let title = control(&window, "project-crumb")
            .downcast::<NSButton>()
            .expect("folder");
        assert_eq!(title.title().to_string(), "other café");
        let heading = control(&window, "hero-project")
            .downcast::<NSButton>()
            .expect("updated project heading");
        assert_eq!(heading.title().to_string(), "other café");
        let draft = control(&window, "draft")
            .downcast::<NSTextView>()
            .expect("composer");
        assert_eq!(draft.string().to_string(), "draft 🍊");
        assert_eq!(draft.selectedRange(), selection);
        assert!(
            window.firstResponder().as_deref() == Some(&*draft),
            "composer focus"
        );
        println!("AppKit folder, draft, selection and focus checks passed");
        std::process::exit(0);
    }
    assert!(step < 250, "folder picker did not close");
    DispatchQueue::main()
        .after(
            DispatchTime::try_from(Duration::from_millis(20)).expect("delay"),
            move || check(step + 1),
        )
        .expect("schedule");
}
