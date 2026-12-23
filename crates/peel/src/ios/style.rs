use crate::{Font, Rgb, TextStyle};
use objc2::rc::Retained;
use objc2_core_foundation::CFData;
use objc2_core_text::CTFontManagerCreateFontDescriptorFromData;
use objc2_ui_kit::UITextInput;
use objc2_ui_kit::{UIColor, UIFont, UIFontDescriptor};
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    static FACES: RefCell<HashMap<(usize,usize,u16),Retained<UIFont>>> = RefCell::default();
}
pub fn color(Rgb(r, g, b): Rgb) -> Retained<UIColor> {
    UIColor::colorWithRed_green_blue_alpha(
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        1.,
    )
}
impl TextStyle {
    pub(crate) fn uikit_lines(self, text: &str, width: f64, limit: usize) -> Option<usize> {
        use std::{
            cell::Cell,
            hash::{DefaultHasher, Hash, Hasher},
        };

        if !width.is_finite() || width <= 0. {
            return None;
        }
        if text.is_empty() || limit <= 1 {
            return Some(limit.min(1));
        }
        type Measurement = ((Font, u16, f64, usize, u64), usize);
        thread_local! {
            static LAST: Cell<Option<Measurement>> = const { Cell::new(None) };
        }
        let mut hash = DefaultHasher::new();
        text.hash(&mut hash);
        let key = (self.font, self.size, width, limit, hash.finish());
        if let Some((_, count)) = LAST.get().filter(|(previous, _)| *previous == key) {
            return Some(count);
        }
        let count = objc2::rc::autoreleasepool(|_| measure(self, text, width, limit))?;
        LAST.set(Some((key, count)));
        Some(count)
    }
}

fn measure(style: TextStyle, text: &str, width: f64, limit: usize) -> Option<usize> {
    use objc2::AnyThread;
    use objc2_core_foundation::CGSize;
    use objc2_ui_kit::{NSFontAttributeName, NSLayoutManager, NSTextContainer};

    let storage = NSTextStorage::new();
    storage.replaceCharactersInRange_withString(NSRange::new(0, 0), &NSString::from_str(text));
    let range = NSRange::new(0, storage.length());
    // SAFETY: The font attribute takes a UIFont and the range spans the storage's UTF-16 text.
    unsafe { storage.addAttribute_value_range(NSFontAttributeName, &font(style), range) };
    let manager = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), CGSize::new(width, 0.));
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

pub(super) fn document_font(style: TextStyle) -> Retained<UIFont> {
    let face = font(style);
    let scale = super::text_scale();
    if (scale - 1.).abs() <= f64::EPSILON {
        face
    } else {
        face.fontWithSize(f64::from(style.size.max(1)) * scale)
    }
}

pub fn font(style: TextStyle) -> Retained<UIFont> {
    let size = f64::from(style.size.max(1));
    match style.font {
        Font::System => UIFont::systemFontOfSize(size),
        Font::Bold => UIFont::boldSystemFontOfSize(size),
        Font::Monospace => UIFont::monospacedSystemFontOfSize_weight(size, 0.),
        Font::Embedded(bytes) => FACES.with_borrow_mut(|faces| {
            faces
                .entry((bytes.as_ptr() as usize, bytes.len(), style.size))
                .or_insert_with(|| {
                    let data = CFData::from_bytes(bytes);
                    // SAFETY: The data is a live immutable copy of the app's font.
                    let descriptor = unsafe { CTFontManagerCreateFontDescriptorFromData(&data) };
                    descriptor.map_or_else(
                        || UIFont::systemFontOfSize(size),
                        |descriptor| {
                            let face: &UIFontDescriptor = (*descriptor).as_ref();
                            UIFont::fontWithDescriptor_size(face, size)
                        },
                    )
                })
                .clone()
        }),
    }
}

use crate::{TextSnapshot, Theme};
use objc2_core_foundation::CGPoint;
use objc2_foundation::{NSMutableAttributedString, NSMutableCopying, NSRange};
use objc2_ui_kit::{NSAttributedStringNSStringDrawing, NSParagraphStyle};
use objc2_ui_kit::{UITextPosition, UITextView};

fn position(view: &UITextView, units: usize) -> Option<Retained<UITextPosition>> {
    view.positionFromPosition_offset(&view.beginningOfDocument(), isize::try_from(units).ok()?)
}

