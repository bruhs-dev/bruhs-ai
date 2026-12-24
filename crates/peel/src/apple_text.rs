use super::style::color;
#[cfg(target_os = "macos")]
use super::style::font;
use crate::{TextSnapshot, TextStyle, Theme};
#[cfg(target_os = "macos")]
use objc2_app_kit::{
    NSBackgroundColorAttributeName, NSFontAttributeName, NSForegroundColorAttributeName,
    NSStrikethroughStyleAttributeName, NSTextStorage, NSUnderlineStyleAttributeName,
};
use objc2_foundation::{NSNumber, NSRange, NSString};
#[cfg(target_os = "ios")]
use objc2_ui_kit::{
    NSBackgroundColorAttributeName, NSFontAttributeName, NSForegroundColorAttributeName,
    NSStrikethroughStyleAttributeName, NSTextStorage, NSUnderlineStyleAttributeName,
};

#[cfg(target_os = "macos")]
fn default_color() -> objc2::rc::Retained<objc2_app_kit::NSColor> {
    objc2_app_kit::NSColor::textColor()
}

#[cfg(target_os = "ios")]
fn default_color() -> objc2::rc::Retained<objc2_ui_kit::UIColor> {
    objc2_ui_kit::UIColor::labelColor()
}

#[cfg(target_os = "ios")]
fn paint(storage: &NSTextStorage, range: NSRange, style: TextStyle) {
    let face = super::style::document_font(style);
    let ink = style.foreground.map_or_else(default_color, color);
    // SAFETY: These are standard AppKit attributes with their declared Cocoa
    // value types. Each range is measured in the inserted string's UTF-16 units.
    unsafe {
        storage.addAttribute_value_range(NSFontAttributeName, &face, range);
        storage.addAttribute_value_range(NSForegroundColorAttributeName, &ink, range);
        if let Some(bg) = style.background {
            storage.addAttribute_value_range(NSBackgroundColorAttributeName, &color(bg), range);
        }
        if style.underline {
            storage.addAttribute_value_range(
                NSUnderlineStyleAttributeName,
                &NSNumber::new_i32(1),
                range,
            );
        }
        if style.strikethrough {
            storage.addAttribute_value_range(
                NSStrikethroughStyleAttributeName,
                &NSNumber::new_i32(1),
                range,
            );
        }
    }
}

#[cfg(target_os = "macos")]
type Attributes = objc2_foundation::NSDictionary<NSString, objc2::runtime::AnyObject>;

#[cfg(target_os = "macos")]
pub(super) fn attributes(style: TextStyle) -> objc2::rc::Retained<Attributes> {
    let face = font(style);
    let ink = style.foreground.map_or_else(default_color, color);
    let background = style.background.map(color);
    let single = NSNumber::new_i32(1);
    // SAFETY: The standard AppKit keys are paired with their declared value types.
    unsafe {
        let mut keys = vec![NSFontAttributeName, NSForegroundColorAttributeName];
        let mut values: Vec<&objc2::runtime::AnyObject> = vec![&face, &ink];
        if let Some(bg) = &background {
            keys.push(NSBackgroundColorAttributeName);
            values.push(bg);
        }
        if style.underline {
            keys.push(NSUnderlineStyleAttributeName);
            values.push(&single);
        }
        if style.strikethrough {
            keys.push(NSStrikethroughStyleAttributeName);
            values.push(&single);
        }
        Attributes::from_slices(&keys, &values)
    }
}

#[cfg(target_os = "macos")]
fn paint_runs(
    storage: &NSTextStorage,
    range: NSRange,
    body: TextStyle,
    base: usize,
    runs: &[crate::TextRun],
) {
    // SAFETY: The replacement is already installed and expressed in UTF-16.
    unsafe { storage.setAttributes_range(Some(&attributes(body)), range) };
    let mut cache = Vec::new();
    for run in runs {
        let range = NSRange::new(base + run.utf16.start, run.utf16.len());
        if run.style != body {
            let style = TextStyle {
                background: run.style.background.or(body.background),
                underline: run.style.underline || body.underline,
                strikethrough: run.style.strikethrough || body.strikethrough,
                ..run.style
            };
            let attrs = if let Some((_, attrs)) = cache.iter().find(|(s, _)| *s == style) {
                attrs
            } else {
                if cache.len() == 16 {
                    cache.clear();
                }
                cache.push((style, attributes(style)));
                &cache.last().expect("just inserted").1
            };
            // SAFETY: All run ranges lie in this UTF-16 insertion.
            unsafe { storage.setAttributes_range(Some(attrs), range) };
            let padding = run.paragraph.map_or(0, |p| p.run_padding);
            if let Some(fill) = run.style.background.filter(|_| padding > 0) {
                if run.style.background != body.background {
                    super::decoration::kern_and_mark_padded_run(storage, range, fill, padding);
                }
            }
        }
        if let Some(layout) = run.paragraph {
            apply_paragraph(storage, range, layout, run.style);
        }
    }
}

