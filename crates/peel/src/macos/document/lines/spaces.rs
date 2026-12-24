use super::*;
use crate::macos::document::flow;
use objc2_app_kit::{NSParagraphStyle, NSParagraphStyleAttributeName};

mod width;

const SPACE: u16 = 0x20;

pub(super) fn overflow(layout: &NSLayoutManager, index: usize, end_glyph: usize) -> bool {
    width_and_room(layout, index, end_glyph).is_some_and(|(width, room)| width > room)
}

fn width_and_room(layout: &NSLayoutManager, index: usize, end_glyph: usize) -> Option<(f64, f64)> {
    // SAFETY: The storage belongs to this layout manager and is not being edited during layout.
    let storage = unsafe { layout.textStorage() }?;
    let text = storage.string();
    let last = index.checked_sub(1).filter(|_| index <= text.length())?;
    if text.characterAtIndex(last) != SPACE {
        return None;
    }
    let paragraph = text.paragraphRangeForRange(NSRange::new(last, 0)).location;
    let start = line_start(layout, paragraph, index, end_glyph);
    let words = text
        .substringWithRange(NSRange::new(start, index - start))
        .to_string();
    if words.contains('\u{fffc}') || !words.trim_matches(' ').contains(' ') {
        return None;
    }
    let container = layout.textContainers().firstObject()?;
    let reserved = flow::width_beside_wrapped_line(&container, start)?;
    // SAFETY: The index lies inside the storage. No effective range is requested.
    let style = unsafe {
        storage.attribute_atIndex_effectiveRange(
            NSParagraphStyleAttributeName,
            paragraph,
            std::ptr::null_mut(),
        )
    }
    .and_then(|style| style.downcast::<NSParagraphStyle>().ok());
    let (first, head, tail) = style.map_or((0., 0., 0.), |style| {
        (
            style.firstLineHeadIndent(),
            style.headIndent(),
            style.tailIndent(),
        )
    });
    let item_text = words
        .rfind('\t')
        .map(|at| words[..=at].encode_utf16().count());
    let (from, head) = match item_text {
        Some(units) if start == paragraph && head > first => (start + units, head),
        Some(_) => return None,
        None if start == paragraph => (start, first),
        None => (start, head),
    };
    let measured = &words[words.rfind('\t').map_or(0, |at| at + 1)..];
    let edge = if tail > 0. {
        tail
    } else {
        container.size().width - 2. * container.lineFragmentPadding() + tail
    };
    let range = NSRange::new(from, index.checked_sub(from)?);
    let width = width::of(&storage, range, measured);
    Some((width, edge - head - reserved))
}

fn line_start(layout: &NSLayoutManager, paragraph: usize, index: usize, end_glyph: usize) -> usize {
    let mut start = paragraph;
    if end_glyph > 0 && layout.isValidGlyphIndex(end_glyph) {
        let next = layout.characterIndexForGlyphAtIndex(end_glyph);
        if next > paragraph && next < index && placed_line_end(layout, next - 1) == Some(next) {
            start = next;
        }
    }
    while let Some(next) =
        placed_line_end(layout, start).filter(|next| *next > start && *next < index)
    {
        start = next;
    }
    start
}

fn placed_line_end(layout: &NSLayoutManager, index: usize) -> Option<usize> {
    let glyph = layout.glyphIndexForCharacterAtIndex(index);
    let mut glyphs = NSRange::new(0, 0);
    // SAFETY: The glyph belongs to the text being laid out, and the range outlives the call.
    let rect = unsafe {
        layout.lineFragmentRectForGlyphAtIndex_effectiveRange_withoutAdditionalLayout(
            glyph,
            &mut glyphs,
            true,
        )
    };
    if rect.size.width == 0. || glyphs.length == 0 {
        return None;
    }
    // SAFETY: The range came from this manager. No glyph range is requested.
    let line = unsafe {
        layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
    };
    Some(line.location + line.length)
}

#[cfg(test)]
mod tests;
