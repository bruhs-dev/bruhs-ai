use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, rc::Retained, AnyThread, DefinedClass};
use objc2_app_kit::{
    NSFont, NSLayoutManager, NSLayoutManagerDelegate, NSTextContainer, NSTextStorage, NSTextView,
};
use objc2_foundation::{NSNumber, NSObject, NSObjectProtocol, NSPoint, NSRange, NSRect, NSString};
use std::{cell::Cell, ptr::NonNull};

mod spaces;

const KEY: &str = "PeelLine";

#[derive(Default)]
pub(in crate::macos) struct Options {
    shift: Cell<u16>,
    layout: Cell<crate::DocumentLayout>,
    latest_end_glyph: Cell<usize>,
}

define_class!(
    // SAFETY: The delegate is used by one text system on its owner's thread.
    #[unsafe(super=NSObject)]
    #[name = "PeelLineDelegate"]
    #[ivars = Options]
    pub(in crate::macos) struct Lines;
    // SAFETY: NSObject implements NSObjectProtocol.
    unsafe impl NSObjectProtocol for Lines {}
    // SAFETY: TextKit calls the delegate synchronously with its own writable buffers.
    unsafe impl NSLayoutManagerDelegate for Lines {
        #[unsafe(method(layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:))]
        unsafe fn line_fragment(
            &self,
            layout: &NSLayoutManager,
            mut rect: NonNull<NSRect>,
            mut used: NonNull<NSRect>,
            mut baseline: NonNull<f64>,
            _: &NSTextContainer,
            glyphs: NSRange,
        ) -> bool {
            self.ivars()
                .latest_end_glyph
                .set(glyphs.location + glyphs.length);
            marked(layout, glyphs.location).is_some_and(|(height, center)| {
                // SAFETY: TextKit supplies all three writable values for the duration of this callback.
                let (rect, used, baseline) =
                    unsafe { (rect.as_mut(), used.as_mut(), baseline.as_mut()) };
                let before = used.origin.y - rect.origin.y;
                rect.size.height += height - used.size.height;
                used.size.height = height;
                *baseline = before + center;
                true
            })
        }

        #[unsafe(method(layoutManager:shouldBreakLineByWordBeforeCharacterAtIndex:))]
        fn break_before(&self, layout: &NSLayoutManager, index: usize) -> bool {
            let options = self.ivars();
            !crate::macos::decoration::trailing::holds(layout, index)
                && (!options.layout.get().spaces_take_room
                    || !spaces::overflow(layout, index, options.latest_end_glyph.get()))
        }
    }
);

impl Lines {
    pub(in crate::macos) fn attach(layout: &NSLayoutManager) -> Retained<Self> {
        let lines = Self::alloc().set_ivars(Options::default());
        // SAFETY: The instance variables are set before NSObject initializes the new delegate.
        let lines: Retained<Self> = unsafe { msg_send![super(lines), init] };
        layout.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&*lines)));
        lines
    }

    pub(super) fn update(&self, shift: u16, layout: crate::DocumentLayout) -> bool {
        let options = self.ivars();
        let shifted = options.shift.replace(shift) != shift;
        options.layout.replace(layout) != layout || shifted
    }
}

pub(super) fn offset(view: &NSTextView) -> NSPoint {
    // SAFETY: The attached view owns this text system on the main thread.
    let delegate = unsafe { view.layoutManager() }.and_then(|layout| layout.delegate());
    delegate
        .as_deref()
        .and_then(|delegate| AsRef::<AnyObject>::as_ref(delegate).downcast_ref::<Lines>())
        .map_or(NSPoint::ZERO, |lines| {
            let options = lines.ivars();
            NSPoint::new(options.shift.get().into(), space(options.layout.get()).1)
        })
}

pub(super) fn space(layout: crate::DocumentLayout) -> (f64, f64) {
    let (top, bottom) = (f64::from(layout.top), f64::from(layout.bottom));
    let equal_inset = ((top + bottom) * 0.5).ceil();
    (equal_inset, top - equal_inset)
}

fn marked(layout: &NSLayoutManager, glyph: usize) -> Option<(f64, f64)> {
    // SAFETY: The storage belongs to this layout manager and is not being edited during layout.
    let storage = unsafe { layout.textStorage() }?;
    let at = layout.characterIndexForGlyphAtIndex(glyph);
    if at >= storage.length() {
        return None;
    }
    // SAFETY: The index lies inside the storage. No effective range is requested.
    let value = unsafe {
        storage.attribute_atIndex_effectiveRange(&NSString::from_str(KEY), at, std::ptr::null_mut())
    }?;
    let packed = value.downcast::<NSNumber>().ok()?.as_u32();
    let halves = |value: u32| f64::from(value) * 0.5;
    Some((halves(packed >> 16), halves(packed & 0xffff)))
}

pub(in crate::macos) fn mark(
    storage: &NSTextStorage,
    range: NSRange,
    halves: u16,
    lift: i16,
    font: &NSFont,
) {
    let above = (f64::from(halves) * 0.5 + font.ascender() + font.descender()) * 0.5;
    let center = (0..=halves)
        .rev()
        .find(|center| f64::from(*center) * 0.5 - 0.25 < above)
        .unwrap_or(0)
        .saturating_add_signed(-lift);
    let packed = NSNumber::new_u32(u32::from(halves) << 16 | u32::from(center));
    // SAFETY: A private number attribute on a range just inserted in this storage.
    unsafe { storage.addAttribute_value_range(&NSString::from_str(KEY), &packed, range) };
}

#[cfg(test)]
mod tests;
