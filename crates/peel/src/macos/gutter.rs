use super::document::outline;
use super::style::{color, font};
use crate::LineNumbers;
use objc2::{define_class, msg_send, rc::Retained, AllocAnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSAutoresizingMaskOptions, NSBackgroundColorAttributeName,
    NSBaselineOffsetAttributeName, NSBezierPath, NSColor, NSFontAttributeName,
    NSForegroundColorAttributeName, NSKernAttributeName, NSMutableParagraphStyle, NSParagraphStyle,
    NSParagraphStyleAttributeName, NSTextContainer, NSTextStorage, NSTextView, NSView,
};
use objc2_foundation::{
    NSMutableAttributedString, NSNumber, NSPoint, NSRange, NSRect, NSSize, NSString,
};
use std::{cell::Cell, rc::Rc};

struct Divider {
    range: NSRange,
    width: f64,
    height: f64,
}

pub(super) struct Layout {
    numbers: Rc<LineNumbers>,
    outline: Cell<Option<outline::Outline>>,
    dividers: Vec<Divider>,
    available: Cell<Option<f64>>,
    measured: Cell<Option<f64>>,
    spacing: f64,
}

define_class!(
    // SAFETY: AppKit owns the parent text view and calls the drawing
    // methods on the main thread. The immutable index lives with this view.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelLineNumbers"]
    #[ivars=Layout]
    pub(super) struct Gutter;
    impl Gutter {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }

        #[unsafe(method(hitTest:))]
        fn hit(&self, _point: NSPoint) -> *mut NSView { std::ptr::null_mut() }

        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            // SAFETY: Installed only as a direct child of the document.
            let Some(view) = (unsafe { self.superview() }).and_then(|v|v.downcast::<NSTextView>().ok()) else { return };
            self.paint(&view, dirty);
            if let Some(item) = self.ivars().outline.get() {
                outline::draw(&view, item);
            }
        }
    }
);

impl Gutter {
    pub(super) fn set_outline(&self, item: Option<outline::Outline>) {
        if self.ivars().outline.replace(item) != item {
            self.setNeedsDisplay(true);
        }
    }

