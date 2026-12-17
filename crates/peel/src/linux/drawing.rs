use super::{send, Event};
use crate::{DrawEvent, DrawItem, Drawing, Key, Rect};
use gtk::{
    cairo, gdk,
    gdk_pixbuf::Pixbuf,
    glib::{self, translate::ToGlibPtr},
    pango,
    prelude::*,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[link(name = "pangocairo-1.0")]
unsafe extern "C" {
    fn pango_cairo_show_layout(cr: *mut cairo::ffi::cairo_t, layout: *mut pango::ffi::PangoLayout);
}

#[derive(Default)]
struct State {
    drawing: Option<Drawing>,
    images: HashMap<*const u8, Option<Pixbuf>>,
}
#[derive(Clone, Default)]
pub(super) struct Layer(Rc<RefCell<State>>);
impl Layer {
    pub(super) fn attach(area: &gtk::DrawingArea, key: Key, frame: &Drawing) -> Self {
        let layer = Self::default();
        layer.sync(area, frame);
        area.set_can_focus(true);
        use gdk::EventMask as Mask;
        area.add_events(
            Mask::BUTTON_PRESS_MASK
                | Mask::BUTTON_RELEASE_MASK
                | Mask::BUTTON1_MOTION_MASK
                | Mask::BUTTON2_MOTION_MASK
                | Mask::SCROLL_MASK
                | Mask::SMOOTH_SCROLL_MASK,
        );
        area.connect_button_press_event(move |area, event| {
            if !matches!(event.button(), 1 | 2) {
                return glib::Propagation::Proceed;
            }
            area.grab_focus();
            let (x, y) = event.position();
            let clicks = match event.event_type() {
                gdk::EventType::DoubleButtonPress => 2,
                gdk::EventType::TripleButtonPress => 3,
                _ => 1,
            };
            send(Event::Draw(
                Some(key),
                DrawEvent::Press {
                    x,
                    y,
                    clicks,
                    pan: event.button() == 2,
                    shift: event.state().contains(gdk::ModifierType::SHIFT_MASK),
                },
            ))
            .into()
        });
        area.connect_motion_notify_event(move |_, event| {
            if !event
                .state()
                .intersects(gdk::ModifierType::BUTTON1_MASK | gdk::ModifierType::BUTTON2_MASK)
            {
                return glib::Propagation::Proceed;
            }
            let (x, y) = event.position();
            send(Event::Draw(Some(key), DrawEvent::Drag { x, y })).into()
        });
        area.connect_button_release_event(move |_, event| {
            if !matches!(event.button(), 1 | 2) {
                return glib::Propagation::Proceed;
            }
            let (x, y) = event.position();
            send(Event::Draw(Some(key), DrawEvent::Release { x, y })).into()
        });
        area.connect_grab_broken_event(move |_, _| {
            send(Event::Draw(Some(key), DrawEvent::Cancel));
            glib::Propagation::Proceed
        });
        area.connect_scroll_event(move |_, event| {
            use gdk::ScrollDirection as Dir;
            let (dx, dy) = match event.direction() {
                Dir::Up => (0., -1.),
                Dir::Down => (0., 1.),
                Dir::Left => (-1., 0.),
                Dir::Right => (1., 0.),
                Dir::Smooth => event.delta(),
                _ => return glib::Propagation::Proceed,
            };
            let (x, y) = event.position();
            send(Event::Draw(
                Some(key),
                DrawEvent::Scroll {
                    x,
                    y,
                    dx: dx * 40.,
                    dy: dy * 40.,
                    zoom: event.state().contains(gdk::ModifierType::CONTROL_MASK),
                },
            ))
            .into()
        });
        let shown = layer.clone();
        area.connect_draw(move |view, cr| {
            let mut state = shown.0.borrow_mut();
            let State { drawing, images } = &mut *state;
            if let Some(frame) = drawing {
                color(cr, frame.background);
                let _ = cr.paint();
                for item in frame.items.iter() {
                    paint(view, cr, images, item);
                }
            }
            glib::Propagation::Stop
        });
        layer
    }
    pub(super) fn sync(&self, area: &gtk::DrawingArea, frame: &Drawing) {
        let mut state = self.0.borrow_mut();
        if state
            .drawing
            .as_ref()
            .is_some_and(|old| old.same_snapshot(frame))
        {
            return;
        }
        if !state.images.is_empty() {
            let keys = frame.image_keys();
            state.images.retain(|id, _| keys.contains(id));
        }
        state.drawing = Some(frame.clone());
        area.queue_draw();
    }
}

fn color(cr: &cairo::Context, value: [u8; 4]) {
    let [r, g, b, a] = value.map(|v| f64::from(v) / 255.);
    cr.set_source_rgba(r, g, b, a);
}
fn local(cr: &cairo::Context, r: &Rect, angle: f64, draw: impl FnOnce()) {
    if ![r.x, r.y, r.width, r.height, angle]
        .into_iter()
        .all(f64::is_finite)
        || r.width <= 0.
        || r.height <= 0.
        || cr.save().is_err()
    {
        return;
    }
    cr.translate(r.x + r.width / 2., r.y + r.height / 2.);
    cr.rotate(angle);
    cr.translate(-r.width / 2., -r.height / 2.);
    draw();
    let _ = cr.restore();
}
fn paint(
    view: &gtk::DrawingArea,
    cr: &cairo::Context,
    images: &mut HashMap<*const u8, Option<Pixbuf>>,
    item: &DrawItem,
) {
    match item {
        DrawItem::Path {
            points,
            closed,
            fill,
            stroke,
        } => {
            let Some(&(x, y)) = points.first() else {
                return;
            };
            if !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
                return;
            }
            cr.new_path();
            cr.move_to(x, y);
            for &(x, y) in &points[1..] {
                cr.line_to(x, y)
            }
            if *closed {
                cr.close_path();
            }
            if let Some(ink) = fill {
                color(cr, *ink);
                let _ = cr.fill_preserve();
            }
            if let Some((ink, width)) = stroke.filter(|(_, w)| w.is_finite() && *w > 0.) {
                color(cr, ink);
                cr.set_line_width(width);
                let _ = cr.stroke();
            } else {
                cr.new_path();
            }
        }
        DrawItem::Text {
            bounds,
            rotation,
            text,
            color: ink,
            size,
            centered,
        } => {
            if text.is_empty() || text.contains('\0') || !size.is_finite() || *size <= 0. {
                return;
            }
            local(cr, bounds, *rotation, || {
                let layout = view.create_pango_layout(Some(text));
                let mut font = pango::FontDescription::from_string("Sans");
                font.set_absolute_size(*size * f64::from(pango::SCALE));
                layout.set_font_description(Some(&font));
                let (w, h) = layout.size();
                let units = f64::from(pango::SCALE);
                cr.move_to(
                    if *centered {
                        (bounds.width - f64::from(w) / units) / 2.
                    } else {
                        0.
                    },
                    (bounds.height - f64::from(h) / units) / 2.,
                );
                color(cr, *ink);
                // SAFETY: The Cairo context and Pango layout are live on the GTK drawing thread.
                unsafe { pango_cairo_show_layout(cr.to_raw_none(), layout.to_glib_none().0) }
            })
        }
        DrawItem::Image {
            bounds,
            rotation,
            bytes,
        } => {
            let image = images.entry(bytes.as_ptr()).or_insert_with(|| {
                let loader = gtk::gdk_pixbuf::PixbufLoader::new();
                let loaded = loader.write(bytes);
                loader.close().ok()?;
                loaded.ok()?;
                loader.pixbuf()
            });
            if let Some(image) = image {
                local(cr, bounds, *rotation, || {
                    cr.scale(
                        bounds.width / f64::from(image.width()),
                        bounds.height / f64::from(image.height()),
                    );
                    cr.set_source_pixbuf(image, 0., 0.);
                    let _ = cr.paint();
                });
            }
        }
    }
}
