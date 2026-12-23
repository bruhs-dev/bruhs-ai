use super::{send, Event};
use crate::{DividerEvent, Input, Key};
use objc2::{define_class, msg_send, rc::Retained, AllocAnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSCursor, NSEvent, NSTrackingArea, NSTrackingAreaOptions as Options, NSView};
use objc2_foundation::{MainThreadMarker, NSRect};

#[expect(
    clippy::cast_possible_truncation,
    reason = "Window points are rounded and saturated to the signed coordinate range"
)]
fn point(event: &NSEvent, horizontal: bool) -> i32 {
    let at = event.locationInWindow();
    (if horizontal { -at.y } else { at.x }).round() as i32
}

define_class!(
    // SAFETY: AppKit supplies the event and retains the tracking view on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelVerticalDivider"]
    #[ivars=(Key,bool)]
    pub(super) struct Divider;

    impl Divider {
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            #[expect(deprecated, reason="columnResizeCursor requires macOS 15")]
            let cursor=if self.ivars().1 { NSCursor::resizeUpDownCursor() } else { NSCursor::resizeLeftRightCursor() };
            self.addCursorRect_cursor(self.bounds(), &cursor);
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event:Option<&NSEvent>)->bool { true }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event:&NSEvent) {self.emit(DividerEvent::Hover(true));}
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event:&NSEvent) {self.emit(DividerEvent::Hover(false));}
        #[unsafe(method(mouseDown:))]
        fn down(&self,event:&NSEvent) { self.emit(DividerEvent::Press(point(event,self.ivars().1))); }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self,event:&NSEvent) { self.emit(DividerEvent::Move(point(event,self.ivars().1))); }
        #[unsafe(method(mouseUp:))]
        fn up(&self,_event:&NSEvent) { self.emit(DividerEvent::Release); }
    }
);

impl Divider {
    pub(super) fn make(mtm: MainThreadMarker, key: Key, horizontal: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars((key, horizontal));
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
            send(Event::Input(self.ivars().0, Input::Divider(event)));
        }
    }
}

pub(super) fn raise(control: &NSView) {
    // SAFETY: Mounted views are read on the main thread and objc2 retains the superview.
    let Some(parent) = (unsafe { control.superview() }) else {
        return;
    };
    let frame = control.frame();
    let behind = parent
        .subviews()
        .to_vec()
        .into_iter()
        .take_while(|view| **view != *control)
        .filter_map(|view| view.downcast::<Divider>().ok())
        .filter(|divider| {
            let grab = divider.frame();
            let apart = |at: f64, size: f64, from: f64, length: f64| {
                at >= from + length || from >= at + size
            };
            !apart(
                grab.origin.x,
                grab.size.width,
                frame.origin.x,
                frame.size.width,
            ) && !apart(
                grab.origin.y,
                grab.size.height,
                frame.origin.y,
                frame.size.height,
            )
        })
        .collect::<Vec<_>>();
    for divider in behind {
        parent.addSubview(&divider);
    }
}
