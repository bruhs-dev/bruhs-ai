use super::style::color;
use crate::{Paragraph, Rgb, TextDecoration};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSBackgroundColorAttributeName, NSBezierPath, NSFont,
    NSFontAttributeName, NSKernAttributeName, NSLayoutManager, NSMutableParagraphStyle,
    NSParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment, NSTextContainer,
    NSTextStorage, NSTextView,
};
use objc2_foundation::{
    NSMutableAttributedString, NSMutableCopying, NSNumber, NSPoint, NSRange, NSRect, NSSize,
    NSString,
};

const KEY: &str = "PeelDecoration";
const CHIP: &str = "PeelChip";
const WINDOW: usize = 1 << 16;

fn key() -> Retained<NSString> {
    NSString::from_str(KEY)
}

fn hex(Rgb(r, g, b): Rgb) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Fill {
        color: Rgb,
        radius: f64,
        padding: (f64, f64),
        border: Option<Rgb>,
        inset: f64,
        end_inset: f64,
        percent: f64,
        right: bool,
        header: f64,
    },
    Rule {
        color: Rgb,
        gap: f64,
    },
    Disclosure {
        color: Rgb,
        gap: f64,
        size: f64,
        open: bool,
    },
    Icon {
        index: usize,
        size: u16,
        gap: f64,
    },
    Image {
        index: u32,
        height: f64,
        gap: f64,
        fill: Option<Rgb>,
        inset: f64,
        end_inset: f64,
    },
}

thread_local! {
    static ICONS: std::cell::RefCell<Vec<&'static [u8]>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn icon_index(svg: &'static [u8]) -> usize {
    ICONS.with_borrow_mut(|icons| {
        icons
            .iter()
            .position(|known| std::ptr::eq(*known, svg))
            .unwrap_or_else(|| {
                icons.push(svg);
                icons.len() - 1
            })
    })
}

fn icon_image(index: usize, size: u16) -> Option<Retained<objc2_app_kit::NSImage>> {
    let bytes = ICONS.with_borrow(|icons| icons.get(index).copied())?;
    super::style::svg(bytes, false, size, 0, 0)
}

fn encode(layout: &Paragraph) -> Option<String> {
    Some(match layout.decoration? {
        TextDecoration::Background {
            color,
            radius,
            padding_x,
            padding_y,
            border,
        } => format!(
            "b,{},{radius},{padding_x},{padding_y},{},{},{},{},{},{}",
            hex(color),
            border.map_or(-1, |c| i64::from(hex(c))),
            layout.inset,
            layout.end_inset,
            layout.inset_percent,
            u8::from(layout.right_aligned),
            layout.header_height,
        ),
        TextDecoration::Rule { color, gap } => format!("r,{},{gap}", hex(color)),
        TextDecoration::Disclosure {
            color,
            gap,
            size,
            open,
        } => format!("d,{},{gap},{size},{}", hex(color), u8::from(open)),
        TextDecoration::Icon { svg, size, gap } => format!("i,{},{size},{gap}", icon_index(svg)),
        TextDecoration::Image {
            image,
            height,
            gap,
            fill,
        } => format!(
            "m,{},{height},{gap},{},{},{}",
            image.index(),
            fill.map_or(-1, |c| i64::from(hex(c))),
            layout.inset,
            layout.end_inset,
        ),
    })
}

fn decode(value: &str) -> Option<Shape> {
    let mut parts = value.split(',');
    let kind = parts.next()?;
    let mut number = || parts.next()?.parse::<i64>().ok();
    let rgb = |value: i64| {
        let [_, r, g, b] = u32::try_from(value).ok()?.to_be_bytes();
        Some(Rgb(r, g, b))
    };
    let float = |value: i64| f64::from(i32::try_from(value).unwrap_or(0));
    match kind {
        "b" => {
            let color = rgb(number()?)?;
            let radius = float(number()?);
            let padding = (float(number()?), float(number()?));
            let border = rgb(number()?);
            let inset = float(number()?);
            let end_inset = float(number()?);
            let percent = float(number()?);
            let right = number()? == 1;
            Some(Shape::Fill {
                color,
                radius,
                padding,
                border,
                inset,
                end_inset,
                percent,
                right,
                header: float(number()?),
            })
        }
        "r" => {
            let color = rgb(number()?)?;
            let gap = float(number()?);
            Some(Shape::Rule { color, gap })
        }
        "d" => {
            let color = rgb(number()?)?;
            let gap = float(number()?);
            let size = float(number()?);
            let open = number()? == 1;
            Some(Shape::Disclosure {
                color,
                gap,
                size,
                open,
            })
        }
        "i" => {
            let index = usize::try_from(number()?).ok()?;
            let size = u16::try_from(number()?).ok()?;
            let gap = float(number()?);
            Some(Shape::Icon { index, size, gap })
        }
        "m" => {
            let index = u32::try_from(number()?).ok()?;
            let height = float(number()?);
            let gap = float(number()?);
            let fill = rgb(number()?);
            let inset = float(number()?);
            let end_inset = float(number()?);
            Some(Shape::Image {
                index,
                height,
                gap,
                fill,
                inset,
                end_inset,
            })
        }
        _ => None,
    }
}