pub(super) struct Suspended {
    text: TextSnapshot,
    reading: Option<Reading>,
    restore_focus: bool,
}

fn has_responder(view: &objc2_ui_kit::UIView) -> bool {
    view.isFirstResponder() || view.subviews().iter().any(|child| has_responder(&child))
}

impl Suspended {
    pub(super) fn capture(view: &UITextView, text: &TextSnapshot) -> Self {
        Self {
            text: text.clone(),
            reading: (!follows_end(view, None)).then(|| Reading::capture(view, text, text)),
            restore_focus: false,
        }
    }

    pub(super) fn detach(view: &UITextView, text: &TextSnapshot) -> Self {
        Self {
            restore_focus: view.isFirstResponder(),
            ..Self::capture(view, text)
        }
    }

    pub(super) fn matches(&self, id: &crate::DocumentId) -> bool {
        self.text.identity().same(id)
    }

    pub(super) fn restore(&self, view: &UITextView, next: &TextSnapshot) {
        if !self.text.same_document(next) {
            return;
        }
        if let Some(saved) = &self.reading {
            let selection = saved
                .selection
                .clone()
                .and_then(|range| next.remap_utf16(&self.text, range));
            let anchor = saved
                .anchor
                .and_then(|(at, dy)| Some((next.remap_utf16(&self.text, at..at)?.start, dy)));
            if anchor.is_some() || selection.is_some() {
                let reading = Reading {
                    selection,
                    anchor,
                    offset: saved.offset,
                };
                if reading.selection.is_none() {
                    Reading::set_offset(view, reading.offset);
                    view.layoutIfNeeded();
                }
                if self.restore_focus
                    && reading
                        .selection
                        .as_ref()
                        .is_some_and(|range| !range.is_empty())
                    && !view.isEditable()
                    && view
                        .window()
                        .is_some_and(|window| window.isKeyWindow() && !has_responder(&window))
                {
                    view.becomeFirstResponder();
                }
                reading.restore(view);
                if anchor.is_some() {
                    view.layoutIfNeeded();
                    reading.align(view);
                }
            }
        } else {
            view.layoutIfNeeded();
            let bottom = (view.contentSize().height - view.bounds().size.height).max(0.);
            view.setContentOffset(CGPoint::new(0., bottom));
        }
    }
}

struct Reading {
    selection: Option<std::ops::Range<usize>>,
    anchor: Option<(usize, f64)>,
    offset: CGPoint,
}

impl Reading {
    fn capture(view: &UITextView, old: &TextSnapshot, next: &TextSnapshot) -> Self {
        let offset = view.contentOffset();
        let start = view.beginningOfDocument();
        let index = |pos: &UITextPosition| {
            usize::try_from(view.offsetFromPosition_toPosition(&start, pos)).ok()
        };
        let selection = view.selectedTextRange().filter(|s| !s.isEmpty());
        let range = selection
            .as_ref()
            .and_then(|s| next.remap_utf16(old, index(&s.start())?..index(&s.end())?));
        let anchor = selection
            .as_ref()
            .and_then(|s| {
                let y = view.caretRectForPosition(&s.start()).origin.y - offset.y;
                (0.0..view.bounds().size.height)
                    .contains(&y)
                    .then_some((range.as_ref()?.start, y))
            })
            .or_else(|| {
                let pos =
                    view.closestPositionToPoint(CGPoint::new(offset.x + 12., offset.y + 8.))?;
                let at = index(&pos)?;
                let mapped = next.remap_utf16(old, at..at)?;
                Some((
                    mapped.start,
                    view.caretRectForPosition(&pos).origin.y - offset.y,
                ))
            });
        Self {
            selection: range,
            anchor,
            offset,
        }
    }

    fn restore(&self, view: &UITextView) {
        let selection = self.selection.as_ref().and_then(|range| {
            let start = position(view, range.start)?;
            let end = position(view, range.end)?;
            view.textRangeFromPosition_toPosition(&start, &end)
        });
        view.setSelectedTextRange(selection.as_deref());
        view.layoutIfNeeded();
        self.align(view);
    }

    fn align(&self, view: &UITextView) {
        let mut offset = self.offset;
        if let Some((at, dy)) = self.anchor {
            if let Some(pos) = position(view, at) {
                offset.y = view.caretRectForPosition(&pos).origin.y - dy;
            }
        }
        Self::set_offset(view, offset);
    }

