use super::*;
use crate::edit::{Display, Presentation, Span};
use objc2_app_kit::{NSFont, NSFontAttributeName, NSGlyphProperty, NSLayoutManager};
use objc2_core_text::CTFont;
use std::{cell::RefCell, ops::Range, ptr::NonNull};

struct Rule {
    units: Range<usize>,
    reveal: Option<Range<usize>>,
    glyph: Option<u16>,
}

impl Rule {
    fn active(&self, selection: NSRange) -> bool {
        self.reveal.as_ref().is_none_or(|outer| {
            if selection.length == 0 {
                selection.location < outer.start || selection.location > outer.end
            } else {
                selection.location >= outer.end
                    || selection.location.saturating_add(selection.length) <= outer.start
            }
        })
    }
}

#[derive(Default)]
pub(super) struct Paint {
    pub dirty: Cell<bool>,
    current: Cell<Option<Presentation>>,
    selected: Cell<NSRange>,
    rules: RefCell<Vec<Rule>>,
    updating: Cell<bool>,
}

fn symbol(ch: char, size: u16) -> Option<(Retained<NSFont>, u16)> {
    let mut code = u16::try_from(ch).ok()?;
    for name in ["AppleSymbols", "Menlo-Regular"] {
        let Some(font) =
            NSFont::fontWithName_size(&NSString::from_str(name), f64::from(size.max(1)))
        else {
            continue;
        };
        let ct: &CTFont = (*font).as_ref();
        let mut glyph = 0;
        // SAFETY: Both single-element buffers live through this synchronous conversion.
        if unsafe {
            ct.glyphs_for_characters(NonNull::from(&mut code), NonNull::from(&mut glyph), 1)
        } {
            return Some((font, glyph));
        }
    }
    None
}

fn invalidate(layout: &NSLayoutManager, range: NSRange) {
    // SAFETY: The range belongs to this storage, the character count is unchanged and the output range is optional.
    unsafe {
        layout.invalidateGlyphsForCharacterRange_changeInLength_actualCharacterRange(
            range,
            0,
            std::ptr::null_mut(),
        );
        layout.invalidateLayoutForCharacterRange_actualCharacterRange(range, std::ptr::null_mut());
    }
}

impl Paint {
    pub(super) fn hidden(&self, index: usize) -> bool {
        let rules = self.rules.borrow();
        rules
            .get(rules.partition_point(|r| r.units.end <= index))
            .is_some_and(|r| {
                r.units.contains(&index) && r.glyph.is_none() && r.active(self.selected.get())
            })
    }

    pub(super) fn presented(&self) -> bool {
        self.current.get().is_some()
    }

    pub(super) fn selection(&self, view: &NSTextView) {
        if self.current.get().is_none() || self.updating.get() || view.hasMarkedText() {
            return;
        }
        let next = view.selectedRange();
        let prev = self.selected.replace(next);
        if next == prev || self.rules.borrow().is_empty() {
            return;
        }
        // SAFETY: The editor owns this layout manager while the delegate is installed.
        let Some(layout) = (unsafe { view.layoutManager() }) else {
            return;
        };
        let len = view.string().length();
        for rule in self.rules.borrow().iter() {
            if rule.units.end <= len && rule.active(prev) != rule.active(next) {
                invalidate(&layout, NSRange::new(rule.units.start, rule.units.len()));
            }
        }
    }

