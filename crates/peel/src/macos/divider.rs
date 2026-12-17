use super::{send, Event};
use crate::{DividerEvent, Input, Key};
use objc2::{define_class, msg_send, rc::Retained, AllocAnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSCursor, NSEvent, NSTrackingArea, NSTrackingAreaOptions as Options, NSView};
use objc2_foundation::{MainThreadMarker, NSRect};

#[expect(
    clippy::cast_possible_truncation,
    reason = "Window points are rounded and saturated to the signed coordinate range"
)]
fn x(event: &NSEvent) -> i32 {
    event.locationInWindow().x.round() as i32
}

define_class!(
    // SAFETY: AppKit supplies the event and retains the tracking view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelVerticalDivider"]
    #[ivars=Key]
    pub(super) struct Divider;

    impl Divider {
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            #[expect(deprecated, reason="columnResizeCursor requires macOS 15")]
            self.addCursorRect_cursor(self.bounds(), &NSCursor::resizeLeftRightCursor());
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event:Option<&NSEvent>)->bool { true }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event:&NSEvent) {self.emit(DividerEvent::Hover(true));}
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event:&NSEvent) {self.emit(DividerEvent::Hover(false));}
        #[unsafe(method(mouseDown:))]
        fn down(&self,event:&NSEvent) { self.emit(DividerEvent::Press(x(event))); }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,event:&NSEvent) { self.emit(DividerEvent::Move(x(event))); }
        #[unsafe(method(mouseUp:))]
        fn up(&self,_event:&NSEvent) { self.emit(DividerEvent::Release); }
    }
);

impl Divider {
    pub(super) fn make(mtm: MainThreadMarker, key: Key) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(key);
        // SAFETY: NSView accepts init and the initialized object owns its tracking area.
        let view: Retained<Self> = unsafe { msg_send![super(this), init] };
        // SAFETY: The owner implements both tracking selectors and outlives the area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::default(),
                Options::ActiveInKeyWindow
                    | Options::MouseEnteredAndExited
                    | Options::InVisibleRect,
                Some(&view),
                None,
            )
        };
        view.addTrackingArea(&area);
        view
    }
    fn emit(&self, event: DividerEvent) {
        if self.window().is_some() {
            send(Event::Input(self.ivars(), Input::Divider(event)));
        }
    }
}
