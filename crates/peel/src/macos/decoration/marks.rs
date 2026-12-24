use super::{advance, color, content, draw_icon, hex, icon_index, intersects, Geometry};
use crate::{Paragraph, Rgb};
use objc2_app_kit::{NSBezierPath, NSKernAttributeName, NSTextStorage, NSTextView};
use objc2_foundation::{NSInsetRect, NSNumber, NSPoint, NSRange, NSRect, NSSize, NSString};

const KEY: &str = "PeelRunMark";
const TAB: u16 = 0x09;
const CLEAR: f64 = 8.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    border: Rgb,
    radius: f64,
    height: f64,
    padding: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    icon: usize,
    size: u16,
    gap: f64,
    frame: Option<Frame>,
}

impl Mark {
    fn lead(&self) -> f64 {
        f64::from(self.size) + self.gap + self.frame.map_or(0., |frame| frame.padding)
    }
}

struct Placed {
    icon: NSRect,
    frame: Option<NSRect>,
}

fn encode(layout: &Paragraph) -> Option<String> {
    let mark = layout.mark?;
    let mut value = format!("{},{},{}", icon_index(mark.svg), mark.size, mark.gap);
    if let Some(frame) = mark.frame {
        value += &format!(
            ",{},{},{},{}",
            hex(frame.border),
            frame.radius,
            frame.height,
            frame.padding
        );
    }
    Some(value)
}

fn decode(value: &str) -> Option<Mark> {
    let parts: Vec<u32> = value
        .split(',')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let (&[icon, size, gap], frame) = parts.split_first_chunk()?;
    let frame = match *frame {
        [border, radius, height, padding] => {
            let [_, r, g, b] = border.to_be_bytes();
            Some(Frame {
                border: Rgb(r, g, b),
                radius: radius.into(),
                height: height.into(),
                padding: padding.into(),
            })
        }
        _ => None,
    };
    Some(Mark {
        icon: icon.try_into().ok()?,
        size: size.try_into().ok()?,
        gap: gap.into(),
        frame,
    })
}

pub(super) fn mark(storage: &NSTextStorage, range: NSRange, layout: &Paragraph) {
    let Some(value) = encode(layout) else { return };
    let continues = range.location.checked_sub(1).is_some_and(|before| {
        marks(storage, NSRange::new(before, 1))
            .first()
            .is_some_and(|(_, known)| Some(*known) == decode(&value))
    });
    // SAFETY: A private string attribute on a range just inserted in this storage.
    unsafe {
        storage.addAttribute_value_range(
            &NSString::from_str(KEY),
            &NSString::from_str(&value),
            range,
        );
    }
    if layout.mark.is_some_and(|mark| mark.frame.is_some()) {
        fill_last_point(storage, content(storage, range));
    }
    if let Some(mark) = decode(&value).filter(|_| !continues) {
        reserve(storage, range.location, mark.lead() + CLEAR);
    }
}

fn fill_last_point(storage: &NSTextStorage, text: NSRange) {
    if text.length == 0 {
        return;
    }
    let width = advance(storage, text);
    let last = storage
        .string()
        .rangeOfComposedCharacterSequenceAtIndex(text.location + text.length - 1);
    let rest = NSNumber::new_f64(width.ceil() - width);
    // SAFETY: The run's last character lies inside the same storage.
    unsafe { storage.addAttribute_value_range(NSKernAttributeName, &rest, last) };
}

fn reserve(storage: &NSTextStorage, at: usize, room: f64) {
    let text = storage.string();
    let before = |at: usize| {
        let last = at.checked_sub(1)?;
        (text.characterAtIndex(last) != u16::from(b'\n')).then_some(last)
    };
    let Some(mut last) = before(at) else { return };
    if text.characterAtIndex(last) == TAB {
        let Some(earlier) = before(last) else { return };
        last = earlier;
    }
    let last = text.rangeOfComposedCharacterSequenceAtIndex(last);
    // SAFETY: The preceding character lies inside the same storage.
    unsafe {
        storage.addAttribute_value_range(NSKernAttributeName, &NSNumber::new_f64(room), last);
    }
}

