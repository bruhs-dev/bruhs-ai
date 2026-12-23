use super::*;
use crate::macos::decoration;
use objc2_app_kit::{NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextStorage};
use objc2_foundation::NSMutableCopying;

const CLEARANCE: f64 = 12.;
const MIN_BESIDE: f64 = 96.;
const MAX_FIRST_LINE: usize = 128;

fn reads_left_to_right(storage: &NSTextStorage, block: &Snippet) -> bool {
    let source = storage.string();
    let units = block.utf16.clone().take(MAX_FIRST_LINE);
    units
        .map(|i| source.characterAtIndex(i))
        .take_while(|unit| *unit != 10)
        .all(|unit| {
            !matches!(
                unit,
                0..=8
                    | 11..=31
                    | 0x7f..=0x9f
                    | 0x590..=0x8ff
                    | 0x200e..=0x200f
                    | 0x2028..=0x202e
                    | 0x2066..=0x2069
                    | 0xd802..=0xd803
                    | 0xd83a..=0xd83b
                    | 0xfb1d..=0xfdff
                    | 0xfe70..=0xfeff
            )
        })
}

fn first_line(storage: &NSTextStorage, block: &Snippet) -> Option<NSRange> {
    let start = block.utf16.start;
    let source = storage.string();
    for i in 0..block.utf16.len().min(MAX_FIRST_LINE) {
        match source.characterAtIndex(start + i) {
            10 if i > 0 => return Some(NSRange::new(start, i)),
            0..=31
            | 0x7f..=0x9f
            | 0x590..=0x8ff
            | 0x200e..=0x200f
            | 0x2028..=0x202e
            | 0x2066..=0x2069 => return None,
            _ => {}
        }
    }
    (block.utf16.len() <= MAX_FIRST_LINE).then(|| NSRange::new(start, block.utf16.len()))
}

fn widest_actions(block: &Snippet) -> f64 {
    let language = title(block.label, block.style);
    Content::new(Snippet {
        partial: true,
        ..block.clone()
    })
    .row_width(&language)
}

fn spacing(storage: &NSTextStorage, block: &Snippet, width: f64) -> f64 {
    let room = width - f64::from(block.inset) - f64::from(block.end_inset);
    let free = room - CLEARANCE - widest_actions(block);
    let fits = (free >= MIN_BESIDE && reads_left_to_right(storage, block))
        || first_line(storage, block)
            .is_some_and(|line| decoration::natural(storage, line) <= free);
    if fits {
        0.
    } else {
        f64::from(Snippet::HEADER_HEIGHT)
    }
}

fn is_beside(storage: &NSTextStorage, at: usize) -> bool {
    at < storage.length()
        && decoration::style_at(storage, at)
            .is_some_and(|style| style.paragraphSpacingBefore() == 0.)
}

pub(in crate::macos::document) fn reserved(storage: &NSTextStorage, block: &Snippet) -> f64 {
    let at = block.utf16.start;
    if is_beside(storage, at) && decoration::snippet_background(storage, at) {
        widest_actions(block) + CLEARANCE
    } else {
        0.
    }
}

pub(in crate::macos) fn fit_snippets(
    storage: &NSTextStorage,
    next: &TextSnapshot,
    from: usize,
    width: f64,
) {
    let mut changed = false;
    let start = next
        .snippet_at(from)
        .map_or(from, |block| block.utf16.start);
    next.visit_snippets(start..next.utf16_len(), |_, block| {
        let at = block.utf16.start;
        if block.utf16.end > storage.length() || !decoration::snippet_background(storage, at) {
            return;
        }
        let Some(style) = decoration::style_at(storage, at) else {
            return;
        };
        let before = style.paragraphSpacingBefore();
        if before != 0. && before != f64::from(Snippet::HEADER_HEIGHT) {
            return;
        }
        let new = spacing(storage, &block, width);
        if new == before {
            return;
        }
        let paragraph: Retained<NSMutableParagraphStyle> = style.mutableCopy();
        paragraph.setParagraphSpacingBefore(new);
        let range = storage.string().paragraphRangeForRange(NSRange::new(at, 0));
        if !changed {
            storage.beginEditing();
            changed = true;
        }
        // SAFETY: The first paragraph belongs to this snippet in the current UTF-16 storage.
        unsafe {
            storage.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range)
        };
    });
    if changed {
        storage.endEditing();
    }
}

fn label_middle(style: TextStyle, height: f64) -> f64 {
    let font = crate::macos::style::font(style);
    let line = title("Copy", style).size().height.ceil();
    ((height - line) * 0.5).round() + font.ascender() - font.capHeight() * 0.5
}

pub(super) fn toolbar(
    view: &NSTextView,
    button: &CopyButton,
    block: &Snippet,
    mut frame: NSRect,
    height: f64,
) -> NSRect {
    let header = button.ivars();
    let at = block.utf16.start;
    // SAFETY: The document owns its text storage on the AppKit thread.
    let compact = unsafe { view.textStorage() }.is_some_and(|storage| is_beside(&storage, at));
    if !compact {
        if let Some(field) = header.caption.get() {
            field.setHidden(true);
        }
        button.place_toggle(view, block, frame);
        return frame;
    }
    let content = header.content.borrow();
    let width = content.row_width(&header.language);
    frame.origin.x += frame.size.width - width;
    frame.size.width = width;
    frame.size.height = 24.;
    frame.origin.y = decoration::cap_middle_in_view(view, at).map_or(
        frame.origin.y + (height - frame.size.height).min(0.),
        |middle| ((middle - label_middle(block.style, frame.size.height)) * 2.).round() / 2.,
    );
    button.place_toggle(view, block, frame);
    let caption = header.caption.get_or_init(|| {
        let field = objc2_app_kit::NSTextField::labelWithString(&NSString::new(), view.mtm());
        field.setAttributedStringValue(&header.language);
        field.setAccessibilityElement(false);
        view.addSubview(&field);
        field
    });
    let size = caption.fittingSize();
    let origin = NSPoint::new(
        frame.origin.x,
        frame.origin.y + ((frame.size.height - size.height) / 2.).round(),
    );
    let label = NSRect::new(origin, size);
    if caption.frame() != label {
        caption.setFrame(label);
    }
    if caption.isHidden() {
        caption.setHidden(false);
    }
    frame.origin.x += frame.size.width - content.copy_width;
    frame.size.width = content.copy_width;
    frame
}