#[cfg(target_os = "ios")]
fn paint_runs(
    storage: &NSTextStorage,
    range: NSRange,
    body: TextStyle,
    base: usize,
    runs: &[crate::TextRun],
) {
    // SAFETY: None clears inherited attributes on this valid inserted range.
    unsafe { storage.setAttributes_range(None, range) };
    paint(storage, range, body);
    for run in runs {
        let range = NSRange::new(base + run.utf16.start, run.utf16.len());
        paint(storage, range, run.style);
        if let Some(layout) = run.paragraph {
            apply_paragraph(storage, range, layout, run.style);
        }
    }
}

pub(super) fn update(
    storage: &NSTextStorage,
    next: &TextSnapshot,
    delta: Option<(usize, usize)>,
    theme: Option<Theme>,
) {
    let (start, units) = delta.unwrap_or_default();
    let replacement = NSRange::new(units, if delta.is_some() { 0 } else { storage.length() });
    replace(storage, next, start..next.byte_len(), replacement, theme);
    #[cfg(target_os = "macos")]
    super::document::fit_paragraphs(storage, next, units);
}

pub(super) fn replace(
    storage: &NSTextStorage,
    next: &TextSnapshot,
    bytes: std::ops::Range<usize>,
    replacement: NSRange,
    theme: Option<Theme>,
) {
    let units = replacement.location;
    let fragment = next.fragment_at(bytes.start);
    let (next, bytes, base) = match &fragment {
        Some((tail, prefix, offset)) => (tail, bytes.start - prefix..bytes.end - prefix, *offset),
        None => (next, bytes, 0),
    };
    let insert = NSString::from_str(&next.range(bytes.clone()));
    storage.beginEditing();
    storage.replaceCharactersInRange_withString(replacement, &insert);
    if insert.length() > 0 {
        let range = NSRange::new(units, insert.length());
        paint_runs(
            storage,
            range,
            theme.map(|t| t.body).unwrap_or_default(),
            base,
            &next.runs_in(bytes),
        );
    }
    storage.endEditing();
}

fn hanging_marker(
    storage: &NSTextStorage,
    range: NSRange,
    layout: crate::Paragraph,
) -> Option<(f64, f64)> {
    #[cfg(target_os = "macos")]
    use objc2_app_kit::NSAttributedStringNSStringDrawing;
    #[cfg(target_os = "ios")]
    use objc2_ui_kit::NSAttributedStringNSStringDrawing;
    let gap = f64::from(layout.marker_gap?);
    let inset = f64::from(layout.inset);
    let first = f64::from(layout.first_line_inset?);
    if first >= inset {
        return None;
    }
    let text = storage.string();
    let end = range.location + range.length;
    let tab = (range.location..end).find(|&at| text.characterAtIndex(at) == u16::from(b'\t'))?;
    let marker = storage
        .attributedSubstringFromRange(NSRange::new(range.location, tab - range.location))
        .size()
        .width;
    Some(((inset - gap - marker).max(first), inset))
}

#[cfg(target_os = "macos")]
fn apply_paragraph(
    storage: &NSTextStorage,
    range: NSRange,
    layout: crate::Paragraph,
    style: TextStyle,
) {
    use objc2_app_kit::{NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment};
    if layout == crate::Paragraph::default() {
        return;
    }
    let paragraph = NSMutableParagraphStyle::new();
    if layout.right_aligned {
        paragraph.setAlignment(NSTextAlignment::Right);
    }
    let continuation = if layout.header_height > 0 {
        f64::from(style.size) * 1.25
    } else {
        0.
    };
    paragraph.setHeadIndent(f64::from(layout.inset) + continuation);
    paragraph.setFirstLineHeadIndent(layout.first_line_inset.unwrap_or(layout.inset).into());
    paragraph.setTailIndent(-f64::from(layout.end_inset));
    paragraph.setParagraphSpacingBefore(layout.before.into());
    paragraph.setParagraphSpacing(layout.after.into());
    let tab_stop = if let Some((first, text)) = hanging_marker(storage, range, layout) {
        paragraph.setFirstLineHeadIndent(first);
        Some((NSTextAlignment::Left, text))
    } else {
        layout
            .trailing_tab
            .map(|position| (NSTextAlignment::Right, f64::from(position)))
    };
    if let Some((alignment, position)) = tab_stop {
        use objc2_app_kit::NSTextTab;
        // SAFETY: A fresh tab stop with no options, made on this thread.
        let tab = unsafe {
            NSTextTab::initWithTextAlignment_location_options(
                objc2::AllocAnyThread::alloc(),
                alignment,
                position,
                &objc2_foundation::NSDictionary::new(),
            )
        };
        paragraph.setTabStops(Some(&objc2_foundation::NSArray::from_retained_slice(&[
            tab,
        ])));
    } else if layout.trailing.is_some() {
        paragraph.setTabStops(Some(&objc2_foundation::NSArray::new()));
    }
    let line = match layout.line_halves {
        0 => f64::from(layout.line_height),
        halves => f64::from(halves) * 0.5,
    };
    if line > 0. {
        let font = font(style);
        let height = (line - font.leading()).max(1.);
        paragraph.setMinimumLineHeight(height);
        paragraph.setMaximumLineHeight(height);
        if layout.line_halves > 0 {
            let height = layout.line_halves;
            let lift = i16::try_from(layout.lift_halves).unwrap_or(i16::MAX);
            super::document::lines::mark(storage, range, height, lift, &font);
        }
    }
    // SAFETY: This is the range just inserted in the attached storage.
    unsafe {
        storage.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
    }
    super::decoration::mark(storage, range, &layout);
}