pub(super) fn mark(storage: &NSTextStorage, range: NSRange, layout: &Paragraph) {
    let Some(value) = encode(layout) else { return };
    // SAFETY: A private string attribute on a range just inserted in this storage.
    unsafe {
        storage.addAttribute_value_range(&key(), &NSString::from_str(&value), range);
    }
}

pub(super) fn kern_and_mark_padded_run(
    storage: &NSTextStorage,
    range: NSRange,
    fill: Rgb,
    padding: u16,
) {
    if range.length == 0 {
        return;
    }
    let text = storage.string();
    let kern = NSNumber::new_f64(f64::from(padding));
    let last = text.rangeOfComposedCharacterSequenceAtIndex(range.location + range.length - 1);
    let value = NSString::from_str(&format!("{},{padding}", hex(fill)));
    // SAFETY: Standard and private attributes with their declared value
    // types, on ranges inside the storage being edited on this thread.
    unsafe {
        storage.removeAttribute_range(NSBackgroundColorAttributeName, range);
        storage.addAttribute_value_range(&NSString::from_str(CHIP), &value, range);
        storage.addAttribute_value_range(NSKernAttributeName, &kern, last);
    }
    if range.location == 0 {
        return;
    }
    let before = text.rangeOfComposedCharacterSequenceAtIndex(range.location - 1);
    if text.characterAtIndex(before.location) != u16::from(b'\n') {
        // SAFETY: The preceding character lies inside the same storage.
        unsafe { storage.addAttribute_value_range(NSKernAttributeName, &kern, before) };
    }
}

fn chips(storage: &NSTextStorage, within: NSRange) -> Vec<(NSRange, Rgb, f64)> {
    let name = NSString::from_str(CHIP);
    let end = within.location + within.length;
    let mut at = within.location;
    let mut found = Vec::new();
    while at < end {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let value = unsafe {
            storage.attribute_atIndex_longestEffectiveRange_inRange(&name, at, &mut range, within)
        };
        if let Some(value) = value.and_then(|v| v.downcast::<NSString>().ok()) {
            let value = value.to_string();
            let mut parts = value.split(',').map(str::parse::<u32>);
            if let (Some(Ok(fill)), Some(Ok(padding))) = (parts.next(), parts.next()) {
                let [_, r, g, b] = fill.to_be_bytes();
                found.push((range, Rgb(r, g, b), f64::from(padding)));
            }
        }
        at = (range.location + range.length).max(at + 1);
    }
    found
}

fn runs(storage: &NSTextStorage, within: NSRange) -> Vec<(NSRange, Shape)> {
    let name = key();
    let end = within.location + within.length;
    let mut at = within.location;
    let mut found = Vec::new();
    while at < end {
        let mut range = NSRange::new(0, 0);
        // SAFETY: The index lies inside the storage and the range outlives the call.
        let value = unsafe {
            storage.attribute_atIndex_longestEffectiveRange_inRange(&name, at, &mut range, within)
        };
        if let Some(shape) = value
            .and_then(|v| v.downcast::<NSString>().ok())
            .and_then(|v| decode(&v.to_string()))
        {
            found.push((range, shape));
        }
        at = (range.location + range.length).max(at + 1);
    }
    found
}

fn content(storage: &NSTextStorage, range: NSRange) -> NSRange {
    let text = storage.string();
    let mut length = range.length;
    while length > 0 && text.characterAtIndex(range.location + length - 1) == u16::from(b'\n') {
        length -= 1;
    }
    NSRange::new(range.location, length)
}

