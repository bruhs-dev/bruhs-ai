use super::super::*;
use super::{decode, encode, marks, place};
use crate::{RunFrame, RunMark, TextBuffer, TextStyle};
use objc2::AllocAnyThread;
use objc2_app_kit::{
    NSAffineTransformNSAppKitAdditions, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext,
};
use objc2_foundation::NSAffineTransform;

const CARD: Rgb = Rgb(20, 18, 16);
const BAND: Rgb = Rgb(20, 60, 24);
const EDGE: Rgb = Rgb(200, 190, 180);
const RED: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" fill="#FF0000"/></svg>"##;
const TITLE: &str = "3 changed files +6";
const BUTTON: &str = "Open diff";

fn row() -> Paragraph {
    Paragraph {
        inset: 42,
        first_line_inset: Some(38),
        end_inset: 20,
        trailing: Some(crate::Trailing { end: 20, gap: None }),
        line_height: 34,
        line_halves: 68,
        decoration: Some(TextDecoration::Background {
            color: CARD,
            radius: 8,
            padding_x: 20,
            padding_y: 4,
            border: None,
        }),
        card_padding: Some(CardPadding {
            left: 42,
            top: 4,
            right: 20,
            bottom: 4,
        }),
        fill: Some(crate::LineFill {
            color: BAND,
            above: 0,
            below: 0,
        }),
        ..Paragraph::default()
    }
}

const ARROW: RunMark = RunMark {
    svg: RED,
    size: 14,
    gap: 6,
    frame: None,
};

const FRAMED: RunMark = RunMark {
    svg: RED,
    size: 12,
    gap: 6,
    frame: Some(RunFrame {
        border: EDGE,
        radius: 8,
        height: 28,
        padding: 11,
    }),
};

fn heading() -> Vec<(&'static str, Paragraph)> {
    let mark = |mark| Paragraph {
        mark: Some(mark),
        ..row()
    };
    vec![
        ("3 changed files", mark(ARROW)),
        (" +6", mark(ARROW)),
        ("\t", row()),
        (BUTTON, mark(FRAMED)),
        ("\n", mark(FRAMED)),
        ("next", row()),
    ]
}

pub(in crate::macos::decoration) struct Page {
    pub storage: Retained<NSTextStorage>,
    pub layout: Retained<NSLayoutManager>,
    pub container: Retained<NSTextContainer>,
    _lines: Retained<crate::macos::document::lines::Lines>,
}

impl Page {
    pub fn new(width: f64, rows: &[(&str, Paragraph)]) -> Self {
        let mut body = TextBuffer::default();
        for &(text, layout) in rows {
            body.set_paragraph(Some(layout));
            let shade = 255 - u8::try_from(text.len()).unwrap_or(0);
            body.push_styled(
                text,
                TextStyle {
                    size: 12,
                    foreground: Some(Rgb(255, 255, shade)),
                    ..TextStyle::default()
                },
            );
        }
        let storage = NSTextStorage::new();
        let layout = NSLayoutManager::new();
        let lines = crate::macos::document::lines::Lines::attach(&layout);
        let container =
            NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, 1e6));
        container.setLineFragmentPadding(0.);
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

    pub fn resize(&self, width: f64) {
        self.container.setContainerSize(NSSize::new(width, 1e6));
        super::super::trailing::fit(&self.storage, 0, width);
    }

    pub fn geometry(&self) -> Geometry<'_> {
        Geometry {
            storage: &self.storage,
            layout: &self.layout,
            container: &self.container,
            origin: NSPoint::ZERO,
        }
    }

    pub fn text(&self, needle: &str) -> NSRect {
        let body = self.storage.string().to_string();
        let start = body[..body.find(needle).expect("text")]
            .encode_utf16()
            .count();
        let range = NSRange::new(start, needle.encode_utf16().count());
        // SAFETY: A null actual-range pointer is allowed; the range is in bounds.
        let glyphs = unsafe {
            self.layout
                .glyphRangeForCharacterRange_actualCharacterRange(range, std::ptr::null_mut())
        };
        self.layout
            .boundingRectForGlyphRange_inTextContainer(glyphs, &self.container)
    }

    fn placed(&self) -> Vec<super::Placed> {
        let geometry = self.geometry();
        marks(&self.storage, NSRange::new(0, self.storage.length()))
            .into_iter()
            .map(|(range, mark)| place(&geometry, range, mark).expect("a laid out mark"))
            .collect()
    }
}

fn end(rect: NSRect) -> f64 {
    rect.origin.x + rect.size.width
}

#[test]
fn a_mark_round_trips_with_and_without_its_frame() {
    for mark in [ARROW, FRAMED] {
        let value = encode(&Paragraph {
            mark: Some(mark),
            ..row()
        })
        .unwrap();
        let read = decode(&value).unwrap();
        assert_eq!((read.size, read.gap), (mark.size, f64::from(mark.gap)));
        assert_eq!(
            read.frame
                .map(|f| (f.border, f.radius, f.height, f.padding)),
            mark.frame
                .map(|f| (f.border, f.radius.into(), f.height.into(), f.padding.into()))
        );
    }
    assert_eq!(encode(&row()), None);
}

