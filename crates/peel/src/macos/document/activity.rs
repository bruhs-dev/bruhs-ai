use super::*;
use objc2::{runtime::AnyObject, sel, DefinedClass};
use objc2_app_kit::{NSBezierPath, NSColor, NSLineCapStyle, NSLineJoinStyle, NSView};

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

    pub(super) fn place(&self, mut frame: NSRect, marker: Option<(bool, f64)>) {
        let open = marker.map(|(open, end)| {
            frame.size.width = (end + 20. - frame.origin.x).max(frame.size.width);
            open
        });
        if self.ivars().replace(open) != open {
            NSView::setNeedsDisplay(self, true);
        }
        self.setFrame(frame);
    }

    pub(super) fn draw_disclosure(&self) {
        let Some(open) = self.ivars().get() else {
            return;
        };
        let bounds = self.bounds();
        let x = bounds.size.width - 6.;
        let y = (bounds.size.height / 2.).round();
        let direction = if self.isFlipped() == open { -1. } else { 1. };
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(NSPoint::new(x - 3., y - 1.5 * direction));
        path.lineToPoint(NSPoint::new(x, y + 1.5 * direction));
        path.lineToPoint(NSPoint::new(x + 3., y - 1.5 * direction));
        path.setLineWidth(1.);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.setLineJoinStyle(NSLineJoinStyle::Round);
        NSColor::secondaryLabelColor().setStroke();
        path.stroke();
    }
}