    pub(super) fn attach(
        view: &NSTextView,
        storage: &NSTextStorage,
        numbers: &Rc<LineNumbers>,
        line_height: Option<f64>,
    ) -> Retained<Self> {
        let width = f64::from(numbers.column_width) * 2.;
        let paragraph = NSMutableParagraphStyle::new();
        let gap = 4.;
        let marker_gap = numbers.look.marker_gap;
        paragraph.setFirstLineHeadIndent(width - gap - marker_gap);
        let sign = NSMutableAttributedString::initWithString(
            NSMutableAttributedString::alloc(),
            &NSString::from_str("+"),
        );
        // SAFETY: The range covers the single ASCII glyph above.
        unsafe {
            sign.addAttribute_value_range(
                NSFontAttributeName,
                &font(numbers.style),
                NSRange::new(0, 1),
            );
        }
        paragraph.setHeadIndent(width - gap + sign.size().width);
        let spacing = line_height.map_or(0., |h| (h - 1.).clamp(0., 2.));
        if let Some(height) = line_height {
            let fragment = (height - spacing - font(numbers.style).leading()).max(1.);
            paragraph.setMinimumLineHeight(fragment);
            paragraph.setMaximumLineHeight((height - spacing).max(1.));
            paragraph.setParagraphSpacing(spacing);
        }
        storage.beginEditing();
        let mut start = None;
        for line in &numbers.lines {
            if line.columns != [None, None] {
                start.get_or_insert(line.utf16);
            } else if let Some(at) = start.take() {
                // SAFETY: This immutable index belongs to the installed text.
                unsafe {
                    storage.addAttribute_value_range(
                        NSParagraphStyleAttributeName,
                        &paragraph,
                        NSRange::new(at, line.utf16 - at),
                    );
                }
            }
        }
        if let Some(at) = start {
            // SAFETY: The last numbered block extends to the end of storage.
            unsafe {
                storage.addAttribute_value_range(
                    NSParagraphStyleAttributeName,
                    &paragraph,
                    NSRange::new(at, storage.length() - at),
                );
            }
        }
        paired_layout(storage, numbers, &paragraph);
        space_markers(storage, numbers);
        if let Some(height) = line_height.filter(|_| numbers.look.centered) {
            center_rows(storage, numbers, height - spacing, spacing);
        }
        storage.endEditing();
        let dividers = numbers
            .dividers
            .iter()
            .map(|&i| {
                let start = numbers.lines[i].utf16;
                let end = numbers
                    .lines
                    .get(i + 1)
                    .map_or_else(|| storage.length(), |line| line.utf16);
                let range = NSRange::new(start, end - start);
                // SAFETY: The index is from this immutable document.
                let height = unsafe {
                    storage.attribute_atIndex_effectiveRange(
                        NSParagraphStyleAttributeName,
                        start,
                        std::ptr::null_mut(),
                    )
                }
                .and_then(|style| style.downcast::<NSParagraphStyle>().ok())
                .map_or(0., |p| p.minimumLineHeight());
                Divider {
                    range,
                    width: storage.attributedSubstringFromRange(range).size().width,
                    height,
                }
            })
            .collect();
        let this = Self::alloc(view.mtm()).set_ivars(Layout {
            numbers: numbers.clone(),
            outline: Cell::new(None),
            dividers,
            available: Cell::new(None),
            measured: Cell::new(None),
            spacing,
        });
        // SAFETY: NSView's designated initializer accepts a frame in parent coordinates.
        let gutter: Retained<Self> =
            unsafe { msg_send![super(this), initWithFrame: view.bounds()] };
        gutter.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewHeightSizable
                | NSAutoresizingMaskOptions::ViewWidthSizable,
        );
        view.addSubview(&gutter);
        gutter
    }

    pub(super) fn unwrapped_width(&self, storage: &NSTextStorage) -> Option<f64> {
        let layout = self.ivars();
        if let Some(width) = layout.measured.get() {
            return (width > 0.).then_some(width);
        }
        let numbers = &layout.numbers;
        let mut width = 0_f64;
        for (i, line) in numbers.lines.iter().enumerate() {
            if line.side.is_none() {
                continue;
            }
            let end = numbers
                .lines
                .get(i + 1)
                .map_or_else(|| storage.length(), |next| next.utf16);
            let range = NSRange::new(line.utf16, end - line.utf16);
            let text = NSMutableAttributedString::initWithAttributedString(
                NSMutableAttributedString::alloc(),
                &storage.attributedSubstringFromRange(range),
            );
            // SAFETY: The copied fragment covers exactly the indexed logical line.
            unsafe {
                text.removeAttribute_range(
                    NSParagraphStyleAttributeName,
                    NSRange::new(0, range.length),
                );
            }
            width =
                width.max(2. * (text.size().width.ceil() + f64::from(numbers.column_width) + 12.));
        }
        layout.measured.set(Some(width));
        (width > 0.).then_some(width)
    }

    pub(super) fn layout_dividers(&self, view: &NSTextView, width: f64) {
        let layout = self.ivars();
        if layout.dividers.is_empty() {
            return;
        }
        // SAFETY: The text container and storage belong to the attached view.
        let (Some(container), Some(storage)) =
            (unsafe { (view.textContainer(), view.textStorage()) })
        else {
            return;
        };
        let available =
            width - 2. * (view.textContainerInset().width + container.lineFragmentPadding());
        if layout.available.replace(Some(available)) == Some(available) {
            return;
        }
        let face = font(layout.numbers.style);
        storage.beginEditing();
        for divider in &layout.dividers {
            let paragraph = NSMutableParagraphStyle::new();
            paragraph.setMinimumLineHeight(divider.height);
            paragraph.setFirstLineHeadIndent(((available - divider.width) / 2.).max(0.));
            let baseline = (divider.height - face.ascender() + face.descender()) / 2.;
            // SAFETY: The range is one complete paragraph from this storage.
            unsafe {
                storage.addAttribute_value_range(
                    NSParagraphStyleAttributeName,
                    &paragraph,
                    divider.range,
                );
                storage.addAttribute_value_range(
                    NSBaselineOffsetAttributeName,
                    &NSNumber::new_f64(baseline.max(0.)),
                    divider.range,
                );
            }
        }
        storage.endEditing();
        self.setNeedsDisplay(true);
    }

    fn paint(&self, view: &NSTextView, dirty: NSRect) {
        // SAFETY: Only borrow TextKit objects from their owning view during drawing.
        let (Some(layout), Some(container)) =
            (unsafe { (view.layoutManager(), view.textContainer()) })
        else {
            return;
        };
        let origin = view.textContainerOrigin();
        let visible = NSRect::new(
            NSPoint::new(0., dirty.origin.y - origin.y),
            NSSize::new(view.bounds().size.width, dirty.size.height),
        );
        let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(visible, &container);
        if glyphs.length == 0 {
            return;
        }
        // SAFETY: Storage belongs to this attached text view.
        let Some(storage) = (unsafe { view.textStorage() }) else {
            return;
        };
        let numbers = &self.ivars().numbers;

        let face = font(numbers.style);
        let ink = numbers
            .style
            .foreground
            .map_or_else(NSColor::secondaryLabelColor, color);
        let mut glyph = glyphs.location;
        let first = layout.characterIndexForGlyphAtIndex(glyph);
        let mut index = numbers
            .lines
            .partition_point(|line| line.utf16 <= first)
            .saturating_sub(1);
        while glyph < glyphs.location + glyphs.length {
            let mut range = NSRange::new(0, 0);
            // SAFETY: The glyph is in the visible range and TextKit writes
            // the effective range to a live local variable.
            let row = unsafe {
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, &raw mut range)
            };
            if range.length == 0 {
                break;
            }
            glyph = range.location + range.length;
            let at = layout.characterIndexForGlyphAtIndex(range.location);
            while numbers
                .lines
                .get(index + 1)
                .is_some_and(|line| line.utf16 <= at)
            {
                index += 1;
            }
            let Some(line) = numbers.lines.get(index) else {
                break;
            };
            if numbers.look.fill_edges && line.side.is_none() {
                if let Some(fill) = line_fill(&storage, line.utf16) {
                    fill.setFill();
                    let text = layout.locationForGlyphAtIndex(range.location).x;
                    let end = origin.x + container.size().width - container.lineFragmentPadding();
                    for (from, to) in [
                        (0., origin.x + row.origin.x + text),
                        (end, self.bounds().size.width),
                    ] {
                        NSBezierPath::fillRect(NSRect::new(
                            NSPoint::new(from, origin.y + row.origin.y),
                            NSSize::new((to - from).max(0.), row.size.height),
                        ));
                    }
                    let spacing = self.ivars().spacing;
                    let next = numbers
                        .lines
                        .get(index + 1)
                        .map_or_else(|| storage.length(), |next| next.utf16);
                    if layout.characterIndexForGlyphAtIndex(glyph - 1) + 1 == next {
                        NSBezierPath::fillRect(NSRect::new(
                            NSPoint::new(0., origin.y + row.origin.y + row.size.height - spacing),
                            NSSize::new(self.bounds().size.width, spacing),
                        ));
                    }
                }
            }
            if glyph >= layout.numberOfGlyphs() {
                if let Some((ink, below)) = numbers.look.closing_rule {
                    color(ink).setFill();
                    let end = origin.y + row.origin.y + row.size.height;
                    NSBezierPath::fillRect(NSRect::new(
                        NSPoint::new(0., end + f64::from(below)),
                        NSSize::new(self.bounds().size.width, 1.),
                    ));
                }
            }
            if line.columns == [None, None] {
                if at == line.utf16 {
                    if let Ok(i) = numbers.dividers.binary_search(&index) {
                        let divider = &self.ivars().dividers[i];
                        let x = origin.x
                            + layout
                                .boundingRectForGlyphRange_inTextContainer(
                                    NSRange::new(range.location, 1),
                                    &container,
                                )
                                .origin
                                .x;
                        let side = 8. + origin.x;
                        let y = origin.y + row.origin.y + row.size.height / 2.;
                        let right = x + divider.width;
                        ink.colorWithAlphaComponent(0.18).setFill();
                        for (a, b) in [(side, x - 8.), (right + 8., right + x - side)] {
                            if b > a {
                                NSBezierPath::fillRect(NSRect::new(
                                    NSPoint::new(a, y.floor() - 0.5),
                                    NSSize::new(b - a, 1.),
                                ));
                            }
                        }
                    }
                }
                continue;
            }
            let plain = line.side.is_none() && !numbers.look.fill_edges;
            if let Some(bg) = line_fill(&storage, line.utf16).filter(|_| plain) {
                bg.setFill();
                let top = origin.y + row.origin.y;
                let margin = origin.x
                    + f64::from(numbers.column_width) * 2.
                    + container.lineFragmentPadding()
                    - 4.;
                NSBezierPath::fillRect(NSRect::new(
                    NSPoint::new(0., top),
                    NSSize::new(margin, row.size.height),
                ));
                let end = numbers
                    .lines
                    .get(index + 1)
                    .map_or_else(|| storage.length(), |next| next.utf16);
                if layout.characterIndexForGlyphAtIndex(glyph - 1) == end - 1 {
                    NSBezierPath::fillRect(NSRect::new(
                        NSPoint::new(0., top + row.size.height - self.ivars().spacing),
                        NSSize::new(
                            (self.bounds().size.width - container.lineFragmentPadding()).max(0.),
                            self.ivars().spacing,
                        ),
                    ));
                }
            }
            if line.utf16 != at {
                continue;
            }
            let baseline = row.origin.y + layout.locationForGlyphAtIndex(range.location).y;
            let y = origin.y + baseline - layout.defaultBaselineOffsetForFont(&face);
            let mut right = origin.x - 8.;
            let values = if let Some(side) = line.side {
                right += cell_offset(&container, side);
                [line.columns[side], None]
            } else {
                line.columns
            };
            for value in values {
                right += f64::from(numbers.column_width);
                let Some(n) = value else { continue };
                let text = NSMutableAttributedString::initWithString(
                    NSMutableAttributedString::alloc(),
                    &NSString::from_str(&n.to_string()),
                );
                let range = NSRange::new(0, text.length());
                // SAFETY: Cocoa attributes and their declared value types, over the new string.
                unsafe {
                    text.addAttribute_value_range(NSFontAttributeName, &face, range);
                    text.addAttribute_value_range(NSForegroundColorAttributeName, &ink, range);
                }
                let x = right - text.size().width;
                text.drawAtPoint(NSPoint::new(x, y));
            }
        }
    }
}