#[cfg(target_os = "ios")]
pub(super) fn apply_paragraph(
    storage: &NSTextStorage,
    range: NSRange,
    layout: crate::Paragraph,
    style: TextStyle,
) {
    use objc2_ui_kit::{NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment};
    let paragraph = NSMutableParagraphStyle::new();
    if layout.right_aligned {
        paragraph.setAlignment(NSTextAlignment::Right);
    }
    let mut indent = f64::from(layout.inset);
    if let Some(first) = layout
        .first_line_inset
        .filter(|first| *first < layout.inset)
    {
        if layout.marker_gap.is_none() {
            indent = f64::from(first) + f64::from(layout.inset - first) * super::text_scale();
        }
        paragraph.setLineBreakStrategy(objc2_ui_kit::NSLineBreakStrategy::None);
    } else if !layout.right_aligned && layout.decoration.is_none() {
        paragraph.setLineBreakStrategy(objc2_ui_kit::NSLineBreakStrategy::PushOut);
    }
    paragraph.setHeadIndent(indent);
    paragraph.setFirstLineHeadIndent(layout.first_line_inset.unwrap_or(layout.inset).into());
    paragraph.setTailIndent(-f64::from(layout.end_inset));
    paragraph.setParagraphSpacingBefore(layout.before.into());
    paragraph.setParagraphSpacing(layout.after.into());
    if let Some((first, text)) = hanging_marker(storage, range, layout) {
        use objc2_ui_kit::NSTextTab;
        paragraph.setFirstLineHeadIndent(first);
        // SAFETY: A fresh tab stop with no options, made on this thread.
        let tab = unsafe {
            NSTextTab::initWithTextAlignment_location_options(
                objc2::AllocAnyThread::alloc(),
                NSTextAlignment::Left,
                text,
                &objc2_foundation::NSDictionary::new(),
            )
        };
        paragraph.setTabStops(Some(&objc2_foundation::NSArray::from_retained_slice(&[
            tab,
        ])));
    }
    if layout.line_height > 0 {
        // SAFETY: Read the font metric from a live UIFont on the main thread.
        let leading = unsafe { super::style::document_font(style).leading() };
        let height = (f64::from(layout.line_height) * super::text_scale() - leading).max(1.);
        paragraph.setMinimumLineHeight(height);
        paragraph.setMaximumLineHeight(height);
    }
    // SAFETY: The attribute has its declared paragraph style type.
    // The range covers a run just inserted into this storage.
    unsafe {
        storage.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn text_fragment_preserves_colors_and_decorations_across_style_cache_resets() {
    use crate::{Rgb, TextBuffer};
    use objc2_app_kit::NSColor;

    let background = Rgb::from_hex(0x434449);
    let body = TextStyle {
        background: Some(background),
        underline: true,
        strikethrough: true,
        ..TextStyle::default()
    };
    let theme = Theme {
        dark: true,
        window: background,
        surface: background,
        body,
        secondary: body,
        selection: background,
        checks: None,
        heading: body,
    };
    let storage = NSTextStorage::new();
    let mut text = TextBuffer::default();
    let colors: Vec<_> = (0..33)
        .map(|i| Rgb::from_hex(0x120000 + i * 0x010203))
        .cycle()
        .take(66)
        .collect();
    for &ink in &colors {
        text.push_styled(
            "🍊",
            TextStyle {
                foreground: Some(ink),
                ..TextStyle::default()
            },
        );
    }
    update(&storage, &text.snapshot(), None, Some(theme));
    for (i, ink) in colors.into_iter().enumerate() {
        // SAFETY: Each position is the start of an inserted emoji. The
        // standard AppKit color attributes are NSColor instances.
        unsafe {
            let attribute = |key| {
                storage
                    .attribute_atIndex_effectiveRange(key, 2 * i, std::ptr::null_mut())
                    .expect("run attribute")
            };
            let tint = |key| attribute(key).downcast::<NSColor>().expect("native color");
            assert_eq!(tint(NSForegroundColorAttributeName), color(ink));
            assert_eq!(tint(NSBackgroundColorAttributeName), color(background));
            attribute(NSUnderlineStyleAttributeName);
            attribute(NSStrikethroughStyleAttributeName);
        }
    }
}