    fn set_offset(view: &UITextView, mut offset: CGPoint) {
        let bottom = (view.contentSize().height - view.bounds().size.height).max(0.);
        offset.y = offset.y.clamp(0., bottom);
        view.setContentOffset(offset);
    }
}

pub(super) fn follows_end(view: &UITextView, style: Option<&ControlStyle>) -> bool {
    let threshold = if style.is_some_and(|s| s.scroll_to_end.is_some()) {
        24.
    } else {
        1.
    };
    view.contentOffset().y + view.bounds().size.height >= view.contentSize().height - threshold
        && view.selectedTextRange().is_none_or(|s| s.isEmpty())
}

fn layout_snippets(view: &UITextView, text: &TextSnapshot) {
    use objc2::{msg_send, runtime::AnyObject, sel};
    use objc2_foundation::NSObjectProtocol;
    if !text.has_snippets() || !view.respondsToSelector(sel!(textLayoutManager)) {
        return;
    }
    // SAFETY: UITextView provides the optional TextKit 2 manager on iOS 16+.
    // The range belongs to this manager's content and is used on the main thread.
    unsafe {
        let manager: Option<Retained<AnyObject>> = msg_send![view, textLayoutManager];
        let Some(manager) = manager else { return };
        let content: Option<Retained<AnyObject>> = msg_send![&manager, textContentManager];
        let Some(content) = content else { return };
        let range: Retained<AnyObject> = msg_send![&content, documentRange];
        let _: () = msg_send![&manager,ensureLayoutForRange:&*range];
    }
}

pub(super) fn fit_buttons<A>(
    view: &UITextView,
    text: &TextSnapshot,
    actions: &[crate::TextAction<A>],
    previous: &mut std::collections::BTreeSet<usize>,
    layout_changed: bool,
) -> bool {
    if previous.is_empty() && !actions.iter().any(|a| a.button.is_some()) {
        return false;
    }
    let runs = text.suffix_runs(0);
    let source = text.slice(0);
    let compact = |start: usize| {
        let run = runs.get(runs.partition_point(|r| r.utf16.start < start))?;
        let p = run.paragraph?;
        if run.utf16.start != start
            || p.line_height == 0
            || p.before
                .saturating_add(p.line_height)
                .saturating_add(p.after)
                >= 44
            || !source[run.bytes.clone()].trim().is_empty()
            || (run.bytes.start > 0 && !source[..run.bytes.start].ends_with('\n'))
            || (run.bytes.end < source.len() && !source[run.bytes.end..].starts_with('\n'))
        {
            return None;
        }
        Some((run, p))
    };
    let mut active = std::collections::BTreeSet::new();
    for a in actions.iter().filter(|a| a.button.is_some()) {
        if compact(a.utf16.start).is_some_and(|(r, _)| r.utf16 == a.utf16) {
            active.insert(a.utf16.start);
        }
    }
    if active == *previous && (!layout_changed || active.is_empty()) {
        return false;
    }
    let follow = layout_changed && !text.starts_at_top() && follows_end(view, None);
    let reading = (!follow).then(|| Reading::capture(view, text, text));
    let storage = view.textStorage();
    for &start in previous.union(&active) {
        let Some((run, mut p)) = compact(start) else {
            continue;
        };
        if active.contains(&start) {
            let extra = 44 - p.line_height;
            p.before += extra / 2;
            p.after += extra.div_ceil(2);
        }
        super::apple_text::apply_paragraph(
            &storage,
            NSRange::new(start, run.utf16.len()),
            p,
            run.style,
        );
    }
    *previous = active;
    layout_snippets(view, text);
    if let Some(reading) = reading {
        reading.restore(view);
    } else {
        view.layoutIfNeeded();
        let bottom = (view.contentSize().height - view.bounds().size.height).max(0.);
        view.setContentOffset(CGPoint::new(0., bottom));
    }
    true
}

pub(super) fn bubble_scale(p: crate::Paragraph, width: f64) -> f64 {
    let Some(crate::TextDecoration::Background { padding_x, .. }) = p.decoration else {
        return 1.;
    };
    if !p.right_aligned || padding_x == 0 {
        return 1.;
    }
    let room = width - crate::text::least_inset(width, p) - f64::from(p.end_inset) - 44.;
    let limit = 1. + room.max(0.) / (2. * f64::from(padding_x));
    super::text_scale().clamp(1., limit.min(2.2))
}

