mod baseline;
mod mark;
use crate::{Font, Rgb, TextStyle};
pub(super) use baseline::{line, scale};
pub(super) use mark::mark;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSFont, NSFontDescriptor};
use objc2_core_foundation::CFData;
use objc2_core_text::CTFontManagerCreateFontDescriptorFromData;
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    static FACES: RefCell<HashMap<(usize, usize, u16), Retained<NSFont>>> = RefCell::default();
}

pub fn color(Rgb(r, g, b): Rgb) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        1.,
    )
}

pub fn select_with(view: &objc2_app_kit::NSTextView, fill: Rgb, ink: &NSColor) {
    use objc2_app_kit::{NSBackgroundColorAttributeName, NSForegroundColorAttributeName};
    let fill = color(fill);
    let values: [&objc2::runtime::AnyObject; 2] = [fill.as_ref(), ink.as_ref()];
    // SAFETY: AppKit's attribute keys are process-lifetime constants, and
    // selected text takes colors for both of them.
    unsafe {
        let attributes = objc2_foundation::NSDictionary::from_slices(
            &[
                NSBackgroundColorAttributeName,
                NSForegroundColorAttributeName,
            ],
            &values,
        );
        view.setSelectedTextAttributes(&attributes);
    }
}

pub fn font(style: TextStyle) -> Retained<NSFont> {
    let size = f64::from(style.size.max(1));
    match style.font {
        Font::Installed(family, bold, italic) => {
            super::typefaces::font(family, bold, italic, style.size.max(1))
        }
        Font::System => NSFont::systemFontOfSize(size),
        Font::Bold => NSFont::boldSystemFontOfSize(size),
        Font::Monospace => NSFont::monospacedSystemFontOfSize_weight(size, 0.),
        Font::Embedded(bytes) => FACES.with_borrow_mut(|faces| {
            faces
                .entry((bytes.as_ptr() as usize, bytes.len(), style.size))
                .or_insert_with(|| {
                    let data = CFData::from_bytes(bytes);
                    // SAFETY: Core Text receives a live immutable copy of the font data.
                    let descriptor = unsafe { CTFontManagerCreateFontDescriptorFromData(&data) };
                    let face = descriptor.and_then(|descriptor| {
                        let face: &NSFontDescriptor = (*descriptor).as_ref();
                        NSFont::fontWithDescriptor_size(face, size)
                    });
                    face.unwrap_or_else(|| {
                        eprintln!(
                            "Peel could not load embedded font, falling back to the system font"
                        );
                        NSFont::systemFontOfSize(size)
                    })
                })
                .clone()
        }),
    }
}

pub(super) fn button_insets(style: Option<&crate::ControlStyle>) -> (u16, u16) {
    let Some(style) = style else { return (0, 0) };
    let padding = style.text_padding.unwrap_or_default().0;
    let leading = if style.svg.is_some() || style.leading {
        padding
    } else {
        0
    };
    (leading, padding)
}

pub(super) fn inset_button_title(
    button: &objc2_app_kit::NSButton,
    leading: u16,
    trailing: u16,
    ink: Option<&NSColor>,
) {
    button_title(button, leading, trailing, ink, None);
}

pub(super) fn button_title(
    button: &objc2_app_kit::NSButton,
    leading: u16,
    trailing: u16,
    ink: Option<&NSColor>,
    subtitle: Option<&(String, TextStyle)>,
) {
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSFontAttributeName, NSForegroundColorAttributeName, NSMutableParagraphStyle,
        NSParagraphStyleAttributeName,
    };
    use objc2_foundation::{NSMutableAttributedString, NSRange};
    let title = NSMutableAttributedString::initWithAttributedString(
        NSMutableAttributedString::alloc(),
        &button.attributedTitle(),
    );
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setFirstLineHeadIndent(f64::from(leading));
    paragraph.setTailIndent(-f64::from(trailing));
    paragraph.setLineBreakMode(button.lineBreakMode());
    let range = NSRange::new(0, title.length());
    // SAFETY: The attribute values match their AppKit keys and the range covers the copied title.
    unsafe {
        title.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
        if let Some(ink) = ink {
            title.addAttribute_value_range(NSForegroundColorAttributeName, ink, range);
        }
    }
    if let Some((caption, text)) = subtitle {
        let line = objc2_foundation::NSString::from_str(&format!("\n{caption}"));
        let detail =
            NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &line);
        let range = NSRange::new(0, detail.length());
        // SAFETY: Font, paragraph and ink use their matching attributes over the copied line.
        unsafe {
            detail.addAttribute_value_range(NSFontAttributeName, &font(*text), range);
            detail.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
            if let Some(ink) = text.foreground {
                detail.addAttribute_value_range(NSForegroundColorAttributeName, &color(ink), range);
            }
        }
        title.appendAttributedString(&detail);
    }
    button.setAttributedTitle(&title);
}

pub(super) fn center_title(button: &objc2_app_kit::NSButton, height: f64) {
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSBaselineOffsetAttributeName, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
    };
    use objc2_foundation::{NSMutableAttributedString, NSNumber, NSRange};
    let title = button.attributedTitle();
    let Some(font) = button.font().filter(|_| title.length() > 0) else {
        return;
    };
    // SAFETY: The title is not empty. AppKit stores a paragraph style under this key.
    let existing = unsafe {
        title.attribute_atIndex_effectiveRange(
            NSParagraphStyleAttributeName,
            0,
            std::ptr::null_mut(),
        )
    }
    .and_then(|style| style.downcast::<objc2_app_kit::NSParagraphStyle>().ok());
    let paragraph = NSMutableParagraphStyle::new();
    if let Some(existing) = &existing {
        paragraph.setParagraphStyle(existing);
    }
    paragraph.setMinimumLineHeight(height);
    paragraph.setMaximumLineHeight(height);
    let raise = baseline::raise(&font, height, scale(button)).max(0.);
    let title = NSMutableAttributedString::initWithAttributedString(
        NSMutableAttributedString::alloc(),
        &title,
    );
    let range = NSRange::new(0, title.length());
    // SAFETY: The attribute values match their AppKit keys and the range covers the copied title.
    unsafe {
        title.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
        title.addAttribute_value_range(
            NSBaselineOffsetAttributeName,
            &NSNumber::new_f64(raise),
            range,
        );
    }
    button.setAttributedTitle(&title);
}

