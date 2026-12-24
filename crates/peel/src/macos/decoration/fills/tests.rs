use super::super::*;
use super::{bands, decode, encode};
use crate::{CardPadding, LineFill, Separator, TextBuffer, TextStyle};
use objc2::AllocAnyThread;
use objc2_app_kit::{
    NSAffineTransformNSAppKitAdditions, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext,
};
use objc2_foundation::NSAffineTransform;

const CARD: Rgb = Rgb(20, 18, 16);
const EDGE: Rgb = Rgb(200, 190, 180);
const ADDED: Rgb = Rgb(20, 60, 24);
const REMOVED: Rgb = Rgb(70, 24, 20);
const RULE: Rgb = Rgb(90, 90, 250);
const SIDE: u16 = 240;
const PIXELS: u16 = SIDE * 2;

fn row(fill: Option<Rgb>) -> Paragraph {
    Paragraph {
        inset: 30,
        end_inset: 20,
        line_height: 18,
        line_halves: 36,
        before: 2,
        after: 2,
        decoration: Some(TextDecoration::Background {
            color: CARD,
            radius: 8,
            padding_x: 13,
            padding_y: 9,
            border: Some(EDGE),
        }),
        fill: fill.map(|color| LineFill {
            color,
            above: 2,
            below: 2,
        }),
        ..Paragraph::default()
    }
}

fn matches_once_rounded(a: Rgb, b: Rgb) -> bool {
    [(a.0, b.0), (a.1, b.1), (a.2, b.2)]
        .into_iter()
        .all(|(a, b)| a.abs_diff(b) <= 3)
}

struct Text {
    storage: Retained<NSTextStorage>,
    layout: Retained<NSLayoutManager>,
    container: Retained<NSTextContainer>,
    _lines: Retained<crate::macos::document::lines::Lines>,
}

impl Text {
    fn new(rows: &[(&str, Option<Paragraph>)]) -> Self {
        let mut body = TextBuffer::default();
        for &(text, layout) in rows {
            body.set_paragraph(layout);
            body.push_styled(
                text,
                TextStyle {
                    size: 12,
                    foreground: Some(Rgb(255, 255, 255)),
                    ..TextStyle::default()
                },
            );
        }
        let storage = NSTextStorage::new();
        let layout = NSLayoutManager::new();
        let lines = crate::macos::document::lines::Lines::attach(&layout);
        let container =
            NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(SIDE.into(), 0.));
        layout.addTextContainer(&container);
        storage.addLayoutManager(&layout);
        crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);
        Self {
            storage,
            layout,
            container,
            _lines: lines,
        }
    }

    fn geometry(&self) -> Geometry<'_> {
        Geometry {
            storage: &self.storage,
            layout: &self.layout,
            container: &self.container,
            origin: NSPoint::new(0., 10.),
        }
    }

    fn card(&self) -> (NSRect, NSRange, Vec<(f64, f64, Rgb)>) {
        let geometry = self.geometry();
        let all = NSRange::new(0, self.storage.length());
        let [(range, shape)] = runs(&self.storage, all)[..] else {
            panic!("one card")
        };
        let (card, _) = geometry.rect(shape, content(&self.storage, range)).unwrap();
        let bands = bands(&geometry, range, all, card)
            .into_iter()
            .map(|(rect, ink)| {
                assert_eq!(
                    (rect.origin.x, rect.size.width),
                    (card.origin.x, card.size.width)
                );
                (rect.origin.y, rect.origin.y + rect.size.height, ink)
            })
            .collect();
        (card, range, bands)
    }

    fn render(&self) -> Pixels {
        self.render_in_strips(SIDE)
    }

    fn render_in_strips(&self, tall: u16) -> Pixels {
        let side = isize::from(PIXELS.cast_signed());
        // SAFETY: AppKit allocates the planes, and the color space is a constant.
        let image = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), side, side, 8, 4, true, false,
                NSDeviceRGBColorSpace, side * 4, 32,
            )
        }
        .expect("bitmap");
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&image)
            .expect("context")
            .CGContext();
        let flipped = NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, true);
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&flipped));
        let flip = NSAffineTransform::transform();
        flip.translateXBy_yBy(0., f64::from(PIXELS));
        flip.scaleXBy_yBy(2., -2.);
        flip.concat();
        let geometry = self.geometry();
        for top in (0..SIDE).step_by(tall.into()) {
            let dirty = NSRect::new(
                NSPoint::new(0., top.into()),
                NSSize::new(SIDE.into(), tall.into()),
            );
            NSGraphicsContext::saveGraphicsState_class();
            NSBezierPath::clipRect(dirty);
            paint(&geometry, dirty);
            NSGraphicsContext::restoreGraphicsState_class();
        }
        let glyphs = self.layout.glyphRangeForTextContainer(&self.container);
        self.layout
            .drawGlyphsForGlyphRange_atPoint(glyphs, geometry.origin);
        NSGraphicsContext::restoreGraphicsState_class();
        let bytes = usize::from(PIXELS) * usize::from(PIXELS) * 4;
        // SAFETY: The bitmap above owns this many bytes and outlives the copy.
        let bytes = unsafe { std::slice::from_raw_parts(image.bitmapData(), bytes) };
        Pixels(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| Rgb(pixel[0], pixel[1], pixel[2]))
                .collect(),
        )
    }
}