fn hug(storage: &NSTextStorage, range: NSRange, width: f64, p: crate::Paragraph) {
    if range.length == 0 {
        return;
    }
    let plain: Retained<NSMutableAttributedString> =
        storage.attributedSubstringFromRange(range).mutableCopy();
    let all = NSRange::new(0, plain.length());
    // SAFETY: The range covers the copy just made; the key is UIKit's own.
    unsafe { plain.removeAttribute_range(NSParagraphStyleAttributeName, all) };
    let natural = plain.size().width.ceil();
    let growth = bubble_scale(p, width) - 1.;
    let (dx, dy) = match p.decoration {
        Some(crate::TextDecoration::Background {
            padding_x,
            padding_y,
            ..
        }) => (f64::from(padding_x) * growth, f64::from(padding_y) * growth),
        _ => (0., 0.),
    };
    let head = crate::text::hug_inset(width - 2. * dx, p, natural) + dx;
    // SAFETY: Read the paragraph style attribute at an index inside the storage.
    let current = unsafe {
        storage.attribute_atIndex_effectiveRange(
            NSParagraphStyleAttributeName,
            range.location,
            std::ptr::null_mut(),
        )
    }
    .and_then(|value| value.downcast::<NSParagraphStyle>().ok());
    let Some(current) = current else { return };
    let next: Retained<NSMutableParagraphStyle> = current.mutableCopy();
    next.setAlignment(NSTextAlignment::Left);
    next.setHeadIndent(head);
    next.setFirstLineHeadIndent(head);
    next.setTailIndent(-f64::from(p.end_inset) - dx);
    next.setParagraphSpacingBefore(f64::from(p.before) + dy);
    next.setParagraphSpacing(f64::from(p.after) + dy);
    // SAFETY: The attribute has its declared paragraph style type.
    unsafe { storage.addAttribute_value_range(NSParagraphStyleAttributeName, &next, range) };
}

pub fn document(
    view: &UITextView,
    next: &TextSnapshot,
    shown: &mut Option<TextSnapshot>,
    theme: Option<Theme>,
    restyle: bool,
    rescale: bool,
    style: Option<&ControlStyle>,
) {
    let previous = shown.as_ref().filter(|old| next.same_document(old));
    let preserve = !rescale && restyle && previous.is_some_and(|prev| prev.same_text(next));
    let offset = view.contentOffset();
    let delta = shown.as_ref().filter(|_| !restyle).and_then(|prev| {
        next.appended_since(prev)
            .map(|start| (start, prev.utf16_len()))
    });
    if delta.is_some_and(|(_, units)| units == next.utf16_len()) {
        return;
    }
    let selection = view.selectedTextRange();
    let storage = view.textStorage();
    let follow = follows_end(view, style);
    let reveal_start = next.starts_at_top()
        && previous.is_some_and(|old| next.utf16_len() > old.utf16_len())
        && selection.as_ref().is_none_or(|s| s.isEmpty());
    let reading = previous
        .filter(|_| !preserve && !follow && !reveal_start && delta.is_none())
        .map(|old| Reading::capture(view, old, next));
    let start = if let Some(old) = previous.filter(|_| delta.is_none() && !restyle) {
        let (bytes, units) = next.matching_prefix(old);
        super::apple_text::replace(
            &storage,
            next,
            bytes..next.byte_len(),
            NSRange::new(units, old.utf16_len() - units),
            theme,
        );
        bytes
    } else {
        super::apple_text::update(&storage, next, delta, theme);
        delta.map_or(0, |d| d.0)
    };
    let container = view.textContainer();
    let width = container.size().width - 2. * container.lineFragmentPadding();
    let spans = crate::text::decorated_spans(&next.suffix_runs(start));
    for (range, p) in spans.into_iter().filter(|(_, p)| p.right_aligned) {
        hug(&storage, NSRange::new(range.start, range.len()), width, p);
    }
    if delta.is_none() {
        layout_snippets(view, next);
    }
    if preserve || delta.is_some() {
        view.setSelectedTextRange(selection.as_deref());
    }
    if preserve {
        view.setContentOffset(offset);
    } else if let Some(reading) = reading {
        reading.restore(view);
    } else if delta.is_none() || follow {
        view.layoutIfNeeded();
        let bottom = (view.contentSize().height - view.bounds().size.height).max(0.);
        let y = if delta.is_none() && next.starts_at_top() {
            0.
        } else {
            bottom
        };
        view.setContentOffset(CGPoint::new(0., y));
    }
    *shown = Some(next.clone());
}

