use crate::{Font, Rgb, TextStyle};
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

pub fn font(style: TextStyle) -> Retained<NSFont> {
    let size = f64::from(style.size.max(1));
    match style.font {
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
    use objc2::AnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::{NSData, NSRect, NSSize};
    type ImageCache = HashMap<(usize, usize, bool, u16, u16, u16), Option<Retained<NSImage>>>;
    thread_local! {
        static IMAGES: RefCell<ImageCache> = RefCell::default();
    }
    IMAGES.with_borrow_mut(|cache| {
        cache
            .entry((
                bytes.as_ptr() as usize,
                bytes.len(),
                template,
                size,
                spacing,
                inset,
            ))
            .or_insert_with(|| {
                let data = NSData::with_bytes(bytes);
                let image = NSImage::initWithData(NSImage::alloc(), &data)?;
                let side = f64::from(size);
                image.setSize(NSSize::new(side, side));
                let image = if spacing == 0 && inset == 0 {
                    image
                } else {
                    let draw = block2::RcBlock::new(move |mut rect: NSRect| {
                        rect.origin.x += f64::from(inset);
                        rect.size.width = side;
                        image.drawInRect(rect);
                        objc2::runtime::Bool::YES
                    });
                    NSImage::imageWithSize_flipped_drawingHandler(
                        NSSize::new(side + f64::from(spacing) + f64::from(inset), side),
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
