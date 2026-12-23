use super::*;
use objc2::{runtime::AnyObject, sel, DefinedClass};
use objc2_app_kit::{NSBezierPath, NSColor, NSLineCapStyle, NSLineJoinStyle, NSView};

const CHEVRON_DROP: f64 = 0.5;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Marker {
    pub open: bool,
    pub end: f64,
    pub middle: f64,
    pub color: Option<crate::Rgb>,
}

impl TextPress {
    pub(super) fn create(view: &NSTextView, target: Option<&AnyObject>) -> Retained<NSButton> {
        let object = Self::alloc(view.mtm()).set_ivars(Cell::new(None));
        // SAFETY: The button has initialized ivars and inherits NSButton's initializer.
        let press: Retained<Self> =
            unsafe { msg_send![super(object),initWithFrame:NSRect::default()] };
        press.setBordered(false);
        press.setTitle(&NSString::new());
        // SAFETY: The mounted document's delegate implements this button action.
        unsafe {
            press.setTarget(target);
            press.setAction(Some(sel!(peelTextPress:)));
        }
        Retained::into_super(press)
    }

    pub(super) fn place(&self, mut frame: NSRect, marker: Option<Marker>) {
        let chevron = marker.map(|marker| {
            frame.size.width = (marker.end + 20. - frame.origin.x).max(frame.size.width);
            Marker {
                middle: marker.middle + CHEVRON_DROP - frame.origin.y,
                ..marker
            }
        });
        if self.ivars().replace(chevron) != chevron {
            NSView::setNeedsDisplay(self, true);
        }
        self.setFrame(frame);
    }

    pub(super) fn draw_disclosure(&self) {
        let Some(Marker {
            open,
            middle,
            color: ink,
            ..
        }) = self.ivars().get()
        else {
            return;
        };
        let bounds = self.bounds();
        let x = bounds.size.width - 6.;
        let y = if self.isFlipped() {
            middle
        } else {
            bounds.size.height - middle
        };
        let direction = if self.isFlipped() == open { -1. } else { 1. };
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(NSPoint::new(x - 3., y - 1.5 * direction));
        path.lineToPoint(NSPoint::new(x, y + 1.5 * direction));
        path.lineToPoint(NSPoint::new(x + 3., y - 1.5 * direction));
        path.setLineWidth(1.);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.setLineJoinStyle(NSLineJoinStyle::Round);
        ink.map_or_else(NSColor::secondaryLabelColor, color)
            .setStroke();
        path.stroke();
    }
}

pub(super) fn fit_line(
    layout: &objc2_app_kit::NSLayoutManager,
    glyph: usize,
    top: f64,
    frame: &mut NSRect,
) {
    // SAFETY: The glyph is in this layout manager. No effective range is requested.
    let line = unsafe {
        layout.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
    };
    frame.origin.y = top + line.origin.y;
    frame.size.height = line.size.height;
}