use crate::{ControlStyle, Raster};
use objc2_foundation::{NSData, NSString};
use objc2_ui_kit::{
    NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment,
    NSTextStorage, UIButton, UIControlState, UIImage, UIImageRenderingMode, UILabel,
    UISemanticContentAttribute, UIView,
};

pub fn image(raster: Raster) -> Option<Retained<UIImage>> {
    type Images = HashMap<(usize, usize, u8), Retained<UIImage>>;
    thread_local! { static IMAGES: RefCell<Images> = RefCell::default(); }
    let scale = raster.scale.get();
    let key = (raster.png.as_ptr() as usize, raster.png.len(), scale);
    IMAGES.with_borrow_mut(|images| {
        if let Some(image) = images.get(&key) {
            return Some(image.clone());
        }
        let data = NSData::with_bytes(raster.png);
        let image = UIImage::imageWithData_scale(&data, scale.into())?;
        images.insert(key, image.clone());
        Some(image)
    })
}

pub(super) fn surface(view: &UIView, style: &ControlStyle) {
    view.setOpaque(false);
    view.setBackgroundColor(Some(&style.fill.map_or_else(UIColor::clearColor, color)));
    view.layer().setCornerRadius(style.radius.into());
    if let Some(border) = style.border {
        // SAFETY: The color is created and read on the UIKit thread.
        let stroke = unsafe { color(border).CGColor() };
        view.layer().setBorderColor(Some(&stroke));
        view.layer().setBorderWidth(1.);
    } else {
        view.layer().setBorderWidth(0.);
    }
    view.setClipsToBounds(style.radius > 0);
}

pub fn label(
    view: &UILabel,
    name: &NSString,
    rich: Option<&TextSnapshot>,
    style: &ControlStyle,
    theme: Option<Theme>,
) {
    surface(view, style);
    let alignment = if style.centered {
        NSTextAlignment::Center
    } else {
        NSTextAlignment::Left
    };
    view.setNumberOfLines(0);
    view.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    view.setTextAlignment(alignment);
    // SAFETY: The font and ink remain alive through their retaining setters.
    unsafe {
        view.setFont(Some(&font(style.text)));
        view.setTextColor(Some(
            &style
                .text
                .foreground
                .map_or_else(UIColor::labelColor, color),
        ));
    }
    if let Some(text) = rich {
        let storage = NSTextStorage::new();
        super::apple_text::update(&storage, text, None, theme);
        let paragraph = NSMutableParagraphStyle::new();
        paragraph.setAlignment(alignment);
        if let Some(height) = style.line_height {
            paragraph.setMinimumLineHeight(height);
            paragraph.setMaximumLineHeight(height);
            // SAFETY: The live UIFont supplies its natural line height. The
            // numeric offset applies to the entire attributed string.
            unsafe {
                let extra = (height - font(style.text).lineHeight()).max(0.);
                storage.addAttribute_value_range(
                    objc2_ui_kit::NSBaselineOffsetAttributeName,
                    &objc2_foundation::NSNumber::numberWithDouble(extra / 2.),
                    NSRange::new(0, storage.length()),
                );
            }
        }
        // SAFETY: The paragraph style covers the full UTF-16 storage.
        unsafe {
            storage.addAttribute_value_range(
                NSParagraphStyleAttributeName,
                &paragraph,
                NSRange::new(0, storage.length()),
            );
        }
        view.setAttributedText(Some(&storage));
    } else {
        view.setText(Some(name));
    }
}

