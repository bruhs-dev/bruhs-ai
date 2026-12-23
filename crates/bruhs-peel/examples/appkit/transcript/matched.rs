use super::super::mac::{draft, find_control};
use objc2_app_kit::{NSAccessibility, NSWindow};

const REFERENCE_SECONDS: [(&str, [u8; 4]); 2] = [("wide", [0, 0, 1, 2]), ("compact", [0, 0, 0, 1])];

pub(super) fn ready(window: &NSWindow, width: &str, step: usize) -> bool {
    let Some((_, seconds)) = REFERENCE_SECONDS.iter().find(|(name, _)| *name == width) else {
        return true;
    };
    let Some(expected) = step.checked_sub(1).and_then(|at| seconds.get(at)) else {
        return true;
    };
    let draft = draft(window);
    let focused = window
        .firstResponder()
        .and_then(|responder| responder.downcast::<objc2_app_kit::NSView>().ok())
        .is_some_and(|view| view.isDescendantOf(&draft));
    if focused {
        assert!(window.makeFirstResponder(None));
        return false;
    }
    let status = find_control(window, "working-status").expect("working status");
    let shown = status
        .accessibilityLabel()
        .or_else(|| {
            status
                .downcast_ref::<objc2_app_kit::NSTextField>()
                .map(|field| field.stringValue())
        })
        .expect("elapsed label")
        .to_string();
    let now: u8 = shown
        .trim_start_matches("Working for ")
        .trim_end_matches('s')
        .parse()
        .expect("elapsed seconds");
    assert!(
        now <= *expected,
        "step {step} was captured {now}s into the turn, after the reference's {expected}s"
    );
    now == *expected
}