    pub(super) fn sync(
        &self,
        delegate: &Delegate,
        value: &str,
        presentation: Option<Presentation>,
        control: Option<&ControlStyle>,
        changed: bool,
    ) {
        let view = &delegate.ivars().view;
        if view.hasMarkedText() {
            self.dirty.set(true);
            return;
        }
        let previous = self.current.replace(presentation);
        let dirty = self.dirty.replace(false);
        if previous == presentation && (!changed && !dirty || presentation.is_none()) {
            return;
        }
        // SAFETY: AppKit owns both objects throughout the main-thread update.
        let (Some(storage), Some(layout)) = (unsafe { (view.textStorage(), view.layoutManager()) })
        else {
            return;
        };
        let default = ControlStyle::default();
        let control = control.unwrap_or(&default);
        let spans = presentation.map_or_else(Vec::new, |p| (p.render)(value, control, p.accent));
        self.updating.set(true);
        self.selected.set(view.selectedRange());
        let mut rules = Vec::new();
        let body = super::super::apple_text::attributes(control.text);
        let full = NSRange::new(0, storage.length());
        storage.beginEditing();
        // SAFETY: Restore plain styling across the exact length of this view's current storage.
        unsafe { storage.setAttributes_range(Some(&body), full) };
        let mut last = 0;
        let mut units = 0;
        let mut attrs = Vec::new();
        for Span {
            range,
            style,
            display,
        } in spans
        {
            let Some(gap) = value.get(last..range.start) else {
                continue;
            };
            let Some(raw) = value.get(range.clone()).filter(|s| !s.is_empty()) else {
                continue;
            };
            let start = units + gap.encode_utf16().count();
            units = start + raw.encode_utf16().count();
            last = range.end;
            let r = NSRange::new(start, units - start);
            if style != control.text {
                let paint = if let Some((_, a)) = attrs.iter().find(|(s, _)| *s == style) {
                    a
                } else {
                    if attrs.len() == 16 {
                        attrs.clear();
                    }
                    attrs.push((style, super::super::apple_text::attributes(style)));
                    &attrs.last().expect("inserted style").1
                };
                // SAFETY: The source slice above is ordered and converted to this storage's UTF-16 offsets.
                unsafe { storage.setAttributes_range(Some(paint), r) };
            }
            let mut rule = Rule {
                units: start..units,
                reveal: None,
                glyph: None,
            };
            match display {
                Display::Text => continue,
                Display::Hidden => {}
                Display::Delimiter(outer) => {
                    if value.get(outer.clone()).is_none()
                        || outer.start > range.start
                        || outer.end < range.end
                    {
                        continue;
                    }
                    rule.reveal = Some(
                        start - value[outer.start..range.start].encode_utf16().count()
                            ..units + value[range.end..outer.end].encode_utf16().count(),
                    );
                }
                Display::Symbol(ch) => {
                    if !raw.is_ascii() || raw.len() != 1 {
                        continue;
                    }
                    let Some((font, glyph)) = symbol(ch, style.size) else {
                        continue;
                    };
                    // SAFETY: The symbol font is used on this single validated source unit.
                    unsafe { storage.addAttribute_value_range(NSFontAttributeName, &font, r) };
                    rule.glyph = Some(glyph);
                }
            }
            rules.push(rule);
        }
        self.rules.replace(rules);
        layout.setDelegate(presentation.map(|_| ProtocolObject::from_ref(delegate)));
        storage.endEditing();
        if full.length > 0 {
            invalidate(&layout, full);
        }
        // SAFETY: The attributes contain AppKit keys and values from the editor's plain body style.
        unsafe { view.setTypingAttributes(&body) };
        self.updating.set(false);
    }

    pub(super) unsafe fn generate(
        &self,
        layout: &NSLayoutManager,
        glyphs: NonNull<u16>,
        props: NonNull<NSGlyphProperty>,
        indexes: NonNull<usize>,
        font: &NSFont,
        range: NSRange,
    ) -> usize {
        if range.length == 0 {
            return 0;
        }
        let rules = self.rules.borrow();
        if rules.is_empty() {
            return 0;
        }
        // SAFETY: TextKit supplies three arrays of range.length elements. Only read these inputs during its callback.
        let positions = unsafe { std::slice::from_raw_parts(indexes.as_ptr(), range.length) };
        let selected = self.selected.get();
        let mut changed = None;
        for (i, &at) in positions.iter().enumerate() {
            let Some(rule) = rules.get(rules.partition_point(|r| r.units.end <= at)) else {
                continue;
            };
            if !rule.units.contains(&at) || !rule.active(selected) {
                continue;
            }
            let (ids, flags) = changed.get_or_insert_with(|| {
                // SAFETY: Both buffers are valid for the callback's entire glyph range.
                unsafe {
                    (
                        std::slice::from_raw_parts(glyphs.as_ptr(), range.length).to_vec(),
                        std::slice::from_raw_parts(props.as_ptr(), range.length).to_vec(),
                    )
                }
            });
            if let Some(glyph) = rule.glyph {
                ids[i] = glyph;
                flags[i] = NSGlyphProperty::empty();
            } else {
                ids[i] = u16::MAX;
                flags[i] = NSGlyphProperty::ControlCharacter;
            }
        }
        let Some((mut ids, mut flags)) = changed else {
            return 0;
        };
        // SAFETY: Preserve the supplied character mapping and install exactly the requested number of glyphs.
        unsafe {
            layout.setGlyphs_properties_characterIndexes_font_forGlyphRange(
                NonNull::from(&mut ids[0]),
                NonNull::from(&mut flags[0]),
                indexes,
                font,
                range,
            )
        };
        range.length
    }
}