pub fn button(view: &UIButton, name: &str, style: &ControlStyle) {
    surface(view, style);
    let ink = style
        .text
        .foreground
        .map_or_else(UIColor::labelColor, color);
    let normal = UIControlState::Normal;
    view.setTitleColor_forState(Some(&ink), normal);
    // SAFETY: The label belongs to this button and both setters retain their values.
    unsafe {
        view.setTintColor(Some(&ink));
        if let Some(label) = view.titleLabel() {
            if style.wrap_label {
                label.setNumberOfLines(0);
                label.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
            } else if label.numberOfLines() == 0 {
                label.setNumberOfLines(1);
                label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            }
            label.setFont(Some(&font(style.text)));
        }
    }
    let icon = style.image.and_then(image).map(|mut icon| {
        if let Some(width) = style.svg_size.filter(|v| *v > 0) {
            // SAFETY: The PNG and its retained CGImage are immutable on this thread.
            unsafe {
                if let Some(pixels) = icon.CGImage() {
                    let scale = icon.size().width * icon.scale() / f64::from(width);
                    icon = UIImage::imageWithCGImage_scale_orientation(
                        &pixels,
                        scale,
                        icon.imageOrientation(),
                    );
                }
            }
        }
        icon.imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate)
    });
    view.setImage_forState(icon.as_deref(), normal);
    view.setSemanticContentAttribute(if style.trailing {
        UISemanticContentAttribute::ForceRightToLeft
    } else {
        UISemanticContentAttribute::Unspecified
    });
    use objc2_ui_kit::UIControlContentHorizontalAlignment as Alignment;
    view.setContentHorizontalAlignment(if style.leading {
        Alignment::Leading
    } else {
        Alignment::Center
    });
    let stacked = (style.wrap_label
        && style.leading
        && style
            .trailing_caption
            .as_ref()
            .is_some_and(|(text, _)| !text.is_empty()))
    .then_some(name);
    let text = match (icon, style.trailing) {
        _ if stacked.is_some() => NSString::from_str(""),
        (Some(_), _) if style.icon_only => NSString::from_str(""),
        (None, _) => NSString::from_str(name),
        (_, true) => NSString::from_str(&format!("{name} ")),
        (_, false) => NSString::from_str(&format!(" {name}")),
    };
    view.setTitle_forState(Some(&text), normal);
    let title = inline_title(&text, style, &ink);
    if title.is_some() || view.currentAttributedTitle().is_some() {
        view.setAttributedTitle_forState(title.as_deref().map(|s| s.as_ref()), normal);
    }
    button_detail(view, style, &ink, stacked);
    let caption = view.viewWithTag(102);
    if let Some(value) = &style.leading_caption {
        use objc2::MainThreadOnly;
        use objc2_ui_kit::NSObjectUIAccessibility;
        let caption = caption
            .and_then(|v| v.downcast::<UILabel>().ok())
            .unwrap_or_else(|| {
                let caption = UILabel::new(view.mtm());
                caption.setTag(102);
                caption.setIsAccessibilityElement(false, view.mtm());
                view.addSubview(&caption);
                caption
            });
        let mut frame = view.bounds();
        frame.size.width = (frame.size.width - 64.).max(0.);
        caption.setFrame(frame);
        caption.setText(Some(&NSString::from_str(value)));
        // SAFETY: The UIKit setters retain the font and foreground.
        unsafe {
            caption.setFont(Some(&font(style.text)));
            caption.setTextColor(Some(&ink));
        }
    } else if let Some(caption) = caption {
        caption.removeFromSuperview();
    }
}

fn inline_title(
    text: &NSString,
    style: &ControlStyle,
    ink: &UIColor,
) -> Option<Retained<NSMutableAttributedString>> {
    use objc2::AllocAnyThread;
    use objc2_core_foundation::{CGRect, CGSize};
    use objc2_ui_kit::{
        NSAttachmentAttributeName, NSFontAttributeName, NSForegroundColorAttributeName,
        NSTextAttachment,
    };
    let (png, side) = style.accessory?;
    if style.trailing_caption.is_some() {
        return None;
    }
    let source = text.to_string();
    let (prefix, _) = source.split_once('\u{fffc}')?;
    let icon = image(Raster {
        png,
        scale: std::num::NonZeroU8::MIN,
    })?;
    let face = font(style.text);
    let side = f64::from(side);
    let attachment = NSTextAttachment::new();
    attachment.setImage(Some(&icon.imageWithTintColor(ink)));
    let title = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), text);
    let range = NSRange::new(0, text.length());
    let marker = NSRange::new(prefix.encode_utf16().count(), 1);
    // SAFETY: The marker and the full UTF-16 range belong to this title. UIKit retains the typed attributes.
    unsafe {
        attachment.setBounds(CGRect::new(
            CGPoint::new(0., (face.capHeight() - side) / 2.),
            CGSize::new(side, side),
        ));
        title.addAttribute_value_range(NSFontAttributeName, &face, range);
        title.addAttribute_value_range(NSForegroundColorAttributeName, ink, range);
        title.addAttribute_value_range(NSAttachmentAttributeName, &attachment, marker);
        if style.centered && style.wrap_label {
            let paragraph = NSMutableParagraphStyle::new();
            paragraph.setAlignment(NSTextAlignment::Center);
            paragraph.setParagraphSpacing(5.);
            title.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
        }
    }
    Some(title)
}

