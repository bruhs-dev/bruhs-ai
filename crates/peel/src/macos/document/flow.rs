use super::super::scrollbar::Track;
use super::*;
use crate::{ScrollbarStyle, Snippet};
use objc2::DefinedClass;
use objc2_app_kit::{NSBezierPath, NSEvent, NSLayoutManager, NSTextContainer, NSWritingDirection};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Choice {
    wrap: bool,
    x: f64,
}

#[derive(Default)]
struct Lines {
    text: Option<TextSnapshot>,
    choices: BTreeMap<usize, Choice>,
}

impl Lines {
    fn choice(&self, block: &Snippet) -> Choice {
        self.choices
            .get(&block.utf16.start)
            .copied()
            .unwrap_or(Choice {
                wrap: block.wrap,
                x: 0.,
            })
    }

    fn update(&mut self, next: &TextSnapshot) {
        if !self.choices.is_empty() {
            let old = std::mem::take(&mut self.choices);
            if let Some(prev) = self.text.as_ref().filter(|prev| next.same_document(prev)) {
                for (start, choice) in old {
                    let Some(old) = prev.snippet_at(start) else {
                        continue;
                    };
                    if let Some(range) = next.remap_utf16(prev, old.utf16) {
                        if next
                            .snippet_at(range.start)
                            .is_some_and(|s| s.utf16.start == range.start && s.label == old.label)
                        {
                            self.choices.insert(range.start, choice);
                        }
                    }
                }
            }
        }
        self.text = next.has_snippets().then(|| next.clone());
    }
}

define_class!(
    // SAFETY: This container is installed only on a main-thread document view with foreground layout.
    #[unsafe(super=NSTextContainer)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelSnippetColumns"]
    #[ivars=RefCell<Lines>]
    struct Columns;
    impl Columns {
        #[unsafe(method(isSimpleRectangularTextContainer))]
        fn simple(&self) -> bool { false }

        #[unsafe(method(lineFragmentRectForProposedRect:atIndex:writingDirection:remainingRect:))]
        fn fragment(
            &self,
            proposed: NSRect,
            index: usize,
            direction: NSWritingDirection,
            remaining: *mut NSRect,
        ) -> NSRect {
            // SAFETY: AppKit passes a writable remaining rectangle or null. Forward all four arguments unchanged.
            let mut rect: NSRect = unsafe {
                msg_send![super(self),
                    lineFragmentRectForProposedRect: proposed,
                    atIndex: index,
                    writingDirection: direction,
                    remainingRect: remaining
                ]
            };
            let lines = self.ivars().borrow();
            if let Some(block) = lines.text.as_ref().and_then(|text| text.snippet_at(index)) {
                let choice = lines.choice(&block);
                if !choice.wrap && rect.size.width > 0. {
                    rect.origin.x -= choice.x;
                    rect.size.width = 10_000_000.;
                } else if index == block.utf16.start && rect.size.width > 0. {
                    // SAFETY: The manager and its storage own this container during layout.
                    let controls = unsafe { self.layoutManager() }
                        .map_or(0., |layout| beside(&layout, &block));
                    rect.size.width = (rect.size.width - controls).max(1.);
                }
            }
            rect
        }
    }
);

fn columns(view: &NSTextView) -> Option<Retained<Columns>> {
    // SAFETY: The document owns the text system for the duration of this call.
    unsafe { view.textContainer() }?.downcast().ok()
}

pub(super) fn container(
    mtm: objc2::MainThreadMarker,
    size: NSSize,
    text: &TextSnapshot,
) -> Retained<NSTextContainer> {
    let mut lines = Lines::default();
    lines.update(text);
    let object = Columns::alloc(mtm).set_ivars(RefCell::new(lines));
    // SAFETY: The NSTextContainer designated initializer receives a finite size.
    let container: Retained<Columns> = unsafe { msg_send![super(object), initWithSize: size] };
    Retained::into_super(container)
}

#[cfg(test)]
pub(super) fn replace(container: &NSTextContainer, text: &TextSnapshot) {
    let columns = container.downcast_ref::<Columns>().expect("code columns");
    columns.ivars().borrow_mut().update(text);
}

pub(super) fn sync(view: &NSTextView, next: &TextSnapshot) {
    if let Some(columns) = columns(view) {
        columns.ivars().borrow_mut().update(next);
    } else if next.has_snippets() {
        // SAFETY: The view owns its container and the replacement starts with the same geometry.
        let Some(previous) = (unsafe { view.textContainer() }) else {
            return;
        };
        let container = container(view.mtm(), previous.size(), next);
        container.setWidthTracksTextView(previous.widthTracksTextView());
        container.setHeightTracksTextView(previous.heightTracksTextView());
        container.setLineFragmentPadding(previous.lineFragmentPadding());
        view.replaceTextContainer(&container);
    }
}