#[test]
fn a_framed_run_ends_at_the_trailing_edge_at_every_width_and_clears_the_title() {
    let page = Page::new(700., &heading());
    for width in [700., 420., 333., 900.] {
        page.resize(width);
        let [arrow, button] = &page.placed()[..] else {
            panic!("two marks")
        };
        let (title, label) = (page.text(TITLE), page.text(BUTTON));
        let frame = button.frame.expect("a frame");
        assert_eq!(arrow.icon.origin.x, 18., "the arrow leaves its inset");
        assert!((end(label) - (width - 20.)).abs() < 0.01, "at {width}");
        assert!((end(frame) - (width - 9.)).abs() < 0.01, "at {width}");
        assert_eq!(frame.size.height, 28.);
        let whole = |points: f64| (points - points.round()).abs() < 0.01;
        assert!(whole(frame.origin.x), "a blurred edge at {width}");
        assert!((button.icon.origin.x - frame.origin.x - 11.).abs() < 0.01);
        assert_eq!(title.origin.y, label.origin.y, "wrapped at {width}");
        assert!(end(title) <= frame.origin.x, "overlap at {width}");
    }
}

#[test]
fn a_framed_run_that_does_not_fit_moves_whole_to_its_own_line() {
    let page = Page::new(700., &heading());
    let mut wrapped = false;
    for width in (170..330).step_by(3).rev() {
        page.resize(width.into());
        let (title, open, diff) = (page.text("3"), page.text("Open"), page.text("diff"));
        assert_eq!(open.origin.y, diff.origin.y, "split at {width}");
        let count = page.text("+6");
        let room = decode(&encode(&heading()[3].1).unwrap()).unwrap().lead() + super::CLEAR;
        let frame = page.placed()[1].frame.expect("a frame");
        let same_line = count.origin.y == open.origin.y;
        assert!(
            !same_line || end(count) - room <= frame.origin.x - super::CLEAR + 0.01,
            "overlap at {width}"
        );
        assert!(frame.origin.x >= 0. && end(frame) <= f64::from(width));
        wrapped |= title.origin.y != open.origin.y;
    }
    assert!(wrapped, "no width made the button wrap");
}

#[test]
fn a_mark_over_several_colors_makes_room_once_and_leaves_words_together() {
    let page = Page::new(700., &heading());
    let plain = Page::new(700., &[(TITLE, row())]);
    let (words, count) = (page.text("3 changed files"), page.text("+6"));
    assert_eq!(words.size.width, plain.text("3 changed files").size.width);
    assert_eq!(count.origin.x, plain.text("+6").origin.x);
}

#[test]
fn a_wrapped_frame_hugs_its_label() {
    let page = Page::new(230., &heading());
    page.resize(230.);
    let (label, frame) = (page.text(BUTTON), page.placed()[1].frame.expect("a frame"));
    assert!(
        page.text(TITLE).origin.y < label.origin.y,
        "nothing wrapped"
    );
    assert!((end(frame) - end(label) - 11.).abs() < 0.01);
}

#[test]
fn a_mark_is_drawn_over_its_cards_fill_and_leaves_the_text_alone() {
    let page = Page::new(300., &heading());
    page.resize(300.);
    let side = 300;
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
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(
        &NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, true),
    ));
    let flip = NSAffineTransform::transform();
    flip.translateXBy_yBy(0., 300.);
    flip.scaleXBy_yBy(1., -1.);
    flip.concat();
    paint(
        &page.geometry(),
        NSRect::new(NSPoint::ZERO, NSSize::new(300., 300.)),
    );
    NSGraphicsContext::restoreGraphicsState_class();
    for placed in page.placed() {
        let rect = placed.icon;
        let sample = |x: f64| {
            let at = |points: f64| {
                (0u16..300)
                    .find(|p| f64::from(*p) + 1. > points)
                    .map(usize::from)
                    .expect("inside")
            };
            let (x, y) = (at(x), at(rect.origin.y + rect.size.height * 0.5));
            let first = (y * 300 + x) * 4;
            // SAFETY: The bitmap owns four bytes for every pixel and outlives the copy.
            let pixel = unsafe { std::slice::from_raw_parts(image.bitmapData().add(first), 4) };
            Rgb(pixel[0], pixel[1], pixel[2])
        };
        assert_eq!(sample(rect.origin.x + 5.), Rgb(255, 0, 0), "a hidden icon");
        assert_eq!(sample(rect.origin.x - 2.), BAND);
    }
    assert_eq!(
        page.storage.string().to_string(),
        format!("{TITLE}\t{BUTTON}\nnext")
    );
}
