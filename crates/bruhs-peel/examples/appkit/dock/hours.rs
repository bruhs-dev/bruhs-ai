use super::*;

pub(super) fn check_hour_scroll(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    let track = control(window, "calendar-time-scroll");
    let frame = track.convertRect_toView(track.bounds(), None);
    assert_eq!(frame.size.width, 16.);
    let button = track
        .downcast_ref::<objc2_app_kit::NSButton>()
        .expect("scroll button");
    let target = button.target().expect("scroll target");
    assert!(
        track.trackingAreas().iter().any(|area| area
            .owner()
            .is_some_and(|owner| std::ptr::eq(&*owner, &*target))),
        "scrollbar has no hover tracking"
    );
    let mouse = |kind, y| {
        let point = NSPoint::new(frame.origin.x + 8., frame.origin.y + frame.size.height - y);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, Mod::empty(), 0., window.windowNumber(), None, 1, 1, 1.
        ).expect("scrollbar pointer");
        window.sendEvent(&event);
    };
    mouse(NSEventType::LeftMouseDown, 8.);
    control(window, "slot-0-0");
    mouse(NSEventType::LeftMouseDragged, frame.size.height - 8.);
    control(window, "slot-0-23");
    assert!(find_control(window, "slot-0-0").is_none());
    mouse(NSEventType::LeftMouseDragged, 8.);
    mouse(NSEventType::LeftMouseUp, 8.);
    control(window, "slot-0-0");
    assert!(find_control(window, "agenda-title").is_none());
    println!("AppKit calendar scrollbar reached both ends without creating an event");
}

pub(super) fn check_hour(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::NSAccessibility;
    let key = (0..24)
        .map(|hour| format!("slot-0-{hour}"))
        .find(|key| find_control(window, key).is_some_and(|v| v.frame().size.height >= 36.))
        .expect("visible calendar hour");
    let slot = control(window, &key);
    let name = NSAccessibility::accessibilityLabel(&*slot).expect("hour label");
    assert!(name.to_string().starts_with("Create event on "));
    press(window, &key);
    let field = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("slot title");
    assert!(field.currentEditor().is_some());
    enter(window);
    let editor = field
        .currentEditor()
        .expect("empty title keeps focus")
        .downcast::<NSTextView>()
        .expect("title editor");
    // SAFETY: This is our test window's active, empty field editor.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Pairing 🍊"), NSRange::new(0, 0));
    }
    press(window, "calendar-composer-more");
    let title = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("event dialog");
    assert_eq!(title.stringValue().to_string(), "Pairing 🍊");
    control(window, "event-start");
    press(window, "agenda-cancel");
    press(window, &key);
    let field = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("slot title");
    let editor = field
        .currentEditor()
        .expect("new slot")
        .downcast::<NSTextView>()
        .expect("title editor");
    // SAFETY: The test reopened the same empty slot in its own window.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Pairing 🍊"), NSRange::new(0, 0));
    }
    enter(window);
    press(window, "block-0-0");
    press(window, "calendar-card-edit");
    let title = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("created event");
    assert_eq!(title.stringValue().to_string(), "Pairing 🍊");
    press(window, "agenda-delete");
    press(window, "agenda-confirm");
    assert!(find_control(window, "block-0-0").is_none());
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    for cancel in [true, false] {
        let slot = control(window, &key);
        let top = slot.convertRect_toView(slot.bounds(), None);
        let point = |dy| NSPoint::new(top.origin.x + 10., top.origin.y + top.size.height - dy);
        let mouse = |kind, dy| {
            let event=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,point(dy),Mod::empty(),0.,window.windowNumber(),None,1,1,1.
            ).expect("calendar event");
            window.sendEvent(&event);
        };
        mouse(NSEventType::LeftMouseDown, 4.);
        mouse(NSEventType::LeftMouseDragged, 60.);
        if cancel {
            send_key(window, "\u{1b}", 53, Mod::empty());
        }
        mouse(NSEventType::LeftMouseUp, 60.);
        if cancel {
            assert!(find_control(window, "agenda-title").is_none());
        }
    }
    press(window, "calendar-composer-more");
    let end = control(window, "event-end")
        .downcast::<NSTextField>()
        .expect("range end");
    assert!(end.stringValue().to_string().ends_with(":30"));
    press(window, "agenda-cancel");
    let task = control(window, "calendar-task-1");
    let start = task.convertPoint_toView(NSPoint::new(12., 10.), None);
    let destination =
        control(window, &key).convertRect_toView(control(window, &key).bounds(), None);
    let end = NSPoint::new(
        destination.origin.x + 15.,
        destination.origin.y + destination.size.height - 2.,
    );
    let mouse = |kind, point| {
        let event=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,point,Mod::empty(),0.,window.windowNumber(),None,1,1,1.
        ).expect("task event");
        window.sendEvent(&event);
    };
    mouse(NSEventType::LeftMouseDown, start);
    mouse(NSEventType::LeftMouseDragged, end);
    mouse(NSEventType::LeftMouseUp, end);
    assert!(find_control(window, "calendar-task-1").is_none());
    let block = control(window, "block-0-0")
        .downcast::<objc2_app_kit::NSButton>()
        .expect("dropped block");
    assert_eq!(
        block.title().to_string().lines().next(),
        Some("Focus: Write the brief")
    );
    let rect = || {
        let block = control(window, "block-0-0");
        block.convertRect_toView(block.bounds(), None)
    };
    let before = rect();
    let top = before.origin.y + before.size.height;
    for (i, (from, to)) in [(6., 46.), (36., 60.)].into_iter().enumerate() {
        let r = rect();
        let point = |dy| NSPoint::new(r.origin.x + 10., r.origin.y + r.size.height - dy);
        mouse(NSEventType::LeftMouseDown, point(from));
        mouse(NSEventType::LeftMouseDragged, point(to));
        mouse(NSEventType::LeftMouseUp, point(to));
        let after = rect();
        assert_eq!(after.origin.y + after.size.height, top - 40.);
        assert_eq!(after.size.height, if i == 0 { 39. } else { 59. });
    }
    press(window, "block-0-0");
    press(window, "calendar-card-edit");
    let time = |key| {
        control(window, key)
            .downcast::<NSTextField>()
            .expect("event time")
            .stringValue()
            .to_string()
    };
    let start = time("event-start");
    let day = start.strip_suffix("T01:00").expect("moved from midnight");
    assert_eq!(time("event-end"), format!("{day}T02:30"));
    press(window, "agenda-cancel");
    println!("AppKit hour draft, options, Return, reopen, delete, cancel, range, task drop, move and resize passed");
}
