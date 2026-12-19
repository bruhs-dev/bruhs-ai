use crate::{hovered_reveal, HoverReveal};
use objc2::{rc::Retained, AnyThread};
use objc2_app_kit::{
    NSColor, NSTextView, NSTrackingArea, NSTrackingAreaOptions as Options, NSView,
};
use objc2_foundation::{NSPoint, NSRange, NSRect};
use std::{cell::RefCell, rc::Rc};

struct State {
    view: usize,
    reveals: Rc<[HoverReveal]>,
    active: Option<usize>,
}

thread_local! {
    static STATES: RefCell<Vec<State>> = const { RefCell::new(Vec::new()) };
}

fn address(view: &NSTextView) -> usize {
    std::ptr::from_ref(view).addr()
}

fn repaint_from(
    before: Option<(&Rc<[HoverReveal]>, Option<usize>)>,
    reveals: &Rc<[HoverReveal]>,
    active: Option<usize>,
    edited: Option<usize>,
) -> Option<usize> {
    match before {
        Some((old, was)) if was == active && (Rc::ptr_eq(old, reveals) || **old == **reveals) => {
            edited
        }
        _ => Some(0),
    }
}

pub(super) fn set(view: &NSTextView, reveals: &Rc<[HoverReveal]>, edited: Option<usize>) {
    let key = address(view);
    let known = STATES.with_borrow(|states| states.iter().any(|s| s.view == key));
    if reveals.is_empty() && !known {
        return;
    }
    if !known {
        track(view);
    }
    let active = hovered_reveal(reveals, pointer(view).and_then(|at| char_at(view, at)));
    let from = STATES.with_borrow_mut(|states| {
        if let Some(state) = states.iter_mut().find(|s| s.view == key) {
            let from = repaint_from(
                Some((&state.reveals, state.active)),
                reveals,
                active,
                edited,
            );
            state.reveals = reveals.clone();
            state.active = active;
            from
        } else {
            states.push(State {
                view: key,
                reveals: reveals.clone(),
                active,
            });
            Some(0)
        }
    });
    if let Some(from) = from {
        paint(view, reveals, active, from);
    }
}

pub(super) fn moved(view: &NSTextView, at: Option<NSPoint>) {
    let key = address(view);
    let Some(reveals) = STATES.with_borrow(|states| {
        states
            .iter()
            .find(|s| s.view == key)
            .map(|s| s.reveals.clone())
    }) else {
        return;
    };
    let active = hovered_reveal(&reveals, at.and_then(|at| char_at(view, at)));
    let changed = STATES.with_borrow_mut(|states| {
        states
            .iter_mut()
            .find(|s| s.view == key)
            .is_some_and(|s| std::mem::replace(&mut s.active, active) != active)
    });
    if changed {
        paint(view, &reveals, active, 0);
    }
}

pub(super) fn follow(view: &NSTextView) {
    moved(view, pointer(view));
}

pub(super) fn forget(view: &NSTextView) {
    let key = address(view);
    let _ = STATES.try_with(|states| states.borrow_mut().retain(|s| s.view != key));
}

fn track(view: &NSTextView) {
    // SAFETY: The view implements the tracking selectors and owns the area.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            NSRect::default(),
            Options::ActiveInActiveApp
                | Options::MouseMoved
                | Options::MouseEnteredAndExited
                | Options::InVisibleRect,
            Some(view),
            None,
        )
    };
    let view: &NSView = view;
    view.addTrackingArea(&area);
}

fn pointer(view: &NSTextView) -> Option<NSPoint> {
    let window = view.window()?;
    let at = view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
    let visible = view.visibleRect();
    let inside = at.x >= visible.origin.x
        && at.x < visible.origin.x + visible.size.width
        && at.y >= visible.origin.y
        && at.y < visible.origin.y + visible.size.height;
    inside.then_some(at)
}

fn char_at(view: &NSTextView, at: NSPoint) -> Option<usize> {
    // SAFETY: The attached view owns its text system on the main thread.
    let (layout, container) = unsafe { (view.layoutManager()?, view.textContainer()?) };
    if view.string().length() == 0 {
        return None;
    }
    let origin = view.textContainerOrigin();
    let point = NSPoint::new(at.x - origin.x, at.y - origin.y);
    let glyph = layout.glyphIndexForPoint_inTextContainer(point, &container);
    // SAFETY: A null effective-range pointer is allowed for a laid-out glyph.
    let line = unsafe {
        layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
    };
    let within = point.y >= line.origin.y && point.y < line.origin.y + line.size.height;
    within.then(|| layout.characterIndexForGlyphAtIndex(glyph))
}

fn paint(view: &NSTextView, reveals: &[HoverReveal], active: Option<usize>, from: usize) {
    // SAFETY: The attached view owns its layout manager on the main thread.
    let Some(layout) = (unsafe { view.layoutManager() }) else {
        return;
    };
    let length = view.string().length();
    if from >= length {
        return;
    }
    // SAFETY: AppKit exports this attribute name for the process lifetime.
    let key = unsafe { objc2_app_kit::NSForegroundColorAttributeName };
    layout.removeTemporaryAttribute_forCharacterRange(key, NSRange::new(from, length - from));
    let clear: Retained<NSColor> = NSColor::clearColor();
    for (index, reveal) in reveals.iter().enumerate() {
        let range = reveal.shown.start.max(from)..reveal.shown.end;
        if Some(index) == active || range.is_empty() || range.end > length {
            continue;
        }
        // SAFETY: The range is inside the text and the color is an NSColor,
        // the type AppKit expects for a foreground color.
        unsafe {
            layout.addTemporaryAttribute_value_forCharacterRange(
                key,
                &clear,
                NSRange::new(range.start, range.len()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reveals(shown: &[(usize, usize)]) -> Rc<[HoverReveal]> {
        shown
            .iter()
            .map(|&(start, end)| HoverReveal {
                hover: 0..end,
                shown: start..end,
            })
            .collect()
    }

    #[test]
    fn an_unchanged_sync_skips_the_repaint_and_an_append_repaints_only_its_tail() {
        let old = reveals(&[(7, 16)]);
        let same = reveals(&[(7, 16)]);
        assert_eq!(repaint_from(Some((&old, None)), &old, None, None), None);
        assert_eq!(repaint_from(Some((&old, None)), &same, None, None), None);
        assert_eq!(
            repaint_from(Some((&old, None)), &same, None, Some(17)),
            Some(17)
        );
        assert_eq!(
            repaint_from(Some((&old, None)), &same, None, Some(0)),
            Some(0)
        );
    }

    #[test]
    fn new_reveals_a_new_hover_or_a_first_sync_repaint_the_whole_text() {
        let old = reveals(&[(7, 16)]);
        assert_eq!(repaint_from(None, &old, None, None), Some(0));
        assert_eq!(
            repaint_from(Some((&old, None)), &old, Some(0), None),
            Some(0)
        );
        let more = reveals(&[(7, 16), (25, 30)]);
        assert_eq!(
            repaint_from(Some((&old, None)), &more, None, Some(17)),
            Some(0)
        );
    }
}
