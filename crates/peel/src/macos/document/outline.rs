use super::*;
use objc2_app_kit::NSBezierPath;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Outline {
    key: usize,
    first: usize,
    last: usize,
    ink: Rgb,
}

thread_local! {
    static OUTLINES: RefCell<Vec<Outline>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn forget(view: &NSTextView) {
    let key = std::ptr::from_ref(view).addr();
    let _ = OUTLINES.try_with(|all| all.borrow_mut().retain(|item| item.key != key));
}

pub(super) fn update(view: &NSTextView, style: Option<&ControlStyle>, units: usize) -> bool {
    let key = std::ptr::from_ref(view).addr();
    let next = style
        .filter(|style| style.search_match.is_some())
        .and_then(|style| style.search_outline.as_ref())
        .filter(|(range, _)| !range.is_empty() && range.end <= units)
        .map(|(range, ink)| Outline {
            key,
            first: range.start,
            last: range.end - 1,
            ink: *ink,
        });
    let changed = OUTLINES.with_borrow_mut(|all| {
        let old = all.iter().position(|item| item.key == key);
        if old.map(|index| all[index]) == next {
            return false;
        }
        if let Some(index) = old {
            all.swap_remove(index);
        }
        all.extend(next);
        true
    });
    if changed {
        view.setNeedsDisplay(true);
    }
    next.is_some()
}

pub(super) fn current(view: &NSTextView) -> Option<Outline> {
    let key = std::ptr::from_ref(view).addr();
    OUTLINES.with_borrow(|all| all.iter().find(|item| item.key == key).copied())
}

pub(super) fn draw(view: &NSTextView, item: Outline) {
    if item.last >= view.string().length() {
        return;
    }
    // SAFETY: The document is drawing its own attached text system on the main thread.
    let (Some(layout), Some(container)) = (unsafe { (view.layoutManager(), view.textContainer()) })
    else {
        return;
    };
    let line = |at| {
        let glyph = layout.glyphIndexForCharacterAtIndex(at);
        layout.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
    };
    let first = line(item.first);
    let last = line(item.last);
    let y = view.textContainerOrigin().y;
    let top = (first.origin.y + y).floor().max(0.);
    let bottom = (last.origin.y + last.size.height + y)
        .ceil()
        .min(view.bounds().size.height);
    let width = view.bounds().size.width;
    if bottom - top < 2. || width < 2. {
        return;
    }
    let frame = NSRect::new(
        NSPoint::new(0.5, top + 0.5),
        NSSize::new(width - 1., bottom - top - 1.),
    );
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, 4., 4.);
    color(item.ink).setStroke();
    path.setLineWidth(1.);
    path.stroke();
}