struct Geometry<'a> {
    storage: &'a NSTextStorage,
    layout: &'a NSLayoutManager,
    container: &'a NSTextContainer,
    origin: NSPoint,
}

impl Geometry<'_> {
    fn lines(&self, chars: NSRange) -> Option<(NSRect, NSRect, NSRect, NSRect)> {
        if chars.length == 0 {
            return None;
        }
        // SAFETY: A null actual-range pointer is allowed; the range is in bounds.
        let glyphs = unsafe {
            self.layout
                .glyphRangeForCharacterRange_actualCharacterRange(chars, std::ptr::null_mut())
        };
        if glyphs.length == 0 {
            return None;
        }
        // SAFETY: Both glyph indices are inside the laid-out glyph range.
        let (first, last) = unsafe {
            (
                self.layout.lineFragmentRectForGlyphAtIndex_effectiveRange(
                    glyphs.location,
                    std::ptr::null_mut(),
                ),
                self.layout.lineFragmentRectForGlyphAtIndex_effectiveRange(
                    glyphs.location + glyphs.length - 1,
                    std::ptr::null_mut(),
                ),
            )
        };
        let bounds = self
            .layout
            .boundingRectForGlyphRange_inTextContainer(glyphs, self.container);
        // SAFETY: The last glyph index is inside the laid-out glyph range.
        let used = unsafe {
            self.layout
                .lineFragmentUsedRectForGlyphAtIndex_effectiveRange(
                    glyphs.location + glyphs.length - 1,
                    std::ptr::null_mut(),
                )
        };
        Some((first, last, bounds, used))
    }

    fn chip(&self, chars: NSRange, padding: f64) -> Vec<NSRect> {
        // SAFETY: A null actual-range pointer is allowed; the range is in bounds.
        let glyphs = unsafe {
            self.layout
                .glyphRangeForCharacterRange_actualCharacterRange(chars, std::ptr::null_mut())
        };
        let end = glyphs.location + glyphs.length;
        let mut at = glyphs.location;
        let mut found = Vec::new();
        while at < end {
            let mut line = NSRange::new(0, 0);
            // SAFETY: The glyph index is laid out and the out range outlives the call.
            let fragment = unsafe {
                self.layout
                    .lineFragmentRectForGlyphAtIndex_effectiveRange(at, &mut line)
            };
            let line_end = line.location + line.length;
            let stop = end.min(line_end);
            if stop <= at {
                break;
            }
            let lead = if at == glyphs.location && at != line.location {
                padding
            } else {
                0.
            };
            let left = self.layout.locationForGlyphAtIndex(at).x - lead;
            let right = if stop < line_end {
                self.layout.locationForGlyphAtIndex(stop).x
            } else {
                let tail = self.layout.boundingRectForGlyphRange_inTextContainer(
                    NSRange::new(at, stop - at),
                    self.container,
                );
                tail.origin.x + tail.size.width - fragment.origin.x
                    + if stop == end { padding } else { 0. }
            };
            found.push(NSRect::new(
                NSPoint::new(
                    self.origin.x + fragment.origin.x + left,
                    self.origin.y + fragment.origin.y,
                ),
                NSSize::new((right - left).max(0.), fragment.size.height),
            ));
            at = stop;
        }
        found
    }

    fn cap_middle(&self, chars: NSRange, line: NSRect) -> Option<f64> {
        self.cap_middle_at(chars.location + chars.length.checked_sub(1)?, line)
    }

    fn cap_middle_at(&self, at: usize, line: NSRect) -> Option<f64> {
        // SAFETY: Read the font attribute at an index inside the storage.
        let font = unsafe {
            self.storage.attribute_atIndex_effectiveRange(
                NSFontAttributeName,
                at,
                std::ptr::null_mut(),
            )
        }?
        .downcast::<NSFont>()
        .ok()?;
        let glyph = self.layout.glyphIndexForCharacterAtIndex(at);
        let baseline = line.origin.y + self.layout.locationForGlyphAtIndex(glyph).y;
        Some(baseline - font.capHeight() * 0.5)
    }

    fn rect(&self, shape: Shape, chars: NSRange) -> Option<(NSRect, f64)> {
        let (first, last, bounds, used) = self.lines(chars)?;
        let padding = self.container.lineFragmentPadding();
        let width = self.container.size().width;
        let (x, y, w, h, radius) = match shape {
            Shape::Fill {
                radius,
                padding: (px, py),
                inset,
                end_inset,
                percent,
                right,
                header,
                ..
            } => {
                let inset = inset + (width - 2. * padding) * percent / 100.;
                let left = if right {
                    padding + head_indent(self.storage, chars.location).max(inset) - px
                } else {
                    padding + inset - px
                };
                let end = width - padding - end_inset + px;
                let before = style_at(self.storage, chars.location)
                    .map_or(0., |style| style.paragraphSpacingBefore());
                let top = first.origin.y + (before - header).max(0.) - py;
                let bottom = last.origin.y + last.size.height + py;
                (left, top, end - left, bottom - top, radius)
            }
            Shape::Rule { gap, .. } => {
                let left = bounds.origin.x + bounds.size.width + gap;
                let y = (last.origin.y + last.size.height * 0.5).round();
                (left, y, width - padding - left, 1., 0.)
            }
            Shape::Disclosure { gap, size, .. } => {
                let left = bounds.origin.x + bounds.size.width + gap;
                let middle = self
                    .cap_middle(chars, last)
                    .unwrap_or(used.origin.y + used.size.height * 0.5);
                (left, middle - size * 0.5, size, size, 0.)
            }
            Shape::Icon { size, gap, .. } => {
                let size = f64::from(size);
                let before = style_at(self.storage, chars.location)
                    .map_or(0., |style| style.paragraphSpacingBefore());
                let left = padding + head_indent(self.storage, chars.location) - gap - size;
                let middle = self
                    .cap_middle_at(chars.location, first)
                    .unwrap_or(first.origin.y + before + (first.size.height - before) * 0.5);
                (left, middle - size * 0.5, size, size, 0.)
            }
            Shape::Image {
                height,
                gap,
                inset,
                end_inset,
                ..
            } => {
                let left = padding + inset;
                let top = used.origin.y + used.size.height + gap;
                (left, top, width - padding - end_inset - left, height, 6.)
            }
        };
        (w > 0. && h > 0.).then(|| {
            (
                NSRect::new(
                    NSPoint::new(self.origin.x + x, self.origin.y + y),
                    NSSize::new(w, h),
                ),
                radius,
            )
        })
    }
}

