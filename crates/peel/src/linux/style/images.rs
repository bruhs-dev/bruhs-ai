mod decode;
#[cfg(test)]
mod tests;

use crate::{DocumentImage, Paragraph, Rect, Rgb, TextDecoration};
use gtk::{cairo, gdk_pixbuf::Pixbuf, prelude::*, TextWindowType::Text};
use std::{
    cell::RefCell,
    f64::consts::{FRAC_PI_2, PI, TAU},
    rc::Rc,
};

#[derive(Default)]
pub(super) struct Images(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    captions: Vec<Caption>,
    cache: decode::Cache,
}

struct Caption {
    line: i32,
    image: DocumentImage,
    inset: u16,
    end_inset: u16,
    gap: u16,
    height: u16,
    after: u16,
    fill: Option<Rgb>,
}

impl Images {
    pub(super) fn connect(&self, view: &gtk::TextView) {
        let images = self.0.clone();
        view.connect_local("draw", true, move |args| {
            let mut state = images.borrow_mut();
            if !state.captions.is_empty() {
                let view = args[0].get::<gtk::TextView>().expect("document");
                let cr = args[1].get::<cairo::Context>().expect("draw context");
                state.draw(&view, &cr);
            }
            Some(false.to_value())
        });
    }

    pub(super) fn reset(&self, replacement: bool) {
        let mut state = self.0.borrow_mut();
        state.captions.clear();
        if replacement {
            state.cache = decode::Cache::default();
        }
    }

    pub(super) fn append(
        &self,
        buffer: &gtk::TextBuffer,
        paragraph: Paragraph,
        text: &str,
        mut end: gtk::TextIter,
    ) {
        let Some(TextDecoration::Image {
            image,
            height,
            gap,
            fill,
        }) = paragraph.decoration
        else {
            return;
        };
        let caption = text.trim_end_matches(['\n', '\r', '\u{2029}']);
        if caption.is_empty()
            || height == 0
            || paragraph.after > 2048
            || height.saturating_add(gap) > paragraph.after
        {
            return;
        }
        end.backward_chars(
            i32::try_from(text[caption.len()..].chars().count()).expect("GTK text length"),
        );
        let line = end.line();
        let mut state = self.0.borrow_mut();
        if state
            .captions
            .last()
            .is_some_and(|previous| previous.line == line)
            || !image
                .bytes()
                .is_some_and(|bytes| decode::format(&bytes).is_some())
        {
            return;
        }
        let after = paragraph.after;
        let table = buffer.tag_table().expect("document tag table");
        let name = format!("peel-image-{after}");
        let tag = table.lookup(&name).unwrap_or_else(|| {
            let tag = gtk::TextTag::new(Some(&name));
            tag.set_pixels_below_lines(i32::from(after));
            table.add(&tag);
            tag
        });
        buffer.apply_tag(&tag, &buffer.iter_at_line(line), &end);
        state.captions.push(Caption {
            line,
            image,
            inset: paragraph.inset,
            end_inset: paragraph.end_inset,
            gap,
            height,
            after,
            fill,
        });
    }
}

impl State {
    fn draw(&mut self, view: &gtk::TextView, cr: &cairo::Context) {
        let Some(window) = TextViewExt::window(view, Text) else {
            return;
        };
        if !gtk::cairo_should_draw_window(cr, &window) || cr.save().is_err() {
            return;
        }
        gtk::cairo_transform_to_window(cr, view, &window);
        let width = window.width();
        let height = window.height();
        cr.rectangle(0., 0., f64::from(width), f64::from(height));
        cr.clip();
        let buffer = view.buffer().expect("document buffer");
        let (first, _) = view.line_at_y(view.visible_rect().y());
        let start = self.captions.partition_point(|c| c.line < first.line());
        for caption in &self.captions[start..] {
            let (y, h) = view.line_yrange(&buffer.iter_at_line(caption.line));
            let (_, y) = view.buffer_to_window_coords(Text, 0, y + h - i32::from(caption.after));
            let top = y + i32::from(caption.gap);
            if top >= height {
                break;
            }
            let left = view.left_margin() + i32::from(caption.inset);
            let room = width - left - view.right_margin() - i32::from(caption.end_inset);
            if room <= 0 || top + i32::from(caption.height) <= 0 {
                continue;
            }
            let frame = Rect {
                x: f64::from(left),
                y: f64::from(top),
                width: f64::from(room),
                height: f64::from(caption.height),
            };
            if let Some(image) = self.cache.get(caption.image) {
                paint(cr, &image, frame, caption.fill);
            }
        }
        let _ = cr.restore();
    }
}

fn fitted(frame: Rect, width: i32, height: i32) -> Rect {
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = (frame.width / w).min(frame.height / h);
    Rect {
        x: frame.x + (frame.width - w * scale) / 2.,
        y: frame.y + (frame.height - h * scale) / 2.,
        width: w * scale,
        height: h * scale,
    }
}

fn paint(cr: &cairo::Context, image: &Pixbuf, frame: Rect, fill: Option<Rgb>) {
    if cr.save().is_err() {
        return;
    }
    let radius = 6_f64.min(frame.width / 2.).min(frame.height / 2.);
    let left = frame.x + radius;
    let right = frame.x + frame.width - radius;
    let top = frame.y + radius;
    let bottom = frame.y + frame.height - radius;
    cr.new_sub_path();
    cr.arc(right, top, radius, -FRAC_PI_2, 0.);
    cr.arc(right, bottom, radius, 0., FRAC_PI_2);
    cr.arc(left, bottom, radius, FRAC_PI_2, PI);
    cr.arc(left, top, radius, PI, TAU - FRAC_PI_2);
    cr.close_path();
    cr.clip();
    if let Some(fill) = fill {
        let (r, g, b) = super::components(fill);
        cr.set_source_rgb(r, g, b);
        let _ = cr.paint();
    }
    let target = fitted(frame, image.width(), image.height());
    cr.rectangle(target.x, target.y, target.width, target.height);
    cr.clip();
    cr.translate(target.x, target.y);
    cr.scale(
        target.width / f64::from(image.width()),
        target.height / f64::from(image.height()),
    );
    cr.set_source_pixbuf(image, 0., 0.);
    cr.source().set_extend(cairo::Extend::Pad);
    let _ = cr.paint();
    let _ = cr.restore();
}
