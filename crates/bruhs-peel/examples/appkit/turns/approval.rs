use super::*;
use crate::mac::{find_control, send_key};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton, NSEventModifierFlags, NSWindow};
use std::{path::PathBuf, sync::Mutex, time::Duration};

thread_local! {
    static STALE: std::cell::RefCell<Option<objc2::rc::Retained<NSButton>>> = const {std::cell::RefCell::new(None)};
}
static DECISIONS: Mutex<Vec<(&str, bool)>> = Mutex::new(Vec::new());

pub(super) fn requests() -> Vec<Event> {
    let request = |id: &'static str, input| {
        Event::Permission(Permission::new(id.into(), "Bash", &input, move |allow| {
            DECISIONS
                .lock()
                .expect("record decisions")
                .push((id, allow));
            std::future::ready(true)
        }))
    };
    vec![
        request(
            "first",
            serde_json::json!({"command":"rm -rf target/fixture"}),
        ),
        request(
            "second",
            serde_json::json!({
                "command":"cargo test -p bruhs-peel","reason":"Check the fixture",
                "paths":["src/main.rs","src/tests.rs","src/lib.rs"],
                "notes":"Check the complete input before deciding."
            }),
        ),
    ]
}

fn button(window: &NSWindow, key: &str, name: &str) -> objc2::rc::Retained<NSButton> {
    let control = control(window, key)
        .downcast::<NSButton>()
        .expect("decision button");
    assert_eq!(
        control
            .accessibilityLabel()
            .expect("button label")
            .to_string(),
        name
    );
    assert!(control.isAccessibilityEnabled());
    assert!(control.imageHugsTitle());
    control
}

fn later(action: impl FnOnce() + Send + 'static) {
    let next = DispatchTime::try_from(Duration::from_millis(190)).expect("decision delay");
    DispatchQueue::main()
        .after(next, action)
        .expect("schedule decision");
}

pub(super) fn check(folder: PathBuf) {
    let window = test_window();
    let composer = draft(&window);
    assert!(window.makeFirstResponder(Some(&composer)));
    // SAFETY: The sent fixture composer is empty and mounted in this window.
    unsafe {
        composer.insertText_replacementRange(
            &NSString::from_str("Keep my draft 🍊"),
            NSRange::new(0, 0),
        );
    }
    let stale = button(&window, "permission-approve", "Approve permission");
    let deny = button(&window, "permission-deny", "Deny permission");
    let short = control(&window, "permission-input")
        .downcast::<NSTextView>()
        .expect("short review");
    assert!(
        short.visibleRect().size.height >= 76.,
        "Short review was clipped"
    );
    save_window(&window, &folder.join("approval.png"));
    assert!(DECISIONS.lock().expect("pending decisions").is_empty());
    STALE.set(Some(stale));
    let _ = deny.accessibilityPerformPress();
    later(move || {
        let window = test_window();
        let approve = button(&window, "permission-approve", "Approve permission");
        let stale = STALE.take().expect("retained approval");
        assert_ne!(
            objc2::rc::Retained::as_ptr(&approve),
            objc2::rc::Retained::as_ptr(&stale)
        );
        // SAFETY: The former prompt's detached button is retained by this probe.
        unsafe {
            stale.performClick(None);
        }
        assert_eq!(*DECISIONS.lock().expect("denial"), [("first", false)]);
        let input = control(&window, "permission-input")
            .downcast::<NSTextView>()
            .expect("review");
        assert!(input
            .string()
            .to_string()
            .contains("complete input before deciding."));
        assert!(
            input.visibleRect().size.height >= 118.,
            "Long review was clipped"
        );
        save_window(&window, &folder.join("long.png"));
        window.setContentSize(objc2_foundation::NSSize::new(650., 490.));
        window.displayIfNeeded();
        save_window(&window, &folder.join("short.png"));
        assert!(window.makeFirstResponder(Some(&approve)));
        send_key(&window, " ", 49, NSEventModifierFlags::empty());
        later(move || {
            let window = test_window();
            assert_eq!(
                *DECISIONS.lock().expect("decisions"),
                [("first", false), ("second", true)]
            );
            assert!(find_control(&window, "permission-title").is_none());
            assert_eq!(draft(&window).string().to_string(), "Keep my draft 🍊");
            save_window(&window, &folder.join("accepted.png"));
            println!("AppKit deny, stale action rejection, keyboard approval and draft preservation passed");
            std::process::exit(0);
        });
    });
}