fn style_at(storage: &NSTextStorage, at: usize) -> Option<Retained<NSParagraphStyle>> {
    // SAFETY: Read the paragraph style attribute at an index inside the storage.
    unsafe {
        storage.attribute_atIndex_effectiveRange(
            NSParagraphStyleAttributeName,
            at,
            std::ptr::null_mut(),
        )
    }
    .and_then(|value| value.downcast::<NSParagraphStyle>().ok())
}

pub(super) fn icon_line_end(view: &NSTextView, at: usize) -> Option<f64> {
    // SAFETY: The document owns this storage while placing its actions on the AppKit thread.
    let storage = unsafe { view.textStorage() }?;
    if at >= storage.length() {
        return None;
    }
    let (_, shape) = runs(&storage, NSRange::new(at, 1)).pop()?;
    if !matches!(shape, Shape::Icon { .. }) {
        return None;
    }
    Some(style_at(&storage, at)?.tailIndent())
}

fn head_indent(storage: &NSTextStorage, at: usize) -> f64 {
    style_at(storage, at).map_or(0., |style| style.firstLineHeadIndent())
}

fn intersects(a: NSRect, b: NSRect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

#[cfg(feature = "webview")]
pub(super) fn media_frame(view: &NSTextView, anchor: &crate::MediaAnchor) -> Option<NSRect> {
    // SAFETY: The attached view owns the layout manager, container and storage on this thread.
    let (layout, container, storage) = unsafe {
        (
            view.layoutManager()?,
            view.textContainer()?,
            view.textStorage()?,
        )
    };
    if anchor.utf16.end > storage.length() {
        return None;
    }
    let geometry = Geometry {
        storage: &storage,
        layout: &layout,
        container: &container,
        origin: view.textContainerOrigin(),
    };
    let range = NSRange::new(anchor.utf16.start, anchor.utf16.len());
    let (_, _, _, used) = geometry.lines(range)?;
    let padding = container.lineFragmentPadding();
    let left = padding + f64::from(anchor.inset);
    let width = container.size().width - padding - f64::from(anchor.end_inset) - left;
    let top = used.origin.y + used.size.height + f64::from(anchor.media.gap);
    (width > 0.).then(|| {
        NSRect::new(
            NSPoint::new(geometry.origin.x + left, geometry.origin.y + top),
            NSSize::new(width, f64::from(anchor.media.height)),
        )
    })
}

pub(super) fn draw(view: &NSTextView, dirty: NSRect) {
    // SAFETY: The attached view owns its text system and draws on the main thread.
    let (Some(layout), Some(container), Some(storage)) = (unsafe {
        (
            view.layoutManager(),
            view.textContainer(),
            view.textStorage(),
        )
    }) else {
        return;
    };
    let length = storage.length();
    if length == 0 {
        return;
    }
    let origin = view.textContainerOrigin();
    let local = NSRect::new(
        NSPoint::new(dirty.origin.x - origin.x, dirty.origin.y - origin.y),
        dirty.size,
    );
    let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(local, &container);
    // SAFETY: A null actual-range pointer is allowed for this glyph range.
    let visible = unsafe {
        layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut())
    };
    let start = visible.location.saturating_sub(WINDOW);
    let end = (visible.location + visible.length + WINDOW).min(length);
    let start_line = visible.location.saturating_sub(1).max(start);
    let geometry = Geometry {
        storage: &storage,
        layout: &layout,
        container: &container,
        origin,
    };
    for (range, shape) in runs(&storage, NSRange::new(start, end - start)) {
        if range.location + range.length < start_line {
            continue;
        }
        if let Shape::Image { index, fill, .. } = shape {
            let Some((rect, radius)) = geometry.rect(shape, content(&storage, range)) else {
                continue;
            };
            if intersects(rect, dirty) {
                draw_image(index, fill, rect, radius);
            }
            continue;
        }
        if let Shape::Icon { index, size, .. } = shape {
            for line in paragraphs(&storage, content(&storage, range)) {
                let Some((rect, _)) = geometry.rect(shape, line) else {
                    continue;
                };
                if intersects(rect, dirty) {
                    draw_icon(index, size, rect);
                }
            }
            continue;
        }
        let Some((rect, radius)) = geometry.rect(shape, content(&storage, range)) else {
            continue;
        };
        if !intersects(rect, dirty) {
            continue;
        }
        let (ink, border) = match shape {
            Shape::Fill { color, border, .. } => (color, border),
            Shape::Rule { color, .. } => (color, None),
            Shape::Disclosure { color, open, .. } => {
                stroke_lucide_chevron(rect, color, open);
                continue;
            }
            Shape::Icon { .. } | Shape::Image { .. } => continue,
        };
        color(ink).setFill();
        if radius > 0. {
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        } else {
            NSBezierPath::fillRect(rect);
        }
        if let Some(border) = border {
            let inner = NSRect::new(
                NSPoint::new(rect.origin.x + 0.5, rect.origin.y + 0.5),
                NSSize::new(rect.size.width - 1., rect.size.height - 1.),
            );
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                inner,
                (radius - 0.5).max(0.),
                (radius - 0.5).max(0.),
            );
            path.setLineWidth(1.);
            color(border).setStroke();
            path.stroke();
        }
    }
    for (range, fill, padding) in chips(&storage, NSRange::new(start, end - start)) {
        if range.location + range.length < start_line {
            continue;
        }
        color(fill).setFill();
        for rect in geometry.chip(range, padding) {
            if intersects(rect, dirty) {
                NSBezierPath::fillRect(rect);
            }
        }
    }
}

