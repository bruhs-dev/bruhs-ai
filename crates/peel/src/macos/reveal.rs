use crate::{hovered_reveal, HoverReveal};
use objc2::{rc::Retained, AnyThread};
use objc2_app_kit::{
    NSColor, NSTextView, NSTrackingArea, NSTrackingAreaOptions as Options, NSView,
};
use objc2_foundation::{NSPoint, NSRange, NSRect};
use std::{cell::RefCell, rc::Rc};

pub(super) struct Icon {
    press: Retained<objc2_app_kit::NSButton>,
    image: Retained<objc2_app_kit::NSImage>,
    range: std::ops::Range<usize>,
}

impl Icon {
    pub(super) fn new(
        press: &objc2_app_kit::NSButton,
        range: std::ops::Range<usize>,
        svg: &'static [u8],
        size: u16,
    ) -> Option<Self> {
        use objc2::Message;
        let image = super::style::svg(svg, false, size, 0, 0)?;
        press.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageOnly);
        press.setImage(None);
        Some(Self {
            press: press.retain(),
            image,
            range,
        })
    }

    pub(super) fn reset(&self) {
        self.press.setImage(None);
        self.press.setToolTip(None);
        self.press
            .setImagePosition(objc2_app_kit::NSCellImagePosition::NoImage);
    }

    fn show(&self, visible: bool) {
        use objc2_app_kit::NSAccessibility;
        if self.press.image().is_some() == visible {
            return;
        }
        self.press.setImage(visible.then_some(&self.image));
        let label = visible.then(|| self.press.accessibilityLabel()).flatten();
        self.press.setToolTip(label.as_deref());
    }
}

struct State {
    icons: Rc<[Icon]>,
    view: usize,
    reveals: Rc<[HoverReveal]>,
    active: Option<usize>,
    keyboard: Option<usize>,
}

thread_local! {
    static STATES: RefCell<Vec<State>> = const { RefCell::new(Vec::new()) };
}

fn address(view: &NSTextView) -> usize {
    std::ptr::from_ref(view).addr()
}

fn active_reveal(
    reveals: &[HoverReveal],
    pointer: Option<usize>,
    keyboard: Option<usize>,
) -> Option<usize> {
    hovered_reveal(reveals, pointer).or_else(|| hovered_reveal(reveals, keyboard))
}

fn keyboard_of(key: usize) -> Option<usize> {
    STATES.with_borrow(|states| states.iter().find(|s| s.view == key)?.keyboard)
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

pub(super) fn set(
    view: &NSTextView,
    reveals: &Rc<[HoverReveal]>,
    edited: Option<usize>,
    icons: &Rc<[Icon]>,
) {
    let key = address(view);
    let known = STATES.with_borrow(|states| states.iter().any(|s| s.view == key));
    if reveals.is_empty() && !known {
        return;
    }
    if !known {
        track(view);
    }
    let active = active_reveal(
        reveals,
        pointer(view).and_then(|at| char_at(view, at)),
        keyboard_of(key),
    );
    let from = STATES.with_borrow_mut(|states| {
        if let Some(state) = states.iter_mut().find(|s| s.view == key) {
            let from = repaint_from(
                Some((&state.reveals, state.active)),
                reveals,
                active,
                edited,
            );
            let changed =
                !Rc::ptr_eq(icons, &state.icons) && !(icons.is_empty() && state.icons.is_empty());
            state.icons = icons.clone();
            state.reveals = reveals.clone();
            state.active = active;
            if changed {
                Some(0)
            } else {
                from
            }
        } else {
            states.push(State {
                icons: icons.clone(),
                view: key,
                reveals: reveals.clone(),
                active,
                keyboard: None,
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
    let active = active_reveal(
        &reveals,
        at.and_then(|at| char_at(view, at)),
        keyboard_of(key),
    );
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

pub(super) fn focus(view: &NSTextView, at: Option<usize>) {
    let key = address(view);
    let known = STATES.with_borrow_mut(|states| {
        states
            .iter_mut()
            .find(|s| s.view == key)
            .map(|s| s.keyboard = at)
            .is_some()
    });
    if known {
        follow(view);
    }
}

fn document_of(press: &NSView) -> Option<Retained<NSTextView>> {
    // SAFETY: Read on the main thread while the press is in its document.
    unsafe { press.superview() }.and_then(|parent| parent.downcast::<NSTextView>().ok())
}

pub(super) fn focus_press(press: &NSView) {
    let Some(view) = document_of(press) else {
        return;
    };
    let frame = press.frame();
    let center = NSPoint::new(
        frame.origin.x + frame.size.width / 2.,
        frame.origin.y + frame.size.height / 2.,
    );
    focus(&view, char_at(&view, center));
}

pub(super) fn blur_press(press: &NSView) {
    if let Some(view) = document_of(press) {
        focus(&view, None);
    }
}

pub(super) fn copied(view: &NSTextView) -> Option<String> {
    let key = address(view);
    let reveals = STATES.with_borrow(|states| {
        states
            .iter()
            .find(|s| s.view == key)
            .map(|s| s.reveals.clone())
    })?;
    let selection = view.selectedRange();
    crate::copied_without_reveals(
        &view.string().to_string(),
        selection.location..selection.location + selection.length,
        &reveals,
    )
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
    let icons = STATES.with_borrow(|states| {
        states
            .iter()
            .find(|s| s.view == address(view))
            .map(|s| s.icons.clone())
    });
    if let Some(icons) = icons {
        let shown = active.and_then(|i| reveals.get(i)).map(|r| &r.shown);
        for icon in icons.iter() {
            let range = &icon.range;
            if range.end <= from || range.is_empty() || range.end > length {
                continue;
            }
            let visible =
                shown.is_some_and(|line| line.start <= range.start && range.end <= line.end);
            icon.show(visible);
            if visible {
                // SAFETY: The icon replaces a valid UTF-16 range with a clear foreground color.
                unsafe {
                    layout.addTemporaryAttribute_value_forCharacterRange(
                        key,
                        &clear,
                        NSRange::new(range.start, range.len()),
                    );
                }
            }
        }
    }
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
    fn the_pointer_wins_and_keyboard_focus_reveals_its_turn_otherwise() {
        let both = reveals(&[(7, 16), (25, 30)]);
        assert_eq!(active_reveal(&both, None, None), None);
        assert_eq!(active_reveal(&both, None, Some(26)), Some(1));
        assert_eq!(active_reveal(&both, Some(3), Some(26)), Some(0));
        assert_eq!(active_reveal(&both, Some(40), Some(3)), Some(0));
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
    fn an_icon_whose_first_paint_is_already_hovered_shows_its_image_and_hint() {
        use objc2_app_kit::{NSAccessibility, NSButton};
        use objc2_foundation::{MainThreadMarker, NSString};
        const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24"/></svg>"#;

        // SAFETY: This test creates, uses and drops one unmounted button on one thread.
        let press = NSButton::new(unsafe { MainThreadMarker::new_unchecked() });
        press.setAccessibilityLabel(Some(&NSString::from_str("Copy response")));
        let icon = Icon::new(&press, 0..4, SVG, 14).expect("icon");
        icon.show(true);
        assert!(
            press.image().is_some_and(|image| image == icon.image),
            "the hovered icon is not drawn"
        );
        assert_eq!(press.toolTip().unwrap().to_string(), "Copy response");
        icon.show(false);
        assert!(press.image().is_none() && press.toolTip().is_none());
        icon.show(true);
        assert!(press.image().is_some() && press.toolTip().is_some());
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
