use super::{advance, style_at};
use crate::Paragraph;
use objc2::AllocAnyThread;
use objc2_app_kit::{
    NSKernAttributeName, NSLayoutManager, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
    NSTextAlignment, NSTextStorage, NSTextTab,
};
use objc2_foundation::{NSArray, NSDictionary, NSMutableCopying, NSNumber, NSRange, NSString};

const KEY: &str = "PeelTrailing";
const TAB: u16 = 0x09;
const SPACE: u16 = 0x20;

pub(super) fn mark(storage: &NSTextStorage, range: NSRange, layout: &Paragraph) {
    let Some(crate::Trailing { end, gap }) = layout.trailing else {
        return;
    };
    let markers = u16::from(layout.marker_gap.is_some());
    let packed = NSNumber::new_u32(u32::from(end) << 1 | u32::from(markers));
    // SAFETY: A private number attribute on a range just inserted in this storage.
    unsafe { storage.addAttribute_value_range(&NSString::from_str(KEY), &packed, range) };
    let Some(gap) = gap else { return };
    let text = storage.string();
    for at in range.location..range.location + range.length {
        if text.characterAtIndex(at) != SPACE || !follows_tab(storage, at, markers.into()) {
            continue;
        }
        let space = NSRange::new(at, 1);
        let kern = NSNumber::new_f64(f64::from(gap) - advance(storage, space));
        // SAFETY: The space lies in the range just inserted in this storage.
        unsafe { storage.addAttribute_value_range(NSKernAttributeName, &kern, space) };
    }
}

fn follows_tab(storage: &NSTextStorage, at: usize, markers: usize) -> bool {
    let text = storage.string();
    let start = text.paragraphRangeForRange(NSRange::new(at, 0)).location;
    (start..at)
        .filter(|&at| text.characterAtIndex(at) == TAB)
        .count()
        > markers
}

fn unpack(value: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>) -> Option<(f64, usize)> {
    let packed = value?.downcast::<NSNumber>().ok()?.as_u32();
    Some((f64::from(packed >> 1), usize::from(packed & 1 == 1)))
}

pub(in crate::macos) fn fit(storage: &NSTextStorage, from: usize, width: f64) {
    let name = NSString::from_str(KEY);
    let length = storage.length();
    let all = NSRange::new(from, length.saturating_sub(from));
    let mut at = from;
    let mut changed = false;
    while at < length {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let value = unsafe {
            storage.attribute_atIndex_longestEffectiveRange_inRange(&name, at, &mut range, all)
        };
        let next = (range.location + range.length).max(at + 1);
        if let Some((end, _)) = unpack(value) {
            while at < next {
                let line = storage.string().paragraphRangeForRange(NSRange::new(at, 0));
                let stop = (line.location + line.length).clamp(at + 1, next);
                let part = NSRange::new(at, stop - at);
                if let Some(style) = fitted(storage, at, width - end) {
                    if !changed {
                        storage.beginEditing();
                        changed = true;
                    }
                    // SAFETY: The attribute has its declared paragraph style type.
                    unsafe {
                        storage.addAttribute_value_range(
                            NSParagraphStyleAttributeName,
                            &style,
                            part,
                        );
                    }
                }
                at = stop;
            }
        }
        at = next;
    }
    if changed {
        storage.endEditing();
    }
}

fn fitted(
    storage: &NSTextStorage,
    at: usize,
    position: f64,
) -> Option<objc2::rc::Retained<NSMutableParagraphStyle>> {
    let current = style_at(storage, at)?;
    let mut tabs = current.tabStops().to_vec();
    let known = tabs
        .iter()
        .position(|tab| tab.alignment() == NSTextAlignment::Right);
    if let Some(known) = known {
        if tabs[known].location() == position {
            return None;
        }
        tabs.remove(known);
    }
    // SAFETY: A fresh tab stop with no options, made on this thread.
    tabs.push(unsafe {
        NSTextTab::initWithTextAlignment_location_options(
            NSTextTab::alloc(),
            NSTextAlignment::Right,
            position,
            &NSDictionary::new(),
        )
    });
    let next: objc2::rc::Retained<NSMutableParagraphStyle> = current.mutableCopy();
    next.setTabStops(Some(&NSArray::from_retained_slice(&tabs)));
    Some(next)
}

pub(in crate::macos) fn holds(layout: &NSLayoutManager, index: usize) -> bool {
    // SAFETY: The storage belongs to this layout manager and is not being edited during layout.
    let Some(storage) = (unsafe { layout.textStorage() }) else {
        return false;
    };
    if index == 0 || index >= storage.length() {
        return false;
    }
    // SAFETY: The index lies inside the storage. No effective range is requested.
    let value = unsafe {
        storage.attribute_atIndex_effectiveRange(
            &NSString::from_str(KEY),
            index,
            std::ptr::null_mut(),
        )
    };
    let Some((_, markers)) = unpack(value) else {
        return false;
    };
    storage.string().characterAtIndex(index - 1) != TAB && follows_tab(&storage, index, markers)
}

#[cfg(test)]
mod tests;
