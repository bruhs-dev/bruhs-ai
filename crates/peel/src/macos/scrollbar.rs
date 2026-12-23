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
use std::cell::{Cell, RefCell};

#[derive(Clone, Copy)]
struct Inline {
    start: usize,
    offset: f64,
    limit: f64,
    seek: fn(&NSTextView, usize, f64),
}

pub(super) struct State {
    inline: Cell<Option<Inline>>,
    vertical: bool,
    both: bool,
    thumb: Cell<Option<Thumb>>,
    colors: std::cell::RefCell<(Retained<NSColor>, Retained<NSColor>)>,
    over: Cell<bool>,
    grab: Cell<Option<f64>>,
    quiet: RefCell<Option<Retained<NSTrackingArea>>>,
    near: Cell<bool>,
}

define_class!(
    // SAFETY: AppKit owns the track as a child of its scroll view. Drawing,
    // notifications, pointer events and accessibility run on the main thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelScrollTrack"]
    #[ivars=State]
    pub(super) struct Track;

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
            if !active && !state.near.get() && state.quiet.borrow().is_some() { return; }
            let width = Thumb::width(active);
            let edge = self.edge() - width;
            let rect = if state.vertical {
                NSRect::new(NSPoint::new(edge, thumb.start), NSSize::new(width, thumb.size))
            } else {
                NSRect::new(NSPoint::new(thumb.start, edge), NSSize::new(thumb.size, width))
            };
            let colors = state.colors.borrow();
            if active { colors.1.setFill() } else { colors.0.setFill() }
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, width / 2., width / 2.).fill();
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, event: &NSEvent) {
            self.crossing(event).set(true);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, event: &NSEvent) {
            self.crossing(event).set(false);
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            let Some(thumb) = self.ivars().thumb.get() else { return };
            let (at, across) = self.point(event);
            let on_thumb = (thumb.start..=thumb.start + thumb.size).contains(&at)
                && (self.edge() - Thumb::width(true)..=self.edge()).contains(&across);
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
    fn edge(&self) -> f64 {
        if self.ivars().inline.get().is_some() {
            self.bounds().size.height - 2.
        } else if self.ivars().quiet.borrow().is_some() {
            TRACK
        } else {
            TRACK - INSET
        }
    }

    fn crossing(&self, event: &NSEvent) -> &Cell<bool> {
        let state = self.ivars();
        let region = state.quiet.borrow();
        if region.is_some() && event.trackingArea() == *region {
            &state.near
        } else {
            &state.over
        }
    }

    fn document(&self) -> Option<Retained<NSView>> {
        if self.ivars().inline.get().is_some() {
            // SAFETY: The inline track is installed directly on the text view.
            return unsafe { self.superview() };
        }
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
        if let Some(code) = self.ivars().inline.get() {
            return (code.offset, self.frame().size.width, code.limit);
        }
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
        if let Some(code) = self.ivars().inline.get() {
            let Some(view) = doc.downcast_ref::<NSTextView>() else {
                return false;
            };
            (code.seek)(view, code.start, next);
            return true;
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
        if *vertical && bounds.origin.y <= 0.5 {
            if let Some(table) = doc.downcast_ref::<super::list::ListView>() {
                table.ivars().clear_above();
            }
        }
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

pub(super) fn recolor(view: &NSView, style: ScrollbarStyle) {
    for child in view.subviews().iter() {
        if let Some(track) = child.downcast_ref::<Track>() {
            track
                .ivars()
                .colors
                .replace((color(style.thumb), color(style.active)));
            track.setNeedsDisplay(true);
        }
    }
}

pub(super) fn quiet(scroll: &NSScrollView) {
    use NSTrackingAreaOptions as Options;
    for child in scroll.subviews().iter() {
        let Some(track) = child.downcast_ref::<Track>() else {
            continue;
        };
        // SAFETY: The track implements both crossing methods and is a child of
        // the scroll view that keeps this area.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::default(),
                Options::ActiveInKeyWindow
                    | Options::MouseEnteredAndExited
                    | Options::InVisibleRect,
                Some(track),
                None,
            )
        };
        scroll.addTrackingArea(&area);
        track.ivars().quiet.replace(Some(area));
        track.setNeedsDisplay(true);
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
        let track = Track::create(scroll, style, vertical, both);
        if !vertical && doc.downcast_ref::<super::area::Page>().is_some() {
            if let Some(name) = scroll.accessibilityLabel() {
                track.setAccessibilityLabel(Some(&name));
            }
        }
        // SAFETY: The track implements the notification selector and unregisters on drop.
        unsafe {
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
        }
        track.refresh();
    }
}

impl Track {
    fn create(
        parent: &NSView,
        style: ScrollbarStyle,
        vertical: bool,
        both: bool,
    ) -> Retained<Self> {
        let this = Track::alloc(parent.mtm()).set_ivars(State {
            inline: Cell::new(None),
            vertical,
            both,
            thumb: Cell::new(None),
            over: Cell::new(false),
            grab: Cell::new(None),
            quiet: RefCell::default(),
            near: Cell::new(false),
            colors: std::cell::RefCell::new((color(style.thumb), color(style.active))),
        });
        // SAFETY: NSView initializes the allocated main-thread subclass and its ivars.
        let track: Retained<Track> = unsafe { msg_send![super(this), init] };
        track.setHidden(true);
        parent.addSubview(&track);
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

        track
    }

    pub(super) fn inline(
        view: &NSTextView,
        style: ScrollbarStyle,
        start: usize,
        seek: fn(&NSTextView, usize, f64),
    ) -> Retained<Self> {
        let track = Self::create(view, style, false, false);
        track.setAccessibilityIdentifier(Some(&NSString::from_str(&format!(
            "scroll-snippet-{start}"
        ))));
        track.setAccessibilityLabel(Some(&NSString::from_str("Scroll code horizontally")));
        track.ivars().inline.set(Some(Inline {
            start,
            offset: 0.,
            limit: 0.,
            seek,
        }));
        track
    }

    pub(super) fn position_inline(&self, frame: NSRect, limit: f64, offset: f64) {
        let state = self.ivars();
        let Some(mut inline) = state.inline.get() else {
            return;
        };
        inline.offset = offset;
        inline.limit = limit;
        state.inline.set(Some(inline));
        let width = frame.size.width;
        let thumb = Thumb::layout(width, width, limit, offset);
        if self.frame() != frame {
            state.grab.set(None);
            self.setFrame(frame);
        }
        if state.thumb.replace(thumb) != thumb {
            self.setHidden(thumb.is_none());
            self.setNeedsDisplay(true);
        }
    }
}
