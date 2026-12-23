use super::{color, hex, intersects, Geometry};
use crate::{Guide, Paragraph, Rgb};
use objc2_app_kit::{NSBezierPath, NSTextStorage};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};

const KEY: &str = "PeelGuide";

fn encode(layout: &Paragraph) -> Option<String> {
    let mut value = String::new();
    for guide in layout.guides.iter().flatten() {
        if !value.is_empty() {
            value.push(';');
        }
        value.push_str(&format!(
            "{},{},{},{}",
            hex(guide.color),
            guide.inset,
            guide.above,
            guide.below
        ));
    }
    (!value.is_empty()).then_some(value)
}

fn decode(value: &str) -> impl Iterator<Item = Guide> + '_ {
    value.split(';').filter_map(|guide| {
        let mut parts = guide.split(',');
        let [_, r, g, b] = parts.next()?.parse::<u32>().ok()?.to_be_bytes();
        let mut number = || parts.next()?.parse::<u16>().ok();
        Some(Guide {
            color: Rgb(r, g, b),
            inset: number()?,
            above: number()?,
            below: number()?,
        })
    })
}

pub(super) fn mark(storage: &NSTextStorage, range: NSRange, layout: &Paragraph) {
    let Some(value) = encode(layout) else { return };
    // SAFETY: A private string attribute on a range just inserted in this storage.
    unsafe {
        storage.addAttribute_value_range(
            &NSString::from_str(KEY),
            &NSString::from_str(&value),
            range,
        );
    }
}

pub(super) fn draw(geometry: &Geometry<'_>, visible: NSRange, dirty: NSRect) {
    let name = NSString::from_str(KEY);
    let end = (visible.location + visible.length).min(geometry.storage.length());
    let mut at = visible.location;
    while at < end {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let value = unsafe {
            geometry
                .storage
                .attribute_atIndex_effectiveRange(&name, at, &mut range)
        };
        let next = (range.location + range.length).max(at + 1);
        if let Some(value) = value.and_then(|v| v.downcast::<NSString>().ok()) {
            let shown = NSRange::new(at, next.min(end) - at);
            for guide in decode(&value.to_string()) {
                if let Some(rect) = rect(geometry, shown, guide) {
                    if intersects(rect, dirty) {
                        color(guide.color).setFill();
                        NSBezierPath::fillRect(rect);
                    }
                }
            }
        }
        at = next;
    }
}

fn rect(geometry: &Geometry<'_>, chars: NSRange, guide: Guide) -> Option<NSRect> {
    let glyph = |at| geometry.layout.glyphIndexForCharacterAtIndex(at);
    let used = |at| {
        // SAFETY: Both characters are in the visible, laid-out text. No range is requested.
        unsafe {
            geometry
                .layout
                .lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph(at), std::ptr::null_mut())
        }
    };
    let first = used(chars.location);
    let last = used(chars.location + chars.length.checked_sub(1)?);
    let top = first.origin.y - f64::from(guide.above);
    let bottom = last.origin.y + last.size.height + f64::from(guide.below);
    let left = geometry.container.lineFragmentPadding() + f64::from(guide.inset);
    Some(NSRect::new(
        NSPoint::new(geometry.origin.x + left, geometry.origin.y + top),
        NSSize::new(1., bottom - top),
    ))
}

#[cfg(test)]
mod tests;
