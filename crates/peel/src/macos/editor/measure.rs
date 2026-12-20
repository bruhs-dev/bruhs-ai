use super::{style, TextStyle};
use objc2::AnyThread;
use objc2_app_kit::{NSFontAttributeName, NSLayoutManager, NSTextContainer, NSTextStorage};
use objc2_foundation::{NSRange, NSSize, NSString};
use std::cell::Cell;
use std::hash::{BuildHasher, RandomState};

#[derive(Clone, Copy, PartialEq)]
struct Key {
    font: crate::Font,
    size: u16,
    width: f64,
    limit: usize,
    digest: u64,
}

thread_local! {
    static HASH: RandomState = RandomState::new();
    static LAST: Cell<Option<(Key, usize)>> = const { Cell::new(None) };
}

impl TextStyle {
    pub(crate) fn appkit_lines(self, text: &str, width: f64, limit: usize) -> Option<usize> {
        if !width.is_finite() || width <= 0. {
            return None;
        }
        if text.is_empty() || limit <= 1 {
            return Some(limit.min(1));
        }
        let key = Key {
            font: self.font,
            size: self.size,
            width,
            limit,
            digest: HASH.with(|state| state.hash_one(text)),
        };
        if let Some((_, lines)) = LAST.get().filter(|(previous, _)| *previous == key) {
            return Some(lines);
        }
        let lines = objc2::rc::autoreleasepool(|_| measure(self, text, width, limit))?;
        LAST.set(Some((key, lines)));
        Some(lines)
    }
}

fn measure(style: TextStyle, text: &str, width: f64, limit: usize) -> Option<usize> {
    let storage = NSTextStorage::new();
    storage.replaceCharactersInRange_withString(NSRange::new(0, 0), &NSString::from_str(text));
    let range = NSRange::new(0, storage.length());
    // SAFETY: The font attribute takes an NSFont and the range spans the storage's UTF-16 text.
    unsafe { storage.addAttribute_value_range(NSFontAttributeName, &style::font(style), range) };
    let manager = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, 0.));
    container.setLineFragmentPadding(0.);
    container.setMaximumNumberOfLines(limit);
    manager.addTextContainer(&container);
    storage.addLayoutManager(&manager);
    let glyphs = manager.glyphRangeForTextContainer(&container);
    let mut at = glyphs.location;
    let mut lines = 0;
    while at < glyphs.location + glyphs.length && lines < limit {
        let mut line = NSRange::new(0, 0);
        // SAFETY: The index belongs to the laid-out range and line is writable for the call.
        unsafe { manager.lineFragmentRectForGlyphAtIndex_effectiveRange(at, &mut line) };
        let next = line.location.checked_add(line.length)?;
        if next <= at {
            return None;
        }
        at = next;
        lines += 1;
    }
    if lines < limit && manager.extraLineFragmentTextContainer().is_some() {
        lines += 1;
    }
    (lines != 0).then_some(lines)
}
