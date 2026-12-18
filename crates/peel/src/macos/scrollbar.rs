use super::style::color;
use crate::view::scrollbar::{Thumb, INSET, TRACK};
use crate::ScrollbarStyle;
use objc2::{
    define_class, msg_send, rc::Retained, runtime::AnyObject, sel, AllocAnyThread, DefinedClass,
    MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use std::cell::Cell;

struct State {
    vertical: bool,
    both: bool,
    thumb: Cell<Option<Thumb>>,
    rest: Retained<NSColor>,
    active: Retained<NSColor>,
    over: Cell<bool>,
    grab: Cell<Option<f64>>,
}

define_class!(
    // SAFETY: AppKit owns the track as a child of its scroll view. Drawing,
    // notifications, pointer events and accessibility run on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelScrollTrack"]
    #[ivars=State]
    struct Track;

    impl Track {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }

        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::arrowCursor());
        }

        #[unsafe(method(peelScrollChanged:))]
        fn changed(&self, _: &NSNotification) { self.refresh(); }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let state = self.ivars();
            let Some(thumb) = state.thumb.get() else { return };
            let active = state.over.get() || state.grab.get().is_some();
            let width = Thumb::width(active);
            let edge = TRACK - INSET - width;
            let rect = if state.vertical {
                NSRect::new(NSPoint::new(edge, thumb.start), NSSize::new(width, thumb.size))
            } else {
                NSRect::new(NSPoint::new(thumb.start, edge), NSSize::new(thumb.size, width))
            };
            if active { state.active.setFill() } else { state.rest.setFill() }
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, width / 2., width / 2.).fill();
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _: &NSEvent) {
            self.ivars().over.set(true);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) {
            self.ivars().over.set(false);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            let Some(thumb) = self.ivars().thumb.get() else { return };
            let (at, across) = self.point(event);
            let on_thumb = (thumb.start..=thumb.start + thumb.size).contains(&at)
                && (TRACK - INSET - Thumb::width(true)..=TRACK - INSET).contains(&across);
            let grab = if on_thumb { at - thumb.start } else { thumb.size / 2. };
            self.ivars().grab.set(Some(grab));
            self.setNeedsDisplay(true);
            if !on_thumb { self.seek(at); }
        }

        #[unsafe(method(mouseDragged:))]
        fn drag(&self, event: &NSEvent) { self.seek(self.point(event).0); }

        #[unsafe(method(mouseUp:))]
        fn up(&self, _: &NSEvent) {
            self.ivars().grab.set(None);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Retained<NSNumber> {
            NSNumber::numberWithDouble(self.position().unwrap_or_default())
        }

        #[unsafe(method(setAccessibilityValue:))]
        fn set_value(&self, value: Option<&AnyObject>) {
            if let Some(n) = value.and_then(|v| v.downcast_ref::<NSNumber>()) {
                self.go(n.doubleValue());
            }
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self) -> bool { self.page(1.) }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self) -> bool { self.page(-1.) }
    }
);

impl Drop for Track {
    fn drop(&mut self) {
        // SAFETY: This view only registers itself for its own clip and document.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self) };
    }
}

impl Track {
    fn document(&self) -> Option<Retained<NSView>> {
        // SAFETY: The track is installed as a direct child of the scroll view.
        unsafe { self.superview() }?
            .downcast::<NSScrollView>()
            .ok()?
            .documentView()
    }

    fn point(&self, event: &NSEvent) -> (f64, f64) {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        if self.ivars().vertical {
            (point.y, point.x)
        } else {
            (point.x, point.y)
        }
    }

    fn seek(&self, at: f64) {
        let state = self.ivars();
        if let (Some(thumb), Some(grab)) = (state.thumb.get(), state.grab.get()) {
            if let Some(fraction) = thumb.fraction(at, grab) {
                self.go(fraction);
            }
        }
    }

    fn range(&self, doc: &NSView) -> (f64, f64, f64) {
        let rect = doc.visibleRect();
        let size = doc.bounds().size;
        if self.ivars().vertical {
            (
                rect.origin.y,
                rect.size.height,
                size.height - rect.size.height,
            )
        } else {
            (rect.origin.x, rect.size.width, size.width - rect.size.width)
        }
    }

    fn position(&self) -> Option<f64> {
        let (offset, _, limit) = self.range(&*self.document()?);
        (limit > 0.).then(|| (offset / limit).clamp(0., 1.))
    }

    fn page(&self, direction: f64) -> bool {
        let Some(doc) = self.document() else {
            return false;
        };
        let (offset, visible, limit) = self.range(&doc);
        limit > 0. && self.go((offset + direction * visible) / limit)
    }

