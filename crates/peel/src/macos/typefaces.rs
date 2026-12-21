use crate::FontFamily;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSFont, NSFontDescriptor, NSFontDescriptorSymbolicTraits as Traits, NSFontFamilyAttribute,
};
use objc2_foundation::{NSArray, NSDictionary, NSString};
use std::{cell::RefCell, collections::HashMap, sync::OnceLock};

pub(crate) fn font_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        // SAFETY: Core Text returns a retained array of immutable family name strings.
        let names = unsafe { objc2_core_text::CTFontManagerCopyAvailableFontFamilyNames() };
        // SAFETY: CFArray of CFStrings is toll-free bridged to NSArray of NSStrings.
        // The Core Text array stays alive while its values are copied into Rust.
        let names = unsafe { &*std::ptr::from_ref(&*names).cast::<NSArray<NSString>>() };
        let mut families: Vec<_> = names
            .iter()
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty() && !s.starts_with(['.', '@']))
            .collect();
        families.sort_by_cached_key(|s| s.to_lowercase());
        families.dedup();
        families
    })
}

type Key = (&'static str, bool, bool, u16);
thread_local! {
    static FACES: RefCell<HashMap<Key,Retained<NSFont>>> = RefCell::default();
}

pub(super) fn font(family: FontFamily, bold: bool, italic: bool, size: u16) -> Retained<NSFont> {
    FACES.with_borrow_mut(|cache| {
        cache
            .entry((family.name(), bold, italic, size))
            .or_insert_with(|| {
                let name = NSString::from_str(family.name());
                let value: &AnyObject = &name;
                // SAFETY: AppKit accepts a string value for the family attribute.
                let descriptor = unsafe {
                    NSFontDescriptor::fontDescriptorWithFontAttributes(Some(
                        &NSDictionary::from_slices(&[NSFontFamilyAttribute], &[value]),
                    ))
                };
                let mut traits = Traits::empty();
                traits.set(Traits::TraitBold, bold);
                traits.set(Traits::TraitItalic, italic);
                let size = f64::from(size);
                NSFont::fontWithDescriptor_size(
                    &descriptor.fontDescriptorWithSymbolicTraits(traits),
                    size,
                )
                .or_else(|| NSFont::fontWithDescriptor_size(&descriptor, size))
                .unwrap_or_else(|| NSFont::systemFontOfSize(size))
            })
            .clone()
    })
}