fn button_detail(view: &UIButton, style: &ControlStyle, ink: &UIColor, stacked: Option<&str>) {
    use objc2::MainThreadOnly;
    use objc2_core_foundation::{CGRect, CGSize};
    use objc2_ui_kit::{NSObjectUIAccessibility, UIImageView};

    let Some((text, face)) = &style.trailing_caption else {
        if let Some(old) = view.viewWithTag(103) {
            old.removeFromSuperview();
            if let Some(mark) = view.viewWithTag(104) {
                mark.removeFromSuperview();
            }
        }
        return;
    };
    let mtm = view.mtm();
    let caption = view
        .viewWithTag(103)
        .and_then(|v| v.downcast::<UILabel>().ok())
        .unwrap_or_else(|| {
            let label = UILabel::new(mtm);
            label.setTag(103);
            label.setIsAccessibilityElement(false, mtm);
            label.setUserInteractionEnabled(false);
            view.addSubview(&label);
            label
        });
    let mark = view
        .viewWithTag(104)
        .and_then(|v| v.downcast::<UIImageView>().ok())
        .unwrap_or_else(|| {
            let image = UIImageView::new(mtm);
            image.setTag(104);
            image.setIsAccessibilityElement(false, mtm);
            image.setUserInteractionEnabled(false);
            view.addSubview(&image);
            image
        });
    let bounds = view.bounds();
    let icon = style.accessory.and_then(|(png, side)| {
        image(Raster {
            png,
            scale: std::num::NonZeroU8::MIN,
        })
        .map(|i| {
            (
                i.imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate),
                f64::from(side),
            )
        })
    });
    let detail_ink = face.foreground.map(color);
    let detail_ink = detail_ink.as_deref().unwrap_or(ink);
    // SAFETY: The UIKit views retain their main-thread color and font objects.
    unsafe {
        caption.setTextColor(Some(detail_ink));
        caption.setFont(Some(&font(*face)));
        mark.setTintColor(Some(detail_ink));
    }
    let size = bounds.size;
    let mut end = size.width;
    let has_icon = icon.is_some();
    if let Some((image, side)) = icon {
        mark.setImage(Some(&image));
        mark.setFrame(CGRect::new(
            CGPoint::new(end - side, (size.height - side) / 2.),
            CGSize::new(side, side),
        ));
        end -= side + 8.;
    }
    let leading = view.imageView().map_or(0., |i| i.sizeThatFits(size).width);
    if let Some(name) = stacked {
        use objc2::AllocAnyThread;
        use objc2_ui_kit::{NSFontAttributeName, NSForegroundColorAttributeName};
        let left = leading + f64::from(style.svg_spacing);
        let string = NSString::from_str(&format!("{name}\n{text}"));
        let title =
            NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &string);
        let range = NSRange::new(0, name.encode_utf16().count());
        let paragraph = NSMutableParagraphStyle::new();
        paragraph.setParagraphSpacing(f64::from(style.text.size) * 0.35);
        // SAFETY: The title prefix is measured in UTF-16 and the full
        // range belongs to the composed label. UIKit retains the attributes.
        unsafe {
            title.addAttribute_value_range(NSFontAttributeName, &font(style.text), range);
            title.addAttribute_value_range(NSForegroundColorAttributeName, ink, range);
            title.addAttribute_value_range(
                NSParagraphStyleAttributeName,
                &paragraph,
                NSRange::new(0, title.length()),
            );
        }
        caption.setTextAlignment(NSTextAlignment::Left);
        caption.setNumberOfLines(0);
        caption.setFrame(CGRect::new(
            CGPoint::new(left, 0.),
            CGSize::new((end - left).max(0.), size.height),
        ));
        caption.setAttributedText(Some(&title));
        mark.setHidden(!has_icon);
        return;
    }
    caption.setNumberOfLines(1);
    caption.setText(Some(&NSString::from_str(text)));
    caption.setTextAlignment(NSTextAlignment::Right);
    let title = view.titleLabel().map_or(0., |l| l.sizeThatFits(size).width);
    let left = title + leading + 8.;
    caption.setFrame(CGRect::new(
        CGPoint::new(left, 0.),
        CGSize::new((end - left).max(0.), size.height),
    ));
    mark.setHidden(!has_icon || left > end);
}