    fn go(&self, fraction: f64) -> bool {
        let Some(doc) = self.document() else {
            return false;
        };
        let (offset, _, limit) = self.range(&doc);
        let next = fraction.clamp(0., 1.) * limit;
        if !next.is_finite() || next == offset || limit <= 0. {
            return false;
        }
        let mut point = doc.visibleRect().origin;
        if self.ivars().vertical {
            point.y = next;
        } else {
            point.x = next;
        }
        doc.scrollPoint(point);
        true
    }

    fn refresh(&self) {
        let Some(doc) = self.document() else { return };
        // SAFETY: Both text and table documents belong to their enclosing clip view.
        let Some(clip) = (unsafe { doc.superview() }) else {
            return;
        };
        let State {
            vertical,
            both,
            thumb,
            grab,
            over,
            ..
        } = self.ivars();
        let bounds = clip.bounds();
        let frame = clip.frame();
        let size = doc.bounds().size;
        let limit_x = size.width - bounds.size.width;
        let limit_y = size.height - bounds.size.height;
        let corner = if *both && limit_x > 0.5 && limit_y > 0.5 {
            TRACK
        } else {
            0.
        };
        let (rect, next) = if *vertical {
            let length = frame.size.height - corner;
            (
                NSRect::new(
                    NSPoint::new(frame.origin.x + frame.size.width - TRACK, frame.origin.y),
                    NSSize::new(TRACK, length),
                ),
                Thumb::layout(length, bounds.size.height, limit_y, bounds.origin.y),
            )
        } else {
            let length = frame.size.width - corner;
            (
                NSRect::new(
                    NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height - TRACK),
                    NSSize::new(length, TRACK),
                ),
                Thumb::layout(length, bounds.size.width, limit_x, bounds.origin.x),
            )
        };
        let previous = thumb.replace(next);
        if next.is_none() {
            if previous.is_some() {
                over.set(false);
                grab.set(None);
                self.setHidden(true);
            }
            return;
        }
        if self.frame() != rect {
            grab.set(None);
            self.setFrame(rect);
        }
        if previous.is_none() {
            self.setHidden(false);
        }
        if previous != next {
            self.setNeedsDisplay(true);
        }
    }
}

pub(super) fn install(scroll: &NSScrollView, style: ScrollbarStyle, both: bool) {
    let Some(doc) = scroll.documentView() else {
        return;
    };
    // SAFETY: The mounted document's immediate parent is the scroll view's clip.
    let Some(clip) = (unsafe { doc.superview() }) else {
        return;
    };
    scroll.setHasVerticalScroller(false);
    scroll.setHasHorizontalScroller(false);
    clip.setPostsBoundsChangedNotifications(true);
    clip.setPostsFrameChangedNotifications(true);
    doc.setPostsFrameChangedNotifications(true);
    for vertical in [true, false] {
        if !vertical && !both {
            break;
        }
        let this = Track::alloc(scroll.mtm()).set_ivars(State {
            vertical,
            both,
            thumb: Cell::new(None),
            over: Cell::new(false),
            grab: Cell::new(None),
            rest: color(style.thumb),
            active: color(style.active),
        });
        // SAFETY: NSView initializes the allocated main-thread subclass and its ivars.
        let track: Retained<Track> = unsafe { msg_send![super(this), init] };
        track.setHidden(true);
        scroll.addSubview(&track);
        track.setAccessibilityElement(true);
        track.setAccessibilityIdentifier(Some(&NSString::from_str(if vertical {
            "peel-scroll-y"
        } else {
            "peel-scroll-x"
        })));
        track.setAccessibilityOrientation(if vertical {
            NSAccessibilityOrientation::Vertical
        } else {
            NSAccessibilityOrientation::Horizontal
        });
        // SAFETY: The role and notification names are AppKit constants. The track
        // implements the selectors and unregisters before its ivars are dropped.
        unsafe {
            track.setAccessibilityRole(Some(NSAccessibilityScrollBarRole));
            track.setAccessibilityMinValue(Some(&NSNumber::numberWithDouble(0.)));
            track.setAccessibilityMaxValue(Some(&NSNumber::numberWithDouble(1.)));
            for (view, name) in [
                (&clip, NSViewBoundsDidChangeNotification),
                (&clip, NSViewFrameDidChangeNotification),
                (&doc, NSViewFrameDidChangeNotification),
            ] {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &track,
                    sel!(peelScrollChanged:),
                    Some(name),
                    Some(view),
                );
            }
            use NSTrackingAreaOptions as Options;
            let area = NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::default(),
                Options::ActiveInKeyWindow
                    | Options::MouseEnteredAndExited
                    | Options::InVisibleRect,
                Some(&track),
                None,
            );
            track.addTrackingArea(&area);
        }
        track.refresh();
    }
}