fn paragraphs(storage: &NSTextStorage, range: NSRange) -> Vec<NSRange> {
    let text = storage.string();
    let end = range.location + range.length;
    let mut found = Vec::new();
    let mut start = range.location;
    for at in range.location..end {
        if text.characterAtIndex(at) == u16::from(b'\n') {
            if at > start {
                found.push(NSRange::new(start, at - start));
            }
            start = at + 1;
        }
    }
    if end > start {
        found.push(NSRange::new(start, end - start));
    }
    found
}

fn draw_icon(index: usize, size: u16, rect: NSRect) {
    let Some(image) = icon_image(index, size) else {
        return;
    };
    // SAFETY: Drawing takes place within the text view's flipped context.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            rect,
            NSRect::default(),
            objc2_app_kit::NSCompositingOperation::SourceOver,
            1.,
            true,
            None,
        );
    }
}

thread_local! {
    static PICTURES: std::cell::RefCell<std::collections::HashMap<u32, Option<Retained<objc2_app_kit::NSImage>>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(super) fn picture(index: u32) -> Option<Retained<objc2_app_kit::NSImage>> {
    PICTURES.with_borrow_mut(|pictures| {
        if let Some(known) = pictures.get(&index) {
            return known.clone();
        }
        pictures.retain(|known, _| crate::DocumentImage::from_index(*known).is_some());
        let decoded = crate::DocumentImage::from_index(index)
            .and_then(crate::DocumentImage::bytes)
            .and_then(|bytes| {
                let data = objc2_foundation::NSData::with_bytes(&bytes);
                use objc2::AllocAnyThread;
                objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &data)
            });
        pictures.insert(index, decoded.clone());
        decoded
    })
}

