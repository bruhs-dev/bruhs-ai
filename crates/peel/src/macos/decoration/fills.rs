use super::{color, hex, intersects, Geometry};
use crate::{LineFill, Paragraph, Rgb};
use objc2_app_kit::{NSBezierPath, NSGraphicsContext, NSTextStorage};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};

const KEY: &str = "PeelLineFill";

fn encode(layout: &Paragraph) -> Option<String> {
    let fill = layout.fill?;
    Some(format!("{},{},{}", hex(fill.color), fill.above, fill.below))
}

fn decode(value: &str) -> Option<LineFill> {
    let mut parts = value.split(',');
    let [_, r, g, b] = parts.next()?.parse::<u32>().ok()?.to_be_bytes();
    Some(LineFill {
        color: Rgb(r, g, b),
        above: parts.next()?.parse().ok()?,
        below: parts.next()?.parse().ok()?,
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

pub(super) fn draw(
    geometry: &Geometry<'_>,
    within: NSRange,
    dirty: NSRect,
    (card, radius): (NSRect, f64),
) {
    let bands = bands(geometry, within, within_reach_of(geometry, dirty), card);
    if !bands.iter().any(|(rect, _)| intersects(*rect, dirty)) {
        return;
    }
    NSGraphicsContext::saveGraphicsState_class();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(card, radius, radius).addClip();
    for (rect, ink) in bands {
        if intersects(rect, dirty) {
            color(ink).setFill();
            NSBezierPath::fillRect(rect);
        }
    }
    NSGraphicsContext::restoreGraphicsState_class();
}

fn within_reach_of(geometry: &Geometry<'_>, dirty: NSRect) -> NSRange {
    let reach = f64::from(u8::MAX);
    let around = NSRect::new(
        NSPoint::new(
            dirty.origin.x - geometry.origin.x,
            dirty.origin.y - geometry.origin.y - reach,
        ),
        NSSize::new(dirty.size.width, dirty.size.height + 2. * reach),
    );
    let glyphs = geometry
        .layout
        .glyphRangeForBoundingRect_inTextContainer(around, geometry.container);
    // SAFETY: A null actual-range pointer is allowed for this glyph range.
    unsafe {
        geometry
            .layout
            .characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
    }
}

fn bands(
    geometry: &Geometry<'_>,
    within: NSRange,
    near: NSRange,
    card: NSRect,
) -> Vec<(NSRect, Rgb)> {
    let name = NSString::from_str(KEY);
    let text = geometry.storage.string();
    let end = (within.location + within.length).min(near.location + near.length);
    let mut at = within.location.max(near.location);
    let mut found: Vec<(NSRect, Rgb)> = Vec::new();
    while at < end {
        let line = text.paragraphRangeForRange(NSRange::new(at, 0));
        // SAFETY: The index lies inside the storage. No effective range is requested.
        let value = unsafe {
            geometry
                .storage
                .attribute_atIndex_effectiveRange(&name, at, std::ptr::null_mut())
        };
        if let Some(fill) = value
            .and_then(|v| v.downcast::<NSString>().ok())
            .and_then(|v| decode(&v.to_string()))
        {
            let rect = rect(geometry, line, fill, card);
            match found.last_mut() {
                Some((last, ink))
                    if *ink == fill.color && rect.origin.y <= last.origin.y + last.size.height =>
                {
                    last.size.height = rect.origin.y + rect.size.height - last.origin.y;
                }
                _ => found.push((rect, fill.color)),
            }
        }
        at = (line.location + line.length).max(at + 1);
    }
    found
}

fn rect(geometry: &Geometry<'_>, line: NSRange, fill: LineFill, card: NSRect) -> NSRect {
    let used = |at| {
        let glyph = geometry.layout.glyphIndexForCharacterAtIndex(at);
        // SAFETY: The character is inside the storage. No range is requested.
        unsafe {
            geometry
                .layout
                .lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
        }
    };
    let first = used(line.location);
    let last = used(line.location + line.length.saturating_sub(1));
    let top = geometry.origin.y + first.origin.y - f64::from(fill.above);
    let bottom = geometry.origin.y + last.origin.y + last.size.height + f64::from(fill.below);
    NSRect::new(
        NSPoint::new(card.origin.x, top),
        NSSize::new(card.size.width, bottom - top),
    )
}

#[cfg(test)]
mod tests;
