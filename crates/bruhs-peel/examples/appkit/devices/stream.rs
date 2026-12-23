use super::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSText, NSWindow};
use objc2_foundation::{NSPoint, NSRange};

pub(super) const TITLE: &str = "Simulator review · 東京";

pub(super) fn output(reads: u32) -> String {
    let mut log = "Verifying the release.\n\n".repeat(40);
    if reads > 2 {
        log.push_str(&"Validating the package.\n\n".repeat(28));
        log.push_str("Package complete.");
    }
    log
}

fn reader(window: &NSWindow) -> Retained<NSTextView> {
    control(window, "linked-history")
        .downcast::<NSTextView>()
        .expect("project transcript")
}

fn range(text: &NSText) -> NSRange {
    let source = text.string().to_string();
    let word = "simulator";
    let at = source
        .match_indices(word)
        .nth(44)
        .expect("middle of the user message")
        .0;
    NSRange::new(source[..at].encode_utf16().count(), word.len())
}

fn selected_line(view: &NSTextView, at: usize) -> f64 {
    // SAFETY: The retained AppKit view owns its layout manager and text container.
    let (layout, container) = unsafe {
        (
            view.layoutManager().expect("project text layout"),
            view.textContainer().expect("project text container"),
        )
    };
    let glyph = layout.glyphIndexForCharacterAtIndex(at);
    view.textContainerOrigin().y
        + layout
            .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
            .origin
            .y
}

pub(super) fn select(window: &NSWindow) -> f64 {
    let view = reader(window);
    let text: &NSText = &view;
    assert!(window.makeFirstResponder(Some(&view)));
    let pick = range(text);
    text.setSelectedRange(pick);
    text.scrollRangeToVisible(pick);
    let y = selected_line(&view, pick.location);
    view.scrollPoint(NSPoint::new(0., y - 60.));
    let pos = y - view.visibleRect().origin.y;
    println!(
        "Shared project selected line {pos}, offset {}",
        view.visibleRect().origin.y
    );
    assert!((pos - 60.).abs() < 1.);
    pos
}

pub(super) fn verify_reading(window: &NSWindow, pos: f64, start: Instant) -> bool {
    let view = reader(window);
    let text: &NSText = &view;
    if !text.string().to_string().contains(TITLE) {
        return false;
    }
    let list = control(window, "linked-workspace-threads")
        .downcast::<NSTableView>()
        .expect("shared threads");
    let offset = view.visibleRect().origin.y;
    let delta = selected_line(&view, text.selectedRange().location) - offset - pos;
    println!(
        "Shared project rename after {:?}, selection {:?}, offset {offset}, selected line delta {delta}, row {}",
        start.elapsed(),
        text.selectedRange(),
        row_name(&list, 1)
    );
    assert!(row_name(&list, 1).contains(TITLE));
    assert_eq!(text.selectedRange(), range(text));
    assert!(delta.abs() < 2.);
    assert!(window.firstResponder().as_deref() == Some(&*view));
    true
}

pub(super) fn end(window: &NSWindow) {
    let view = reader(window);
    let text: &NSText = &view;
    let end = NSRange::new(text.string().length(), 0);
    text.setSelectedRange(end);
    text.scrollRangeToVisible(end);
    view.scrollPoint(NSPoint::new(
        0.,
        view.bounds().size.height - view.visibleRect().size.height,
    ));
}

pub(super) fn verify_tail(window: &NSWindow, start: Instant) -> bool {
    let view = reader(window);
    if !view.string().to_string().contains("Package complete.") {
        return false;
    }
    let visible = view.visibleRect();
    let gap = view.bounds().size.height - visible.origin.y - visible.size.height;
    println!(
        "Shared project followed after {:?}, gap {gap} points",
        start.elapsed()
    );
    assert!(gap.abs() < 2.);
    true
}
