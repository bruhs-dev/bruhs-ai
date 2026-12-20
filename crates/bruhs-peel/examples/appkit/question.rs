use super::mac::{control, draft, enter, press, save_window, test_window};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSButton, NSEvent, NSEventModifierFlags, NSEventType, NSTextInputClient, NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRange, NSSize, NSString};
use std::{path::PathBuf, time::Duration};

fn digit(window: &NSWindow) {
    let one = NSString::from_str("1");
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, NSPoint::new(0.,0.), NSEventModifierFlags::empty(),
        0., window.windowNumber(), None, &one, &one, false, 18,
    ).expect("local digit");
    window.sendEvent(&event);
}

fn prepare() {
    let window = test_window();
    let composer = draft(&window);
    // SAFETY: Insert at the start of the empty fixture editor.
    unsafe {
        composer.insertText_replacementRange(&NSString::from_str("Release"), NSRange::new(0, 0));
    }
    enter(&window);
    // SAFETY: The sent draft has been cleared.
    unsafe {
        composer.insertText_replacementRange(&NSString::from_str("Later 🍊"), NSRange::new(0, 0));
    }
    digit(&window);
    assert_eq!(composer.string().to_string(), "Later 🍊1");
    let body = control(&window, "question-body")
        .downcast::<NSTextView>()
        .expect("question body");
    assert!(window.makeFirstResponder(Some(&body)));
    digit(&window);
    let choice = control(&window, "question-choice-0")
        .downcast::<NSButton>()
        .expect("first choice");
    assert!(
        choice.title().to_string().contains('✓'),
        "number key did not select the first choice"
    );
    let attach = control(&window, "question-attach")
        .downcast::<NSButton>()
        .expect("file picker");
    assert!(attach.isEnabled() && !attach.isHidden());
    let editor = control(&window, "question-text")
        .downcast::<NSTextView>()
        .expect("answer field");
    assert!(window.makeFirstResponder(Some(&editor)));
}

fn finish(path: Option<PathBuf>, replies: super::chat::Replies) {
    let window = test_window();
    let header = control(&window, "question-toggle")
        .downcast::<NSButton>()
        .expect("question title");
    assert!(
        header.title().to_string().contains("Release"),
        "advanced while editing the custom answer"
    );
    let editor = control(&window, "question-text")
        .downcast::<NSTextView>()
        .expect("focused answer");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    // SAFETY: The answer field starts empty.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Build 🍊"), NSRange::new(0, 0));
    }
    window.setContentSize(NSSize::new(640., 480.));
    window.displayIfNeeded();
    let reply = control(&window, "reply")
        .downcast::<NSTextView>()
        .expect("transcript");
    let viewport = reply.enclosingScrollView().expect("transcript scroll view");
    assert!(viewport.contentSize().height >= 32.);
    let body = control(&window, "question-body")
        .downcast::<NSTextView>()
        .expect("resized question");
    assert!(
        body.visibleRect().origin.y < 1.,
        "clipped question: {:?}",
        body.visibleRect()
    );
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(editor.string().to_string(), "Build 🍊");
    if let Some(path) = path {
        save_window(&window, &path);
    }
    let attach = control(&window, "question-attach");
    assert!(
        attach.visibleRect().size.height >= 24.,
        "clipped file picker"
    );
    let stale = control(&window, "question-choice-1")
        .downcast::<NSButton>()
        .expect("old choice");
    press(&window, "question-next");
    // SAFETY: This test retains the first page's detached button.
    unsafe {
        stale.performClick(None);
    }
    assert!(super::mac::find_control(&window, "question-attach").is_none());
    press(&window, "question-choice-0");
    press(&window, "question-choice-1");
    press(&window, "question-back");
    let answer = control(&window, "question-text")
        .downcast::<NSTextView>()
        .expect("restored answer");
    assert_eq!(answer.string().to_string(), "Build 🍊");
    press(&window, "question-next");
    assert!(replies.lock().expect("reply log").is_empty());
    press(&window, "question-next");
    super::chat::verify_answers(&replies);
    assert_eq!(draft(&window).string().to_string(), "Later 🍊1");
    println!("AppKit questions, number keys, focused custom answer, stale choice, navigation and draft passed");
}

pub fn run(path: Option<PathBuf>) -> std::io::Result<()> {
    let (model, replies) = super::chat::questions();
    super::mac::schedule_driver(path.is_some(), move || {
        if std::panic::catch_unwind(prepare).is_err() {
            std::process::exit(1);
        }
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(450)).expect("advance deadline"),
                move || {
                    let result = std::panic::catch_unwind(|| finish(path, replies));
                    std::process::exit(i32::from(result.is_err()));
                },
            )
            .expect("wait for automatic advance");
    });
    peel::run("Peel checks", 1280, 900, model)
}
