use super::*;
use crate::{ControlStyle, TextBuffer, TextStyle};
use gtk::gdk_pixbuf::Colorspace;

#[test]
fn aspect_fit_centers_the_picture_and_clips_the_fill_to_the_box() {
    let frame = Rect {
        x: 10.,
        y: 10.,
        width: 60.,
        height: 40.,
    };
    assert_eq!(
        fitted(frame, 120, 40),
        Rect {
            x: 10.,
            y: 20.,
            width: 60.,
            height: 20.
        }
    );
    assert_eq!(
        fitted(frame, 1, 2),
        Rect {
            x: 30.,
            y: 10.,
            width: 20.,
            height: 40.
        }
    );
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 80, 60).unwrap();
    let image = Pixbuf::new(Colorspace::Rgb, false, 8, 1, 2).unwrap();
    image.fill(0xff0000ff);
    paint(
        &cairo::Context::new(&surface).unwrap(),
        &image,
        frame,
        Some(Rgb(0, 255, 0)),
    );
    let stride = usize::try_from(surface.stride()).unwrap();
    let data = surface.data().unwrap();
    let pixel = |x: usize, y: usize| {
        let offset = y * stride + x * 4;
        u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap())
    };
    assert_eq!(pixel(40, 30), 0xffff0000);
    assert_eq!(pixel(20, 30), 0xff00ff00);
    assert_eq!(pixel(10, 10), 0);
    assert_eq!(pixel(40, 9), 0);
}

#[test]
#[ignore = "requires a GTK display (Xvfb is sufficient)"]
fn caption_spacing_preserves_streamed_text_selection_find_and_copy_offsets() {
    gtk::init().unwrap();
    let view = gtk::TextView::new();
    let mut document = super::super::Document::default();
    document.connect(&view, "reply");
    let image = Pixbuf::new(Colorspace::Rgb, false, 8, 2, 3).unwrap();
    image.fill(0x123456ff);
    let id = DocumentImage::new(image.save_to_bufferv("png", &[]).unwrap().into()).unwrap();
    let mut text = TextBuffer::default();
    text.push("🍊\n");
    text.set_paragraph(Some(Paragraph {
        after: 376,
        decoration: Some(TextDecoration::Image {
            image: id,
            height: 360,
            gap: 8,
            fill: None,
        }),
        ..Paragraph::default()
    }));
    text.push_styled("café", TextStyle::default());
    document.sync::<()>(&view, &text.snapshot(), &[], None);
    let buffer = view.buffer().unwrap();
    buffer.select_range(&buffer.iter_at_offset(2), &buffer.iter_at_offset(6));
    text.push_styled("\n", TextStyle::default());
    text.set_paragraph(None);
    text.push("next\ncopy");
    let snapshot = text.snapshot();
    document.sync::<()>(&view, &snapshot, &[], None);
    assert_eq!(document.images.0.borrow().captions.len(), 1);
    let window = gtk::OffscreenWindow::new();
    view.set_size_request(400, 500);
    window.add(&view);
    window.show_all();
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 400, 500).unwrap();
    view.draw(&cairo::Context::new(&surface).unwrap());
    let (_, height) = view.line_yrange(&buffer.iter_at_line(1));
    assert!(height > 376);
    let pixels = surface.data().unwrap();
    assert!(pixels
        .as_chunks::<4>()
        .0
        .contains(&0xff123456_u32.to_ne_bytes()));
    let spacing = |line| {
        buffer
            .iter_at_line(line)
            .tags()
            .into_iter()
            .map(|tag| tag.pixels_below_lines())
            .max()
            .unwrap_or(0)
    };
    assert_eq!(spacing(1), 376);
    assert_eq!(spacing(2), 0);
    let selected = || {
        let (a, b) = buffer.selection_bounds().unwrap();
        buffer.text(&a, &b, true).unwrap().to_string()
    };
    assert_eq!(selected(), "café");
    let find = ControlStyle {
        search_match: Some(7..11),
        ..Default::default()
    };
    document.sync::<()>(&view, &snapshot, &[], Some(&find));
    assert_eq!(selected(), "next");
    document.sync::<()>(&view, &snapshot, &[], None);
    assert_eq!(selected(), "café");
    let all = buffer
        .slice(&buffer.start_iter(), &buffer.end_iter(), true)
        .unwrap();
    assert_eq!(all.as_str(), "🍊\ncafé\nnext\ncopy");
    let reveal = crate::HoverReveal {
        hover: 0..17,
        shown: 13..17,
    };
    assert_eq!(
        crate::copied_without_reveals(&all, 0..17, &[reveal]).as_deref(),
        Some("🍊\ncafé\nnext")
    );
    id.release();
    let mut other = TextBuffer::default();
    other.push_snapshot(&snapshot);
    document.sync::<()>(&view, &other.snapshot(), &[], None);
    assert!(document.images.0.borrow().captions.is_empty());
    assert_eq!(spacing(1), 0);
}