struct Pixels(Vec<Rgb>);

impl Pixels {
    fn at(&self, x: f64, y: f64) -> Rgb {
        let index = |points: f64| {
            (0..PIXELS)
                .find(|pixel| f64::from(*pixel) + 1. > points * 2.)
                .map(usize::from)
                .expect("a point inside the image")
        };
        self.0[index(y) * usize::from(PIXELS) + index(x)]
    }
}

#[test]
fn a_band_covers_wrapped_and_empty_rows_and_leaves_context_rows_bare() {
    assert_eq!(
        decode(&encode(&row(Some(ADDED))).unwrap()),
        row(Some(ADDED)).fill
    );
    assert_eq!(encode(&row(None)), None);
    let long = "+ a line long enough that it has to wrap inside the card\n";
    let text = Text::new(&[
        ("Edited\n", None),
        ("  kept\n", Some(row(None))),
        ("- gone\n", Some(row(Some(REMOVED)))),
        (long, Some(row(Some(ADDED)))),
        ("\n", Some(row(Some(ADDED)))),
        ("  kept\n", Some(row(None))),
        (
            "+ last",
            Some(Paragraph {
                after: 24,
                ..row(Some(ADDED))
            }),
        ),
        ("\n", None),
        ("Next", None),
    ]);
    let (card, range, found) = text.card();
    let [(removed, middle, REMOVED), (added, end, ADDED), (last, bottom, ADDED)] = found[..] else {
        panic!("three bands, found {found:?}")
    };
    assert_eq!(removed - card.origin.y, 9. + 18. + 2.);
    assert_eq!(middle - removed, 22.);
    assert_eq!(added, middle, "a removed row meets the added row after it");
    let wrapped = end - added - 22.;
    assert!(
        wrapped >= 2. * 18. + 4.,
        "the wrapped row is {wrapped} points"
    );
    assert_eq!((wrapped - 4.) % 18., 0.);
    assert_eq!(last - end, 22., "the context row between them has no band");
    assert_eq!(
        bottom - last,
        22.,
        "outer spacing does not stretch the band"
    );
    assert!(bottom < card.origin.y + card.size.height);
    let copied = text.storage.string().substringWithRange(range).to_string();
    assert!(copied.starts_with("  kept\n- gone\n+ a line") && copied.contains("card\n\n  kept"));
}

#[test]
fn a_card_draws_its_bands_under_its_border_separator_and_text() {
    let ruled = Paragraph {
        separator: Some(Separator {
            color: RULE,
            inset: 17,
            end_inset: 7,
            offset: 6,
        }),
        ..row(Some(REMOVED))
    };
    let text = Text::new(&[
        ("\n", None),
        ("+ first\n", Some(row(Some(ADDED)))),
        ("- ruled\n", Some(ruled)),
        ("  kept", Some(row(None))),
    ]);
    let (card, _, found) = text.card();
    let [(first, middle, _), (_, end, _)] = found[..] else {
        panic!("two bands, found {found:?}")
    };
    let pixels = text.render();
    let at = |x, y| pixels.at(x, y);
    let left = card.origin.x;
    let right = left + card.size.width;
    let bare = Rgb(0, 0, 0);
    for (y, ink) in [
        (first + 3., ADDED),
        (middle + 3., REMOVED),
        (end + 3., CARD),
    ] {
        for (x, want) in [
            (left - 2., bare),
            (left + 0.25, EDGE),
            (left + 1.5, ink),
            (right - 2., ink),
            (right - 0.75, EDGE),
            (right + 1.5, bare),
        ] {
            assert!(
                matches_once_rounded(at(x, y), want),
                "{:?} at {x}, {y}, not {want:?}",
                at(x, y)
            );
        }
    }
    let rule = middle + 2. + 6.;
    assert!(
        matches_once_rounded(at(right - 6., rule + 0.25), RULE),
        "a separator is under a band"
    );
    let bright = (0..60).any(|step| {
        let Rgb(r, g, b) = at(37. + f64::from(step) / 2., first + 13.);
        r.min(g).min(b) > 150
    });
    assert!(bright, "the text is under its band");
}