fn cell_offset(container: &NSTextContainer, side: usize) -> f64 {
    if side == 0 {
        0.
    } else {
        container.size().width / 2. - container.lineFragmentPadding()
    }
}

fn line_fill(storage: &NSTextStorage, at: usize) -> Option<Retained<NSColor>> {
    if at >= storage.length() {
        return None;
    }
    // SAFETY: The offset lies inside the storage, and no output range is requested.
    unsafe {
        storage.attribute_atIndex_effectiveRange(
            NSBackgroundColorAttributeName,
            at,
            std::ptr::null_mut(),
        )
    }
    .and_then(|value| value.downcast::<NSColor>().ok())
}

fn halves(points: f64) -> u16 {
    (0..=u16::MAX)
        .find(|value| f64::from(*value) * 0.5 >= points)
        .unwrap_or(0)
}

fn center_rows(storage: &NSTextStorage, numbers: &LineNumbers, height: f64, spacing: f64) {
    let face = font(numbers.style);
    for (i, line) in numbers.lines.iter().enumerate() {
        let end = numbers
            .lines
            .get(i + 1)
            .map_or_else(|| storage.length(), |next| next.utf16);
        if line.columns != [None, None] && end > line.utf16 {
            super::document::lines::mark(
                storage,
                NSRange::new(line.utf16, end - line.utf16),
                halves(height),
                -(halves(spacing / 2.).cast_signed()),
                &face,
            );
        }
    }
}