fn marks(storage: &NSTextStorage, within: NSRange) -> Vec<(NSRange, Mark)> {
    let name = NSString::from_str(KEY);
    let end = within.location + within.length;
    let mut at = within.location;
    let mut found = Vec::new();
    while at < end {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let value = unsafe {
            storage.attribute_atIndex_longestEffectiveRange_inRange(&name, at, &mut range, within)
        };
        if let Some(mark) = value
            .and_then(|v| v.downcast::<NSString>().ok())
            .and_then(|v| decode(&v.to_string()))
        {
            found.push((range, mark));
        }
        at = (range.location + range.length).max(at + 1);
    }
    found
}

fn place(geometry: &Geometry<'_>, range: NSRange, mark: Mark) -> Option<Placed> {
    let range = content(geometry.storage, range);
    if range.length == 0 {
        return None;
    }
    // SAFETY: A null actual-range pointer is allowed; the range is in bounds.
    let glyphs = unsafe {
        geometry
            .layout
            .glyphRangeForCharacterRange_actualCharacterRange(range, std::ptr::null_mut())
    };
    let mut line = NSRange::new(0, 0);
    // SAFETY: The glyph is laid out and the out range outlives the call.
    let (fragment, used) = unsafe {
        (
            geometry
                .layout
                .lineFragmentRectForGlyphAtIndex_effectiveRange(glyphs.location, &mut line),
            geometry
                .layout
                .lineFragmentUsedRectForGlyphAtIndex_effectiveRange(
                    glyphs.location,
                    std::ptr::null_mut(),
                ),
        )
    };
    let end = (glyphs.location + glyphs.length).min(line.location + line.length);
    let text = geometry.layout.boundingRectForGlyphRange_inTextContainer(
        NSRange::new(glyphs.location, end.checked_sub(glyphs.location)?),
        geometry.container,
    );
    let left = geometry.origin.x + text.origin.x;
    let size = f64::from(mark.size);
    let centered =
        |middle: f64, height: f64| geometry.origin.y + ((middle - height * 0.5) * 2.).floor() * 0.5;
    let middle = used.origin.y + used.size.height * 0.5;
    let icon_middle = if mark.frame.is_some() {
        middle
    } else {
        geometry.cap_middle_at(range.location, fragment)?
    };
    let icon = NSRect::new(
        NSPoint::new(left - mark.gap - size, centered(icon_middle, size)),
        NSSize::new(size, size),
    );
    let frame = mark.frame.map(|frame| {
        NSRect::new(
            NSPoint::new(
                icon.origin.x - frame.padding,
                centered(middle, frame.height),
            ),
            NSSize::new(mark.lead() + text.size.width + frame.padding, frame.height),
        )
    });
    Some(Placed { icon, frame })
}

pub(super) fn draw(geometry: &Geometry<'_>, visible: NSRange, dirty: NSRect) {
    let lines = geometry.storage.string().paragraphRangeForRange(visible);
    for (range, mark) in marks(geometry.storage, lines) {
        let Some(placed) = place(geometry, range, mark) else {
            continue;
        };
        if intersects(placed.icon, dirty) {
            draw_icon(mark.icon, mark.size, placed.icon);
        }
        let (Some(rect), Some(frame)) = (placed.frame, mark.frame) else {
            continue;
        };
        if intersects(rect, dirty) {
            stroke(rect, frame.radius, frame.border);
        }
    }
}

pub(super) fn stroke(rect: NSRect, radius: f64, ink: Rgb) {
    let radius = (radius - 0.5).max(0.);
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        NSInsetRect(rect, 0.5, 0.5),
        radius,
        radius,
    );
    path.setLineWidth(1.);
    color(ink).setStroke();
    path.stroke();
}

pub(in crate::macos) fn reach(view: &NSTextView, at: usize) -> Option<NSRect> {
    // SAFETY: The attached view owns the layout manager, container and storage on this thread.
    let (layout, container, storage) = unsafe {
        (
            view.layoutManager()?,
            view.textContainer()?,
            view.textStorage()?,
        )
    };
    let within = storage.string().paragraphRangeForRange(NSRange::new(at, 0));
    let (range, mark) = marks(&storage, within)
        .into_iter()
        .find(|(range, _)| range.location == at)?;
    let geometry = Geometry {
        storage: &storage,
        layout: &layout,
        container: &container,
        origin: view.textContainerOrigin(),
    };
    let placed = place(&geometry, range, mark)?;
    Some(placed.frame.unwrap_or(placed.icon))
}

#[cfg(test)]
pub(super) mod tests;