pub fn template(bytes: &'static [u8]) -> Option<Retained<objc2_app_kit::NSImage>> {
    svg(bytes, true, 16, 0, 0)
}

pub fn svg(
    bytes: &'static [u8],
    template: bool,
    size: u16,
    spacing: u16,
    inset: u16,
) -> Option<Retained<objc2_app_kit::NSImage>> {
    image(bytes, template, size, (inset, spacing, 0))
}

/// Artwork inside clear leading, trailing and bottom space.
fn image(
    bytes: &'static [u8],
    template: bool,
    size: u16,
    space: (u16, u16, u16),
) -> Option<Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSData, NSRect, NSSize};
    type ImageKey = (usize, usize, bool, u16, (u16, u16, u16));
    type ImageCache = HashMap<ImageKey, Option<Retained<NSImage>>>;
    thread_local! {
        static IMAGES: RefCell<ImageCache> = RefCell::default();
    }
    IMAGES.with_borrow_mut(|cache| {
        cache
            .entry((bytes.as_ptr() as usize, bytes.len(), template, size, space))
            .or_insert_with(|| {
                let data = NSData::with_bytes(bytes);
                let image = NSImage::initWithData(NSImage::alloc(), &data)?;
                let side = f64::from(size);
                image.setSize(NSSize::new(side, side));
                let image = if space == (0, 0, 0) {
                    image
                } else {
                    let (leading, trailing, below) = space;
                    let draw = block2::RcBlock::new(move |mut rect: NSRect| {
                        rect.origin.x += f64::from(leading);
                        rect.origin.y += f64::from(below);
                        rect.size = NSSize::new(side, side);
                        image.drawInRect(rect);
                        objc2::runtime::Bool::YES
                    });
                    NSImage::imageWithSize_flipped_drawingHandler(
                        NSSize::new(
                            side + f64::from(leading) + f64::from(trailing),
                            side + f64::from(below),
                        ),
                        false,
                        &draw,
                    )
                };
                image.setTemplate(template);
                Some(image)
            })
            .clone()
    })
}

/// An image `spacing` points above a button's title.
pub(super) fn svg_above(
    bytes: &'static [u8],
    template: bool,
    size: u16,
    spacing: u16,
) -> Option<Retained<objc2_app_kit::NSImage>> {
    image(bytes, template, size, (0, 0, spacing))
}

/// `text` in `font` and `ink` with every line `height` points tall and
/// its glyphs centered in the line to the nearest device pixel, keeping
/// the label's alignment and line breaking.
pub fn spaced(
    text: &objc2_foundation::NSString,
    font: &NSFont,
    ink: Option<&NSColor>,
    height: f64,
    label: &objc2_app_kit::NSTextField,
) -> Retained<objc2_foundation::NSAttributedString> {
    use objc2::AnyThread;
    use objc2_app_kit::{NSFontAttributeName, NSForegroundColorAttributeName};
    use objc2_foundation::{NSMutableAttributedString, NSRange};
    let spaced =
        NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), text);
    let range = NSRange::new(0, text.length());
    // SAFETY: Each value has the type its AppKit attribute declares, and the
    // range covers the whole UTF-16 string just copied into this storage.
    unsafe {
        spaced.addAttribute_value_range(NSFontAttributeName, font, range);
        if let Some(ink) = ink {
            spaced.addAttribute_value_range(NSForegroundColorAttributeName, ink, range);
        }
    }
    space_lines(&spaced, font, height, label, scale(label));
    Retained::into_super(spaced)
}

/// Center every line of `text` in `height` points at `scale` pixels per point.
pub(super) fn space_lines(
    text: &objc2_foundation::NSMutableAttributedString,
    font: &NSFont,
    height: f64,
    label: &objc2_app_kit::NSTextField,
    scale: f64,
) {
    use objc2_app_kit::{
        NSBaselineOffsetAttributeName, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
    };
    use objc2_foundation::{NSNumber, NSRange};
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setMinimumLineHeight(height);
    paragraph.setMaximumLineHeight(height);
    paragraph.setAlignment(label.alignment());
    paragraph.setLineBreakMode(label.lineBreakMode());
    paragraph.setAllowsDefaultTighteningForTruncation(false);
    let range = NSRange::new(0, text.length());
    let raise = baseline::raise(font, height, scale).max(0.);
    // SAFETY: Each value has the type its AppKit attribute declares, and the
    // range covers all of `text`.
    unsafe {
        text.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, range);
        text.addAttribute_value_range(
            NSBaselineOffsetAttributeName,
            &NSNumber::new_f64(raise),
            range,
        );
    }
}

/// End the last visible line of a wrapped label with an ellipsis when its text is cut short.
pub(super) fn mark_cut(label: &objc2_app_kit::NSTextField, wraps: bool) {
    if let Some(cell) = label.cell() {
        if cell.truncatesLastVisibleLine() != wraps {
            cell.setTruncatesLastVisibleLine(wraps);
        }
    }
}

#[cfg(test)]
mod tests;