pub(super) fn width_beside_wrapped_line(container: &NSTextContainer, index: usize) -> Option<f64> {
    let Some(columns) = container.downcast_ref::<Columns>() else {
        return Some(0.);
    };
    let lines = columns.ivars().borrow();
    let Some(block) = lines.text.as_ref().and_then(|text| text.snippet_at(index)) else {
        return Some(0.);
    };
    lines.choice(&block).wrap.then(|| {
        if index == block.utf16.start {
            // SAFETY: The manager and its storage own this container during layout.
            unsafe { columns.layoutManager() }.map_or(0., |layout| beside(&layout, &block))
        } else {
            0.
        }
    })
}

pub(super) fn wrapped(view: &NSTextView, block: &Snippet) -> bool {
    columns(view).is_none_or(|c| c.ivars().borrow().choice(block).wrap)
}

fn reflow(view: &NSTextView, container: &Columns, block: &Snippet, choice: Choice) {
    // SAFETY: The existing manager owns the displayed container.
    let Some(layout) = (unsafe { view.layoutManager() }) else {
        return;
    };
    let range = NSRange::new(block.utf16.start, block.utf16.len());
    let y = line(&layout, block.utf16.start).origin.y;
    let toggled = container.ivars().borrow().choice(block).wrap != choice.wrap;
    let bottom = || {
        let last = line(&layout, block.utf16.end - 1);
        last.origin.y + last.size.height + view.textContainerOrigin().y
    };
    let before = toggled.then(bottom);
    let origin = view.visibleRect().origin;
    container
        .ivars()
        .borrow_mut()
        .choices
        .insert(range.location, choice);
    // SAFETY: The range belongs to the current snapshot and no expanded range is requested.
    unsafe {
        layout.invalidateLayoutForCharacterRange_actualCharacterRange(range, std::ptr::null_mut())
    };
    layout.ensureLayoutForCharacterRange(range);
    if let Some(before) = before {
        let shift = bottom() - before;
        if shift.abs() > 0.5 {
            for child in view.subviews() {
                let mut at = child.frame().origin;
                if at.y >= before {
                    at.y += shift;
                    child.setFrameOrigin(at);
                }
            }
        }
    }
    let dy = line(&layout, range.location).origin.y - y;
    view.scrollPoint(NSPoint::new(origin.x, (origin.y + dy).max(0.)));
    view.setNeedsDisplay(true);
}

pub(super) fn line(layout: &NSLayoutManager, index: usize) -> NSRect {
    let glyph = layout.glyphIndexForCharacterAtIndex(index);
    // SAFETY: The caller supplies a character in the displayed document. No effective range is requested.
    unsafe { layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut()) }
}

pub(super) fn toggle(view: &NSTextView, block: &Snippet) {
    let Some(container) = columns(view) else {
        return;
    };
    let wrap = {
        let lines = container.ivars().borrow();
        if !lines
            .text
            .as_ref()
            .is_some_and(|text| text.snippet_at(block.utf16.start).as_ref() == Some(block))
        {
            return;
        }
        !lines.choice(block).wrap
    };
    reflow(view, &container, block, Choice { wrap, x: 0. });
    snippets::place(view);
}

fn beside(layout: &NSLayoutManager, block: &Snippet) -> f64 {
    // SAFETY: The manager's storage is read synchronously on the thread that lays it out.
    unsafe { layout.textStorage() }.map_or(0., |storage| snippets::reserved(&storage, block))
}

pub(super) fn extent(layout: &NSLayoutManager, block: &Snippet) -> f64 {
    let mut controls = beside(layout, block);
    let mut at = layout.glyphIndexForCharacterAtIndex(block.utf16.start);
    let last = layout.glyphIndexForCharacterAtIndex(block.utf16.end - 1);
    let padding = layout
        .textContainers()
        .firstObject()
        .map_or(0., |container| container.lineFragmentPadding());
    let mut right = 0f64;
    while at <= last {
        let mut range = NSRange::new(0, 0);
        // SAFETY: Both endpoints are in the current snippet. The out parameter lives through this call.
        let used =
            unsafe { layout.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(at, &mut range) };
        right = right.max(used.origin.x + used.size.width - padding + controls);
        controls = 0.;
        let next = range.location + range.length;
        if next <= at {
            break;
        }
        at = next;
    }
    right
}

pub(super) fn wheel(view: &NSTextView, event: &NSEvent) -> bool {
    let dx = event.scrollingDeltaX();
    if dx.abs() <= event.scrollingDeltaY().abs() {
        return false;
    }
    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    scroll(
        view,
        point,
        -dx * if event.hasPreciseScrollingDeltas() {
            1.
        } else {
            16.
        },
    )
}

