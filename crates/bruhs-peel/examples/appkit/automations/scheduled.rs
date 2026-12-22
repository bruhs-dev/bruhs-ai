use super::*;
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSWindow};

pub(super) fn check_list(
    window: &NSWindow,
    enabled: bool,
    last: Option<&str>,
) -> objc2::rc::Retained<NSButton> {
    let list = control(window, "automation-list")
        .downcast::<NSTableView>()
        .expect("scheduled list");
    assert_eq!(list.selectedRow(), 0);
    let row = row_name(&list, 0);
    let state = if enabled { "Enabled" } else { "Paused" };
    assert!(
        row.starts_with(NAME) && row.contains(PROMPT) && row.contains(state),
        "{row}"
    );
    assert_eq!(row.matches(NAME).count(), 1);
    if let Some(status) = last {
        assert!(row.contains(&format!("Last run · {status}")), "{row}");
    } else {
        assert!(!row.contains("Last run"), "{row}");
    }
    assert!(!row.contains("private") && !row.contains(REPLY) && !row.contains("Enable Morning"));
    let cell = list
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("task row");
    let switch = cell
        .subviews()
        .iter()
        .find_map(|v| v.downcast::<NSButton>().ok())
        .expect("enable switch");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*switch)
            .expect("switch name")
            .to_string(),
        format!("Enable {NAME}")
    );
    let target = switch.cell().expect("switch cell");
    assert!(switch.isEnabled() && target.isAccessibilityElement());
    assert!(target.isAccessibilityEnabled());
    assert_eq!(
        target
            .accessibilityLabel()
            .expect("spoken switch name")
            .to_string(),
        format!("Enable {NAME}")
    );
    let checked = target
        .accessibilityValue()
        .expect("spoken switch state")
        .downcast::<objc2_foundation::NSNumber>()
        .expect("numeric switch state")
        .boolValue();
    assert_eq!(checked, enabled);
    assert_eq!(
        switch.state(),
        if enabled {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        }
    );
    check_text(&cell, &switch, state, last);
    super::super::creation::assert_visible(&switch, "task switch");
    assert!(switch.frame().origin.x > cell.bounds().size.width / 2.);
    println!(
        "Scheduled list switch checked {state}, last run {last:?}, width {}",
        cell.bounds().size.width
    );
    switch
}

pub(super) fn pause_from_menu(window: &NSWindow) {
    let list = control(window, "automation-list")
        .downcast::<NSTableView>()
        .expect("scheduled list");
    let menu = list
        .menuForEvent(&super::super::mac::secondary_click(window, &list, 0))
        .expect("scheduled row menu");
    let option =
        |label: &str| menu.indexOfItemWithTitle(&objc2_foundation::NSString::from_str(label));
    for item in ["History", "Edit", "Run now", "Pause", "Delete"] {
        assert!(option(item) >= 0, "missing scheduled menu action {item}");
    }
    assert_eq!(option("Resume"), -1);
    menu.performActionForItemAtIndex(option("Pause"));
}

pub(super) fn click(window: &NSWindow, switch: &NSButton) {
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
    let rect = switch.convertRect_toView(switch.bounds(), None);
    let point = objc2_foundation::NSPoint::new(
        rect.origin.x + rect.size.width / 2.,
        rect.origin.y + rect.size.height / 2.,
    );
    let mouse = |kind| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, Mod::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("switch click")
    };
    window.postEvent_atStart(&mouse(NSEventType::LeftMouseUp), true);
    window.sendEvent(&mouse(NSEventType::LeftMouseDown));
    // SAFETY: Foundation exports an immutable default run loop mode.
    let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
    if let Some(release) = window.nextEventMatchingMask_untilDate_inMode_dequeue(
        NSEventMask::LeftMouseUp,
        Some(&objc2_foundation::NSDate::distantPast()),
        mode,
        true,
    ) {
        assert_eq!(release.windowNumber(), window.windowNumber());
        assert_eq!(release.locationInWindow(), point);
        window.sendEvent(&release);
    }
}

fn check_text(cell: &objc2_app_kit::NSView, switch: &NSButton, state: &str, last: Option<&str>) {
    use objc2::MainThreadOnly;
    use objc2_app_kit::NSTextField;
    use objc2_foundation::NSSize;
    let fields = cell.subviews();
    let field = |text: &str| {
        let label = fields
            .iter()
            .filter_map(|v| v.downcast::<NSTextField>().ok())
            .find(|v| v.stringValue().to_string() == text)
            .unwrap_or_else(|| panic!("missing scheduled text {text}"));
        let frame = label.frame();
        assert!(!label.isHidden());
        assert!(
            frame.origin.y >= 0. && frame.origin.y + frame.size.height <= cell.bounds().size.height
        );
        assert!(
            frame.origin.x >= 0. && frame.origin.x + frame.size.width <= switch.frame().origin.x
        );
        let measured = NSTextField::wrappingLabelWithString(&label.stringValue(), cell.mtm());
        measured.setFont(label.font().as_deref());
        let fit = measured.sizeThatFits(NSSize::new(frame.size.width, 1024.));
        assert!(
            fit.height <= frame.size.height + 1.,
            "clipped {text}: needs {fit:?} in {frame:?}"
        );
        frame
    };
    let title = field(NAME);
    let prompt = field(PROMPT);
    let when = field("Mon, Tue, Wed, Thu, Fri, Sat at 08:15, 16:45 (UTC)");
    let mode = field(state);
    assert!(prompt.origin.y + prompt.size.height <= title.origin.y);
    assert!(when.origin.y + when.size.height <= prompt.origin.y);
    if let Some(result) = last {
        let caption = field("Last run");
        let status = field(result);
        assert!(caption.origin.y + caption.size.height <= mode.origin.y);
        assert!(caption.origin.x + caption.size.width <= status.origin.x);
    }
    println!(
        "Scheduled text fits at {:.0}×{:.0}, prompt {:.0}, timing {:.0}",
        cell.bounds().size.width,
        cell.bounds().size.height,
        prompt.size.height,
        when.size.height
    );
}
