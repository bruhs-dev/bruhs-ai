use super::*;
use objc2_app_kit::NSBezierPath;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::macos) struct Outline {
    key: usize,
    first: usize,
    last: usize,
    after: u16,
    kind: Kind,
    ink: Rgb,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Frame,
    Line,
    Passage,
}

thread_local! {
    static OUTLINES: RefCell<Vec<Outline>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn forget(view: &NSTextView) {
    let key = std::ptr::from_ref(view).addr();
    let _ = OUTLINES.try_with(|all| all.borrow_mut().retain(|item| item.key != key));
}

fn locate(
    key: usize,
    style: &ControlStyle,
    units: usize,
    matched: Option<std::ops::Range<usize>>,
) -> Option<Outline> {
    let block = |item: &crate::SearchOutline, kind: Kind| {
        (!item.range.is_empty() && item.range.end <= units).then(|| Outline {
            key,
            first: item.range.start,
            last: item.range.end - 1,
            after: item.after,
            ink: item.ink,
            kind,
        })
    };
    if let Some(frame) = style
        .search_outline
        .as_ref()
        .filter(|_| style.search_match.is_some())
        .and_then(|item| block(item, Kind::Frame))
    {
        return Some(frame);
    }
    let range = matched.filter(|range| !range.is_empty() && range.end <= units)?;
    if let Some(passage) = style
        .search_passage
        .as_ref()
        .filter(|item| item.range.start <= range.start && range.end <= item.range.end)
        .and_then(|item| block(item, Kind::Passage))
    {
        return Some(passage);
    }
    Some(Outline {
        key,
        first: range.start,
        last: range.end - 1,
        after: 0,
        ink: style.search_line?,
        kind: Kind::Line,
    })
}

pub(super) fn update(
    view: &NSTextView,
    style: Option<&ControlStyle>,
    units: usize,
    matched: Option<std::ops::Range<usize>>,
    gutter: Option<&Gutter>,
) -> bool {
    let key = std::ptr::from_ref(view).addr();
    let next = style.and_then(|style| locate(key, style, units, matched));
    let framed = next.is_some_and(|outline| outline.kind == Kind::Frame);
    let next = if let Some(gutter) = gutter {
        gutter.set_outline(next);
        None
    } else {
        next
    };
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
    framed
}

pub(super) fn current(view: &NSTextView) -> Option<Outline> {
    let key = std::ptr::from_ref(view).addr();
    OUTLINES.with_borrow(|all| all.iter().find(|item| item.key == key).copied())
}

pub(in crate::macos) fn draw(view: &NSTextView, item: Outline) {
    if item.last >= view.string().length() {
        return;
    }
    // SAFETY: The document is drawing its own attached text system on the main thread.
    let Some(layout) = (unsafe { view.layoutManager() }) else {
        return;
    };
    let first = flow::line(&layout, item.first);
    let last = flow::line(&layout, item.last);
    let y = view.textContainerOrigin().y;
    let top = (first.origin.y + y).floor().max(0.);
    let bottom = (last.origin.y + last.size.height + y + f64::from(item.after))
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
    let path = if item.kind == Kind::Line {
        NSBezierPath::bezierPathWithRect(frame)
    } else {
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, 4., 4.)
    };
    if item.kind == Kind::Passage {
        color(item.ink).colorWithAlphaComponent(0.08).setFill();
        path.fill();
        return;
    }
    color(item.ink).setStroke();
    path.setLineWidth(1.);
    path.stroke();
}

#[cfg(test)]
mod tests;