pub(super) fn scroll(view: &NSTextView, point: NSPoint, delta: f64) -> bool {
    let Some(container) = columns(view) else {
        return false;
    };
    let index = view.characterIndexForInsertionAtPoint(point);
    let (block, mut choice) = {
        let lines = container.ivars().borrow();
        let Some(text) = lines.text.as_ref() else {
            return false;
        };
        let Some(block) = text
            .snippet_at(index)
            .or_else(|| text.snippet_at(index.saturating_sub(1)))
        else {
            return false;
        };
        (block.clone(), lines.choice(&block))
    };
    if choice.wrap {
        return false;
    }
    // SAFETY: The document owns the manager throughout layout.
    let Some(layout) = (unsafe { view.layoutManager() }) else {
        return false;
    };
    let right =
        container.size().width - container.lineFragmentPadding() - f64::from(block.end_inset);
    let max = (extent(&layout, &block) + choice.x - right).max(0.);
    if max == 0. && choice.x == 0. {
        return false;
    }
    let next = (choice.x + delta).clamp(0., max);
    if choice.x != next {
        choice.x = next;
        reflow(view, &container, &block, choice);
        snippets::place(view);
    }
    true
}

pub(super) fn margins(view: &NSTextView, rect: NSRect) -> Option<Retained<NSBezierPath>> {
    let container = columns(view)?;
    let lines = container.ivars().borrow();
    let text = lines.text.as_ref()?;
    // SAFETY: The manager belongs to this view and is used only while drawing it.
    let layout = unsafe { view.layoutManager() }?;
    let origin = view.textContainerOrigin();
    let local = NSRect::new(
        NSPoint::new(rect.origin.x - origin.x, rect.origin.y - origin.y),
        rect.size,
    );
    let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(local, &container);
    if glyphs.length == 0 {
        return None;
    }
    // SAFETY: The range is supplied by this manager and no actual glyph range is requested.
    let chars = unsafe {
        layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
    };
    let first = chars.location;
    let end = first.saturating_add(chars.length);
    let mut masks = None;
    let mut add = |_: usize, block: Snippet| {
        if lines.choice(&block).wrap {
            return;
        }
        let top = line(&layout, first.max(block.utf16.start)).origin.y + origin.y;
        let bottom = line(&layout, end.min(block.utf16.end) - 1);
        let height = bottom.origin.y + bottom.size.height + origin.y - top;
        let left = origin.x + container.lineFragmentPadding() + f64::from(block.inset);
        let right = origin.x + container.size().width
            - container.lineFragmentPadding()
            - f64::from(block.end_inset);
        let path = masks.get_or_insert_with(NSBezierPath::bezierPath);
        path.appendBezierPathWithRect(NSRect::new(
            NSPoint::new(0., top),
            NSSize::new(left, height),
        ));
        path.appendBezierPathWithRect(NSRect::new(
            NSPoint::new(right, top),
            NSSize::new(view.bounds().size.width - right, height),
        ));
        if first <= block.utf16.start {
            let controls = beside(&layout, &block);
            let row = line(&layout, block.utf16.start);
            path.appendBezierPathWithRect(NSRect::new(
                NSPoint::new(right - controls, row.origin.y + origin.y),
                NSSize::new(controls, row.size.height),
            ));
        }
    };
    if let Some(block) = text
        .snippet_at(first)
        .filter(|block| block.utf16.start < first)
    {
        add(0, block)
    }
    text.visit_snippets(first..end, add);
    masks
}

pub(super) fn uses_columns(view: &NSTextView) -> bool {
    columns(view).is_some()
}

struct Bar {
    track: Retained<Track>,
    right: f64,
    visible: bool,
}
impl Drop for Bar {
    fn drop(&mut self) {
        self.track.removeFromSuperview();
    }
}

pub(super) struct Bars {
    style: Option<ScrollbarStyle>,
    current: BTreeMap<usize, Bar>,
}

impl Bars {
    pub(super) fn new(style: Option<ScrollbarStyle>) -> Self {
        Self {
            style,
            current: BTreeMap::new(),
        }
    }

    pub(super) fn update_style(&mut self, style: Option<ScrollbarStyle>) {
        if self.style != style {
            self.current.clear();
            self.style = style;
        }
    }

    pub(super) fn reset(&mut self) {
        for bar in self.current.values_mut() {
            bar.right = 0.;
        }
    }

