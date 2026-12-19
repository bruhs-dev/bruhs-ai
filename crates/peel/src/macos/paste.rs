use objc2::{rc::Retained, runtime::AnyObject, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSText};
use objc2_foundation::MainThreadMarker;

pub(super) fn forward(sender: Option<&AnyObject>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: paste: takes one sender. A nil target walks AppKit's responder
    // chain from the key window's first responder on the main thread.
    unsafe {
        NSApplication::sharedApplication(mtm).sendAction_to_from(sel!(paste:), None, sender);
    }
}

pub(super) fn enabled() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    // SAFETY: A nil target and sender ask AppKit's responder chain which object
    // would handle paste:, without sending it.
    let target: Option<Retained<AnyObject>> = unsafe {
        NSApplication::sharedApplication(mtm).targetForAction_to_from(sel!(paste:), None, None)
    };
    target.is_some_and(|target| {
        target
            .downcast_ref::<NSText>()
            .is_none_or(NSText::isEditable)
    })
}

pub(super) fn is_paste(item: &NSMenuItem) -> bool {
    item.action() == Some(sel!(peelPaste:))
}

pub(super) fn retarget(menu: &NSMenu) {
    for item in menu.itemArray() {
        if item.action() == Some(sel!(paste:)) {
            // SAFETY: peelPaste: takes the same single sender as paste:.
            unsafe { item.setAction(Some(sel!(peelPaste:))) };
        }
    }
}
