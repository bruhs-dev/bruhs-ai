use super::*;

#[test]
fn decorations_round_trip_through_the_storage_attribute() {
    let layout = Paragraph {
        right_aligned: true,
        fit_background: true,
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
            padding: CardPadding {
                left: 12,
                top: 8,
                right: 12,
                bottom: 8,
            },
            border: Some(Rgb(1, 2, 3)),
            inset: 40.,
            end_inset: 12.,
            percent: 15.,
            right: true,
            fit: true,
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

#[test]
fn transcript_bubble_fits_before_the_next_disclosure_is_measured() {
    use crate::{TextBuffer, TextStyle};
    use objc2::AllocAnyThread;

    let prompt = "Review the fruit counter in the orchard.";
    let style = TextStyle {
        size: 13,
        ..TextStyle::default()
    };
    let mut body = TextBuffer::default();
    body.set_paragraph(Some(Paragraph {
        right_aligned: true,
        inset: 12,
        end_inset: 12,
        inset_percent: 15,
        line_height: 20,
        decoration: Some(TextDecoration::Background {
            color: Rgb(47, 41, 34),
            radius: 14,
            padding_x: 12,
            padding_y: 8,
            border: None,
        }),
        ..Paragraph::default()
    }));
    body.push_styled(prompt, style);
    body.push_styled("\n", style);
    let next = body.snapshot().utf16_len();
    body.set_paragraph(Some(Paragraph {
        line_height: 24,
        ..Paragraph::default()
    }));
    body.push_styled("Thought process", style);
    let storage = NSTextStorage::new();
    let layout = NSLayoutManager::new();
    let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(740., 0.));
    container.setLineFragmentPadding(0.);
    layout.addTextContainer(&container);
    storage.addLayoutManager(&layout);
    let position = |width| {
        container.setContainerSize(NSSize::new(width, 0.));
        crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);
        let glyph = layout.glyphIndexForCharacterAtIndex(next);
        // SAFETY: The first action character is in the mounted storage.
        unsafe {
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
        }
        .origin
        .y
    };
    let wide = position(740.);
    let narrow = position(natural(&storage, NSRange::new(0, prompt.len())) + 30.);
    assert!(
        narrow > wide + 10.,
        "Disclosure measured before the user bubble wrapped: {wide} to {narrow}"
    );
    assert!((position(740.) - wide).abs() < 0.5);
}