fn space_markers(storage: &NSTextStorage, numbers: &LineNumbers) {
    let gap = numbers.look.marker_gap;
    if gap == 0. {
        return;
    }
    for (i, line) in numbers.lines.iter().enumerate() {
        let end = numbers
            .lines
            .get(i + 1)
            .map_or_else(|| storage.length(), |next| next.utf16);
        if line.columns == [None, None] || end < line.utf16 + 2 {
            continue;
        }
        // SAFETY: The range covers the first character of an indexed line in this storage.
        unsafe {
            storage.addAttribute_value_range(
                NSKernAttributeName,
                &NSNumber::new_f64(gap),
                NSRange::new(line.utf16, 1),
            );
        }
    }
}

fn paired_layout(storage: &NSTextStorage, numbers: &LineNumbers, paragraph: &NSParagraphStyle) {
    use objc2_app_kit::{
        NSTextBlock, NSTextBlockValueType, NSTextTable, NSTextTableBlock,
        NSTextTableLayoutAlgorithm,
    };
    use objc2_foundation::NSArray;
    let mut group = None;
    for (i, line) in numbers.lines.iter().enumerate() {
        let Some(side) = line.side else {
            group = None;
            continue;
        };
        let (first, table) = group.get_or_insert_with(|| {
            let table = NSTextTable::new();
            table.setNumberOfColumns(2);
            table.setLayoutAlgorithm(NSTextTableLayoutAlgorithm::FixedLayoutAlgorithm);
            table.setContentWidth_type(100., NSTextBlockValueType::PercentageValueType);
            (i, table)
        });
        let cell = NSTextTableBlock::initWithTable_startingRow_rowSpan_startingColumn_columnSpan(
            NSTextTableBlock::alloc(),
            table,
            ((i - *first) / 2).try_into().expect("text row"),
            1,
            if side == 0 { 0 } else { 1 },
            1,
        );
        cell.setContentWidth_type(50., NSTextBlockValueType::PercentageValueType);
        cell.setBackgroundColor(line_fill(storage, line.utf16).as_deref());
        let block: &NSTextBlock = &cell;
        let style = NSMutableParagraphStyle::new();
        style.setParagraphStyle(paragraph);
        style.setTextBlocks(&NSArray::from_slice(&[block]));
        let indent = f64::from(numbers.column_width);
        style.setFirstLineHeadIndent(paragraph.firstLineHeadIndent() - indent);
        style.setHeadIndent(paragraph.headIndent() - indent);
        let end = numbers
            .lines
            .get(i + 1)
            .map_or_else(|| storage.length(), |next| next.utf16);
        // SAFETY: Both offsets delimit a full paragraph in the same storage.
        unsafe {
            storage.addAttribute_value_range(
                NSParagraphStyleAttributeName,
                &style,
                NSRange::new(line.utf16, end - line.utf16),
            );
        }
    }
}

#[cfg(test)]
mod tests;
