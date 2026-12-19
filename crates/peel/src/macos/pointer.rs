use objc2::{rc::Retained, AllocAnyThread};
use objc2_app_kit::{NSEvent, NSTrackingArea, NSTrackingAreaOptions as Options, NSView};
use objc2_foundation::NSRect;

pub(super) fn track(content: &NSView) {
    // SAFETY: The content view implements mouseMoved: and mouseExited:,
    // and it owns the tracking area for its whole life.
    let area: Retained<NSTrackingArea> = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::default(),
            Options::ActiveInKeyWindow
                | Options::MouseMoved
                | Options::MouseEnteredAndExited
                | Options::InVisibleRect,
            Some(content),
            None,
        )
    };
    content.addTrackingArea(&area);
}

pub(super) fn location(content: &NSView, event: &NSEvent) -> (f64, f64) {
    let point = content.convertPoint_fromView(event.locationInWindow(), None);
    (point.x, content.bounds().size.height - point.y)
}

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_reveals(&self) {
        for (key, shown) in self.ui.reveals() {
            if let Some(mounted) = self.mounted.get(key) {
                mounted.view().setAlphaValue(if shown { 1. } else { 0. });
            }
        }
    }
}