#[test]
fn a_band_stays_inside_the_rounded_corners_of_its_card() {
    let tall = Paragraph {
        fill: Some(LineFill {
            color: ADDED,
            above: 40,
            below: 40,
        }),
        ..row(None)
    };
    let text = Text::new(&[("\n", None), ("+ only", Some(tall))]);
    let (card, _, _) = text.card();
    let pixels = text.render();
    let at = |x, y| pixels.at(x, y);
    let (left, top) = (card.origin.x, card.origin.y);
    let (right, bottom) = (left + card.size.width, top + card.size.height);
    for (x, y) in [
        (left + 0.75, top + 0.75),
        (right - 1.25, top + 0.75),
        (left + 0.75, bottom - 1.25),
        (right - 1.25, bottom - 1.25),
        (left + 60., top - 2.),
        (left + 60., bottom + 2.),
    ] {
        assert_eq!(at(x, y), Rgb(0, 0, 0), "a band leaves its card at {x}, {y}");
    }
    assert_eq!(at(left + 100., bottom - 3.), ADDED);
}

#[test]
fn a_card_redrawn_in_strips_matches_one_drawn_at_once() {
    let long = "+ a line long enough that it has to wrap inside the card\n";
    let text = Text::new(&[
        ("\n", None),
        (long, Some(row(Some(ADDED)))),
        ("\n", Some(row(Some(REMOVED)))),
        ("  kept\n", Some(row(None))),
        ("+ last", Some(row(Some(ADDED)))),
    ]);
    let (whole, strips) = (text.render(), text.render_in_strips(3));
    let differs = whole
        .0
        .iter()
        .zip(&strips.0)
        .position(|(a, b)| !matches_once_rounded(*a, *b));
    assert_eq!(differs, None, "the first pixel a strip draws differently");
}

#[test]
fn a_card_with_its_own_padding_on_each_side_keeps_its_bands_and_corners() {
    let padding = CardPadding {
        left: 25,
        top: 4,
        right: 6,
        bottom: 3,
    };
    let sided = |fill| Paragraph {
        card_padding: Some(padding),
        ..row(fill)
    };
    let (even, _, _) = Text::new(&[
        ("\n", None),
        ("+ first\n", Some(row(Some(ADDED)))),
        ("- last", Some(row(Some(REMOVED)))),
    ])
    .card();
    let text = Text::new(&[
        ("\n", None),
        ("+ first\n", Some(sided(Some(ADDED)))),
        ("- last", Some(sided(Some(REMOVED)))),
    ]);
    let (card, _, found) = text.card();
    let edges = |card: NSRect| {
        let (left, top) = (card.origin.x, card.origin.y);
        [left, top, left + card.size.width, top + card.size.height]
    };
    let (even, sides) = (edges(even), edges(card));
    assert_eq!(
        [
            even[0] - sides[0],
            even[1] - sides[1],
            sides[2] - even[2],
            sides[3] - even[3]
        ],
        [25. - 13., 4. - 9., 6. - 13., 3. - 9.],
        "each side moves by its own padding"
    );
    assert_eq!(found.len(), 2);
    let pixels = text.render();
    let [left, top, right, bottom] = sides;
    for (x, y) in [
        (left + 0.75, top + 0.75),
        (right - 1.25, top + 0.75),
        (left + 0.75, bottom - 1.25),
        (right - 1.25, bottom - 1.25),
    ] {
        assert_eq!(pixels.at(x, y), Rgb(0, 0, 0), "square corner at {x}, {y}");
    }
    for x in [left + 1.5, right - 2.] {
        assert!(matches_once_rounded(pixels.at(x, top + 11.), ADDED));
        assert!(matches_once_rounded(pixels.at(x, bottom - 11.), REMOVED));
    }
}
