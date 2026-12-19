use objc2::{msg_send, rc::Retained};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEvent, NSEventModifierFlags, NSEventType, NSTableView,
    NSUserInterfaceItemIdentification, NSView, NSWindow,
};
use objc2_foundation::NSPoint;

fn pointer(window: &NSWindow, table: &NSTableView, row: isize) -> Retained<NSEvent> {
    let rect = table.rectOfRow(row);
    let point = table.convertPoint_toView(NSPoint::new(40., rect.origin.y + 10.), None);
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::MouseMoved,
        point,
        NSEventModifierFlags::empty(),
        0.,
        window.windowNumber(),
        None,
        0,
        0,
        0.,
    )
    .expect("pointer event")
}

fn visible_button(view: &NSView, key: &str) -> Option<Retained<NSButton>> {
    if view.isHidden() {
        return None;
    }
    let subviews = view.subviews();
    (0..subviews.count()).find_map(|i| {
        let child = subviews.objectAtIndex(i);
        if child.isHidden() {
            return None;
        }
        if child.identifier().is_some_and(|id| id.to_string() == key) {
            return child.downcast::<NSButton>().ok();
        }
        visible_button(&child, key)
    })
}

fn menu_button(table: &NSTableView, row: isize) -> Option<Retained<NSButton>> {
    let cell = table.viewAtColumn_row_makeIfNecessary(0, row, false)?;
    visible_button(&cell, "peel-row-menu")
}

pub fn revealed(table: &NSTableView, row: isize) -> bool {
    menu_button(table, row).is_some()
}

pub fn check(window: &NSWindow, table: &NSTableView) {
    assert!(
        menu_button(table, 1).is_none(),
        "actions stay hidden until hover"
    );
    let moved = pointer(window, table, 1);
    // SAFETY: The list handles mouseMoved: on the main thread for this window's event.
    unsafe {
        let _: () = msg_send![table, mouseMoved: &*moved];
    }
    let button = menu_button(table, 1).expect("hover reveals the row's menu button");
    assert_eq!(
        button
            .accessibilityLabel()
            .map(|label| label.to_string())
            .as_deref(),
        Some("Thread actions")
    );
    assert!(menu_button(table, 2).is_none());
    let moved = pointer(window, table, 2);
    // SAFETY: As above, for the next row.
    unsafe {
        let _: () = msg_send![table, mouseMoved: &*moved];
    }
    assert!(menu_button(table, 1).is_none() && menu_button(table, 2).is_some());
    let at = moved.locationInWindow();
    // SAFETY: A null tracking area user-data pointer is valid for an
    // exit event, and the list handles mouseExited: on the main thread.
    unsafe {
        let left = NSEvent::enterExitEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_trackingNumber_userData(
            NSEventType::MouseExited,
            at,
            NSEventModifierFlags::empty(),
            0.,
            window.windowNumber(),
            None,
            0,
            0,
            std::ptr::null_mut(),
        )
        .expect("exit event");
        let _: () = msg_send![table, mouseExited: &*left];
    }
    assert!(
        menu_button(table, 2).is_none(),
        "leaving the list hides the actions"
    );
    println!("AppKit thread rows reveal their actions button on hover");
}
