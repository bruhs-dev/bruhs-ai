use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

pub(super) const SQUARE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24"/></svg>"#;

pub(super) struct Coverage {
    wide: usize,
    alpha: Vec<u8>,
}

pub(super) fn draw_at_2x(view: &NSView, width: u16, height: u16) -> Coverage {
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
    Coverage {
        wide,
        alpha: pixels.iter().skip(3).step_by(4).copied().collect(),
    }
}

pub(super) fn row_bands(image: &Coverage) -> Vec<(u16, u16)> {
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

pub(super) fn column_range(image: &Coverage, (top, end): (u16, u16)) -> (usize, usize) {
    let lines = &image.alpha[usize::from(top) * image.wide..usize::from(end) * image.wide];
    let inked = |x: &usize| lines.iter().skip(*x).step_by(image.wide).any(|a| *a > 100);
    let first = (0..image.wide).find(inked).expect("ink");
    let last = (0..image.wide).rev().find(inked).expect("ink");
    (first, last + 1)
}

pub(super) fn matches_left_of(
    a: &Coverage,
    b: &Coverage,
    (top, end): (u16, u16),
    right: usize,
) -> bool {
    (usize::from(top)..usize::from(end))
        .all(|row| a.alpha[row * a.wide..][..right] == b.alpha[row * b.wide..][..right])
}
