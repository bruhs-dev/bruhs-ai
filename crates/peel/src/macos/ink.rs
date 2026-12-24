use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

pub(super) const SQUARE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24"/></svg>"#;

/// Coverage of a view drawn at two pixels per point, one byte per pixel.
pub(super) struct Image {
    wide: usize,
    alpha: Vec<u8>,
}

pub(super) fn draw(view: &NSView, width: u16, height: u16) -> Image {
    let frame = NSRect::new(
        NSPoint::new(0., 0.),
        NSSize::new(width.into(), height.into()),
    );
    view.setFrame(frame);
    let (wide, tall) = (usize::from(width) * 2, usize::from(height) * 2);
    // SAFETY: AppKit allocates the planes for this 8-bit RGBA bitmap.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            <NSBitmapImageRep as objc2::AnyThread>::alloc(), std::ptr::null_mut(),
            wide.cast_signed(), tall.cast_signed(), 8, 4, true, false, NSDeviceRGBColorSpace, (wide * 4).cast_signed(), 32,
        )
    }
    .expect("bitmap");
    bitmap.setSize(frame.size);
    view.cacheDisplayInRect_toBitmapImageRep(frame, &bitmap);
    // SAFETY: The bitmap owns this many initialized bytes.
    let pixels = unsafe { std::slice::from_raw_parts(bitmap.bitmapData(), wide * tall * 4) };
    Image {
        wide,
        alpha: pixels.iter().skip(3).step_by(4).copied().collect(),
    }
}

/// First and end pixel rows of each band of ink, from the top.
pub(super) fn rows(image: &Image) -> Vec<(u16, u16)> {
    let mut bands: Vec<(u16, u16)> = Vec::new();
    for (row, line) in (0u16..).zip(image.alpha.chunks_exact(image.wide)) {
        if line.iter().any(|a| *a > 100) {
            match bands.last_mut() {
                Some(band) if band.1 == row => band.1 += 1,
                _ => bands.push((row, row + 1)),
            }
        }
    }
    bands
}

/// First and end pixel columns with ink inside a band of rows.
pub(super) fn columns(image: &Image, (top, end): (u16, u16)) -> (usize, usize) {
    let lines = &image.alpha[usize::from(top) * image.wide..usize::from(end) * image.wide];
    let inked = |x: &usize| lines.iter().skip(*x).step_by(image.wide).any(|a| *a > 100);
    let first = (0..image.wide).find(inked).expect("ink");
    let last = (0..image.wide).rev().find(inked).expect("ink");
    (first, last + 1)
}

/// Whether two images match in a band of rows left of a pixel column.
pub(super) fn same(a: &Image, b: &Image, (top, end): (u16, u16), right: usize) -> bool {
    (usize::from(top)..usize::from(end))
        .all(|row| a.alpha[row * a.wide..][..right] == b.alpha[row * b.wide..][..right])
}
