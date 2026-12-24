use objc2::rc::Retained;
use objc2_app_kit::{NSFont, NSFontAttributeName, NSKernAttributeName, NSTextStorage};
use objc2_foundation::{NSRange, NSString};
use std::cell::RefCell;

const REMEMBERED_FONTS: usize = 16;

thread_local! {
    static PITCHES: RefCell<Vec<(Retained<NSFont>, Option<f64>)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn of(storage: &NSTextStorage, range: NSRange, words: &str) -> f64 {
    counted(storage, range, words)
        .unwrap_or_else(|| crate::macos::decoration::advance(storage, range))
}

pub(super) fn counted(storage: &NSTextStorage, range: NSRange, words: &str) -> Option<f64> {
    if !words.bytes().all(|byte| matches!(byte, b' '..=b'~')) {
        return None;
    }
    let end = range.location + range.length;
    let (mut at, mut width) = (range.location, 0.);
    while at < end {
        let mut run = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let attributes = unsafe { storage.attributesAtIndex_effectiveRange(at, &mut run) };
        // SAFETY: AppKit defines both attribute names.
        let (font, kern) = unsafe { (NSFontAttributeName, NSKernAttributeName) };
        if attributes.objectForKey(kern).is_some() {
            return None;
        }
        let font = attributes.objectForKey(font)?.downcast::<NSFont>().ok()?;
        let next = (run.location + run.length).min(end);
        width += pitch(&font)? * f64::from(u32::try_from(next.checked_sub(at)?).ok()?);
        at = next.max(at + 1);
    }
    Some(width)
}

fn pitch(font: &Retained<NSFont>) -> Option<f64> {
    PITCHES.with_borrow_mut(|known| {
        if let Some((_, pitch)) = known
            .iter()
            .find(|(seen, _)| std::ptr::eq(&**seen, &**font))
        {
            return *pitch;
        }
        let pitch = font.isFixedPitch().then(|| {
            let space = font.glyphWithName(&NSString::from_str("space"));
            u16::try_from(space).map_or(0., |space| font.advancementForCGGlyph(space).width)
        });
        if known.len() == REMEMBERED_FONTS {
            known.clear();
        }
        known.push((font.clone(), pitch.filter(|pitch| *pitch > 0.)));
        known.last().and_then(|(_, pitch)| *pitch)
    })
}