fn fitted(image: NSSize, frame: NSRect) -> Option<NSRect> {
    if image.width <= 0. || image.height <= 0. {
        return None;
    }
    let scale = (frame.size.width / image.width).min(frame.size.height / image.height);
    let size = NSSize::new(image.width * scale, image.height * scale);
    Some(NSRect::new(
        NSPoint::new(
            frame.origin.x + (frame.size.width - size.width) * 0.5,
            frame.origin.y + (frame.size.height - size.height) * 0.5,
        ),
        size,
    ))
}

fn draw_image(index: u32, fill: Option<Rgb>, rect: NSRect, radius: f64) {
    if let Some(fill) = fill {
        color(fill).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
    }
    let Some(image) = picture(index) else {
        return;
    };
    let Some(target) = fitted(image.size(), rect) else {
        return;
    };
    // SAFETY: Drawing takes place within the text view's flipped context.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            target,
            NSRect::default(),
            objc2_app_kit::NSCompositingOperation::SourceOver,
            1.,
            true,
            None,
        );
    }
}

fn stroke_lucide_chevron(rect: NSRect, ink: Rgb, open: bool) {
    let unit = rect.size.width / 24.;
    let at = |x: f64, y: f64| {
        let (x, y) = if open { (24. - y, x) } else { (x, y) };
        NSPoint::new(rect.origin.x + x * unit, rect.origin.y + y * unit)
    };
    let path = NSBezierPath::bezierPath();
    path.moveToPoint(at(9., 6.));
    path.lineToPoint(at(15., 12.));
    path.lineToPoint(at(9., 18.));
    path.setLineWidth(2. * unit);
    path.setLineCapStyle(objc2_app_kit::NSLineCapStyle::Round);
    path.setLineJoinStyle(objc2_app_kit::NSLineJoinStyle::Round);
    color(ink).setStroke();
    path.stroke();
}

fn natural(storage: &NSTextStorage, text: NSRange) -> f64 {
    let plain: Retained<NSMutableAttributedString> =
        storage.attributedSubstringFromRange(text).mutableCopy();
    let all = NSRange::new(0, plain.length());
    // SAFETY: The range covers the copy just made; the key is AppKit's own.
    unsafe { plain.removeAttribute_range(NSParagraphStyleAttributeName, all) };
    plain.size().width.ceil()
}

