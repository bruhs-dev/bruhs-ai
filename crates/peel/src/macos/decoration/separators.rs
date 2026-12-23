use super::{color, hex, intersects, Geometry};
use crate::{Paragraph, Rgb, Separator};
use objc2_app_kit::{NSBezierPath, NSTextStorage};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};

const KEY: &str = "PeelSeparator";

fn encode(layout: &Paragraph) -> Option<String> {
    let line = layout.separator?;
    Some(format!(
        "{},{},{},{}",
        hex(line.color),
        line.inset,
        line.end_inset,
        line.offset
    ))
}

fn decode(value: &str) -> Option<Separator> {
    let mut parts = value.split(',');
    let [_, r, g, b] = parts.next()?.parse::<u32>().ok()?.to_be_bytes();
    Some(Separator {
        color: Rgb(r, g, b),
        inset: parts.next()?.parse().ok()?,
        end_inset: parts.next()?.parse().ok()?,
        offset: parts.next()?.parse().ok()?,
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

pub(super) fn draw(geometry: &Geometry<'_>, within: NSRange, dirty: NSRect) {
    let name = NSString::from_str(KEY);
    let end = within.location + within.length;
    let mut at = within.location;
    while at < end {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let value = unsafe {
            geometry
                .storage
                .attribute_atIndex_longestEffectiveRange_inRange(&name, at, &mut range, within)
        };
        if let Some(line) = value
            .and_then(|v| v.downcast::<NSString>().ok())
            .and_then(|v| decode(&v.to_string()))
        {
            let rect = rect(geometry, range.location, line);
            if rect.size.width > 0. && intersects(rect, dirty) {
                color(line.color).setFill();
                NSBezierPath::fillRect(rect);
            }
        }
        at = (range.location + range.length).max(at + 1);
    }
}

fn rect(geometry: &Geometry<'_>, at: usize, line: Separator) -> NSRect {
    let glyph = geometry.layout.glyphIndexForCharacterAtIndex(at);
    // SAFETY: The character is inside the laid-out storage. No range is requested.
    let first = unsafe {
        geometry
            .layout
            .lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
    };
    let padding = geometry.container.lineFragmentPadding();
    let left = padding + f64::from(line.inset);
    let right = geometry.container.size().width - padding - f64::from(line.end_inset);
    NSRect::new(
        NSPoint::new(
            geometry.origin.x + left,
            geometry.origin.y + first.origin.y + f64::from(line.offset),
        ),
        NSSize::new(right - left, 1.),
    )
}

#[cfg(test)]
mod tests;