    pub(super) fn place(&mut self, view: &NSTextView, text: &TextSnapshot, visible: NSRange) {
        let Some(style) = self.style else { return };
        let Some(container) = columns(view) else {
            return;
        };
        // SAFETY: The view retains this manager while the document is attached.
        let Some(layout) = (unsafe { view.layoutManager() }) else {
            return;
        };
        let origin = view.textContainerOrigin();
        let lines = container.ivars().borrow();
        for bar in self.current.values_mut() {
            bar.visible = false
        }
        let end = visible.location.saturating_add(visible.length);
        let mut place = |_: usize, block: Snippet| {
            let choice = lines.choice(&block);
            if choice.wrap || block.utf16.end > end {
                return;
            }
            let at = block.utf16.start;
            let padding = container.lineFragmentPadding();
            let left = padding + f64::from(block.inset);
            let right = container.size().width - padding - f64::from(block.end_inset);
            let mut width = self.current.get(&at).map_or(0., |b| b.right);
            if width == 0. {
                width = extent(&layout, &block) + choice.x;
            }
            if width <= right + 0.5 || left >= right {
                return;
            }
            let bottom = line(&layout, block.utf16.end - 1);
            let y = origin.y + bottom.origin.y + bottom.size.height;
            let bar = self.current.entry(at).or_insert_with(|| Bar {
                track: Track::inline(view, style, at, seek),
                right: width,
                visible: true,
            });
            bar.visible = true;
            bar.right = width;
            let rect = NSRect::new(
                NSPoint::new(origin.x + left, y - 1.),
                NSSize::new(right - left, 12.),
            );
            bar.track.position_inline(rect, width - right, choice.x);
        };
        if let Some(block) = text
            .snippet_at(visible.location)
            .filter(|b| b.utf16.start < visible.location)
        {
            place(0, block)
        }
        text.visit_snippets(visible.location..end, place);
        self.current.retain(|_, bar| bar.visible);
    }
}

fn seek(view: &NSTextView, start: usize, x: f64) {
    let Some(container) = columns(view) else {
        return;
    };
    let Some(block) = container
        .ivars()
        .borrow()
        .text
        .as_ref()
        .and_then(|text| text.snippet_at(start))
    else {
        return;
    };
    if block.utf16.start == start && !container.ivars().borrow().choice(&block).wrap {
        reflow(view, &container, &block, Choice { wrap: false, x });
        snippets::place(view);
    }
}

pub(super) fn reveal(view: &NSTextView, range: NSRange) {
    let Some(container) = columns(view) else {
        return;
    };
    let block = container
        .ivars()
        .borrow()
        .text
        .as_ref()
        .and_then(|text| text.snippet_at(range.location));
    let Some(block) = block else { return };
    let choice = container.ivars().borrow().choice(&block);
    if choice.wrap {
        return;
    }
    // SAFETY: The selected character belongs to a currently displayed block.
    let Some(layout) = (unsafe { view.layoutManager() }) else {
        return;
    };
    let left = container.lineFragmentPadding() + f64::from(block.inset);
    let mut right =
        container.size().width - container.lineFragmentPadding() - f64::from(block.end_inset);
    let limit = (extent(&layout, &block) + choice.x - right).max(0.);
    if line(&layout, range.location).origin.y == line(&layout, block.utf16.start).origin.y {
        right -= beside(&layout, &block);
    }
    let start = layout.glyphIndexForCharacterAtIndex(range.location);
    let pos = layout.locationForGlyphAtIndex(start).x - choice.x;
    let last = (range.location + range.length.saturating_sub(1)).min(block.utf16.end - 1);
    let end = layout
        .locationForGlyphAtIndex(layout.glyphIndexForCharacterAtIndex(last))
        .x
        - choice.x
        + f64::from(block.style.size);
    if pos < left || end > right {
        seek(
            view,
            block.utf16.start,
            (choice.x + pos - left - 24.).clamp(0., limit),
        );
    }
}

pub(super) fn fit(view: &NSTextView) {
    let Some(container) = columns(view) else {
        return;
    };
    // SAFETY: This is the attached manager after AppKit has laid out the resized view.
    let Some(layout) = (unsafe { view.layoutManager() }) else {
        return;
    };
    let pending = {
        let lines = container.ivars().borrow();
        let Some(text) = lines.text.as_ref() else {
            return;
        };
        lines
            .choices
            .iter()
            .filter(|(_, c)| c.x > 0.)
            .filter_map(|(&start, c)| {
                let block = text.snippet_at(start)?;
                let right = container.size().width
                    - container.lineFragmentPadding()
                    - f64::from(block.end_inset);
                let overflow = extent(&layout, &block) - right;
                (overflow < -0.5).then_some((start, (c.x + overflow).max(0.)))
            })
            .collect::<Vec<_>>()
    };
    for (start, x) in pending {
        seek(view, start, x);
    }
}