pub(super) fn fit(view: &NSTextView, from: usize) -> bool {
    // SAFETY: The attached view owns its text system on the main thread.
    let (Some(container), Some(storage)) = (unsafe { (view.textContainer(), view.textStorage()) })
    else {
        return false;
    };
    let length = storage.length();
    if from >= length {
        return false;
    }
    let width = container.size().width - 2. * container.lineFragmentPadding();
    let mut changed = false;
    for (range, shape) in runs(&storage, NSRange::new(from, length - from)) {
        let Shape::Fill {
            right: true,
            inset,
            end_inset,
            percent,
            ..
        } = shape
        else {
            continue;
        };
        let text = content(&storage, range);
        if text.length == 0 {
            continue;
        }
        let room = width - end_inset - natural(&storage, text);
        let head = room.max(inset + width * percent / 100.);
        let Some(current) = style_at(&storage, text.location) else {
            continue;
        };
        if current.alignment() == NSTextAlignment::Left
            && current.headIndent() == head
            && current.firstLineHeadIndent() == head
        {
            continue;
        }
        let next: Retained<NSMutableParagraphStyle> = current.mutableCopy();
        next.setAlignment(NSTextAlignment::Left);
        next.setHeadIndent(head);
        next.setFirstLineHeadIndent(head);
        if !changed {
            storage.beginEditing();
            changed = true;
        }
        // SAFETY: The attribute has its declared paragraph style type.
        unsafe { storage.addAttribute_value_range(NSParagraphStyleAttributeName, &next, range) };
    }
    if changed {
        storage.endEditing();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorations_round_trip_through_the_storage_attribute() {
        let layout = Paragraph {
            right_aligned: true,
            inset: 40,
            end_inset: 12,
            inset_percent: 15,
            decoration: Some(TextDecoration::Background {
                color: Rgb(47, 41, 34),
                radius: 14,
                padding_x: 12,
                padding_y: 8,
                border: Some(Rgb(1, 2, 3)),
            }),
            ..Paragraph::default()
        };
        assert_eq!(
            decode(&encode(&layout).unwrap()),
            Some(Shape::Fill {
                color: Rgb(47, 41, 34),
                radius: 14.,
                padding: (12., 8.),
                border: Some(Rgb(1, 2, 3)),
                inset: 40.,
                end_inset: 12.,
                percent: 15.,
                right: true,
                header: 0.,
            })
        );
        let rule = Paragraph {
            decoration: Some(TextDecoration::Rule {
                color: Rgb(9, 8, 7),
                gap: 12,
            }),
            ..Paragraph::default()
        };
        assert_eq!(
            decode(&encode(&rule).unwrap()),
            Some(Shape::Rule {
                color: Rgb(9, 8, 7),
                gap: 12.
            })
        );
        let fold = Paragraph {
            decoration: Some(TextDecoration::Disclosure {
                color: Rgb(4, 5, 6),
                gap: 4,
                size: 12,
                open: true,
            }),
            ..Paragraph::default()
        };
        assert_eq!(
            decode(&encode(&fold).unwrap()),
            Some(Shape::Disclosure {
                color: Rgb(4, 5, 6),
                gap: 4.,
                size: 12.,
                open: true,
            })
        );
        static SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'/>";
        let icon = Paragraph {
            decoration: Some(TextDecoration::Icon {
                svg: SVG,
                size: 14,
                gap: 11,
            }),
            ..Paragraph::default()
        };
        let encoded = encode(&icon).unwrap();
        assert_eq!(encode(&icon).unwrap(), encoded, "one registry slot per SVG");
        let Some(Shape::Icon { index, size, gap }) = decode(&encoded) else {
            panic!("icon round trip")
        };
        assert_eq!((size, gap), (14, 11.));
        assert!(ICONS.with_borrow(|icons| std::ptr::eq(icons[index], SVG)));
        assert_eq!(encode(&Paragraph::default()), None);
    }

    #[test]
    fn images_round_trip_and_fit_their_box_like_object_fit_contain() {
        let image =
            crate::DocumentImage::new(std::sync::Arc::from(&b"macos-image"[..])).expect("image");
        let layout = Paragraph {
            inset: 4,
            end_inset: 8,
            decoration: Some(TextDecoration::Image {
                image,
                height: 360,
                gap: 6,
                fill: Some(Rgb(1, 2, 3)),
            }),
            ..Paragraph::default()
        };
        assert_eq!(
            decode(&encode(&layout).unwrap()),
            Some(Shape::Image {
                index: image.index(),
                height: 360.,
                gap: 6.,
                fill: Some(Rgb(1, 2, 3)),
                inset: 4.,
                end_inset: 8.,
            })
        );
        let frame = NSRect::new(NSPoint::new(10., 20.), NSSize::new(400., 360.));
        let wide = fitted(NSSize::new(800., 400.), frame).expect("wide");
        assert_eq!(
            (
                wide.origin.x,
                wide.origin.y,
                wide.size.width,
                wide.size.height
            ),
            (10., 100., 400., 200.)
        );
        let small = fitted(NSSize::new(100., 50.), frame).expect("small");
        assert_eq!(
            (
                small.origin.x,
                small.origin.y,
                small.size.width,
                small.size.height
            ),
            (10., 100., 400., 200.)
        );
        let tall = fitted(NSSize::new(10., 40.), frame).expect("tall");
        assert_eq!(
            (
                tall.origin.x,
                tall.origin.y,
                tall.size.width,
                tall.size.height
            ),
            (165., 20., 90., 360.)
        );
        assert!(fitted(NSSize::new(0., 10.), frame).is_none());
    }
}
