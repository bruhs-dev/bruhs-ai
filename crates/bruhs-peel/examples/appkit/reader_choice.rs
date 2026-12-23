use super::{control, desktop, send, test_window, Event, Reply};
use crate::mac::{draft, enter, press_text, save_window, schedule_driver, send_key};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags, NSTextInputClient, NSTextView,
};
use objc2_foundation::{NSRange, NSString};
use std::path::PathBuf;

const DRAFT: &str = "The launch moves to **Thursday**. Support joins the review.\n\n```bruhs-choice\nLaunch announcement\n## Diff\n− Launch Tuesday. Ask Design for approval.\n+ Launch Thursday. Ask Design and Support for approval.\n## Original\nLaunch Tuesday. Ask Design for approval.\n## Revised\nLaunch Thursday. Ask Design and Support for approval.\n```\n";

fn step(index: usize, capture: Option<PathBuf>, position: f64) {
    let window = test_window();
    let mut next = position;
    if index == 0 {
        let editor = draft(&window);
        assert!(window.makeFirstResponder(Some(&editor)));
        // SAFETY: The fixture starts with an empty draft in this window.
        unsafe {
            editor.insertText_replacementRange(
                &NSString::from_str("What changed in this draft?"),
                NSRange::new(0, 0),
            );
        }
        enter(&window);
        send(Event::Text(DRAFT.into()));
    } else {
        let view = control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("reply");
        let content = view.string().to_string();
        let revised = view
            .subviews()
            .to_vec()
            .into_iter()
            .filter_map(|child| child.downcast::<NSButton>().ok())
            .find(|button| {
                NSAccessibility::accessibilityLabel(&**button).is_some_and(|label| {
                    label
                        .to_string()
                        .starts_with("Launch announcement, Revised")
                })
            })
            .expect("Revised control");
        assert!(!revised.isHidden());
        assert!(revised.isAccessibilityElement());
        assert_eq!(revised.isAccessibilitySelected(), index >= 3);
        match index {
            1 => {
                assert!(content.contains("− Launch Tuesday"));
                if let Some(path) = &capture {
                    save_window(&window, path);
                }
                press_text(&window, "reply", "Launch announcement, Original");
            }
            2 => {
                assert!(content.contains("Launch Tuesday") && !content.contains("Launch Thursday"));
                let focus = window.firstResponder().expect("clicked choice");
                let original = focus.downcast_ref::<NSButton>().expect("Original button");
                assert!(original.isAccessibilitySelected());
                assert!(window.makeFirstResponder(Some(&revised)));
                send_key(&window, " ", 49, NSEventModifierFlags::empty());
            }
            3..=6 => {
                assert!(content.contains("Launch Thursday") && !content.contains("Launch Tuesday"));
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*revised)
                        .expect("Revised accessibility label")
                        .to_string(),
                    "Launch announcement, Revised, selected"
                );
                assert!(
                    window.firstResponder().as_deref() == Some(&*revised),
                    "keyboard focus at step {index}"
                );
                let row = crate::align::presses(&view)
                    .into_iter()
                    .find(|press| press.button == revised)
                    .expect("painted Revised row");
                let painted = crate::align::line_y(&view, row.at) - view.visibleRect().origin.y;
                let offset = revised.frame().origin.y - view.visibleRect().origin.y;
                println!("Revised at step {index}: painted {painted:.1}, button {offset:.1}");
                crate::align::check(&view, &format!("choice step {index}"));
                if index > 3 {
                    assert!(
                        (position - painted).abs() < 2.,
                        "painted choice moved from {position} to {painted}"
                    );
                }
                if index == 3 {
                    next = offset;
                    send(Event::Text("\nMore context follows.\n\n".repeat(60)));
                } else {
                    assert!(
                        (position - offset).abs() < 2.,
                        "reading position {position} became {offset}"
                    );
                    if index == 4 {
                        send(Event::Thinking("Checking the draft".into()));
                    } else if index == 5 {
                        send(Event::Done);
                    } else {
                        println!(
                            "AppKit streaming choice, keyboard focus and reading position passed"
                        );
                        std::process::exit(0);
                    }
                }
            }
            _ => unreachable!(),
        }
    }
    dispatch2::DispatchQueue::main().exec_async(move || {
        if std::panic::catch_unwind(|| step(index + 1, capture, next)).is_err() {
            std::process::exit(1);
        }
    });
}

pub fn run(capture: Option<PathBuf>) -> std::io::Result<()> {
    let model = desktop("Fixture".into(), "codex/fixture".into(), |_| {
        Box::new(Reply)
    });
    schedule_driver(true, move || step(0, capture, 0.));
    peel::run("Peel checks", 1150, 740, model)
}
