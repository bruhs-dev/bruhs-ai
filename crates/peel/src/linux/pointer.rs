use super::{send, Event};
use gtk::{gdk, glib, prelude::*};

pub(super) fn track(window: &gtk::Window, layout: &gtk::Layout) {
    window.add_events(
        gdk::EventMask::POINTER_MOTION_MASK
            | gdk::EventMask::LEAVE_NOTIFY_MASK
            | gdk::EventMask::BUTTON_PRESS_MASK,
    );
    let moves = layout.downgrade();
    window.connect_motion_notify_event(move |_, event| {
        if let Some(point) = moves.upgrade().and_then(|l| at(&l, event.root())) {
            send(Event::Hover(Some(point)));
        }
        glib::Propagation::Proceed
    });
    window.connect_leave_notify_event(|_, event| {
        if event.detail() != gdk::NotifyType::Inferior {
            send(Event::Hover(None));
        }
        glib::Propagation::Proceed
    });
    let presses = layout.downgrade();
    window.connect_button_press_event(move |_, event| {
        let double = event.event_type() == gdk::EventType::DoubleButtonPress;
        match presses.upgrade().and_then(|l| at(&l, event.root())) {
            Some((x, y)) if double && event.button() == 1 => send(Event::DoubleClick(x, y)).into(),
            _ => glib::Propagation::Proceed,
        }
    });
}

fn at(layout: &gtk::Layout, (x, y): (f64, f64)) -> Option<(f64, f64)> {
    let (_, left, top) = layout.bin_window()?.origin();
    Some((x - f64::from(left), y - f64::from(top)))
}

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_reveals(&self) {
        for (key, shown) in self.session.reveals() {
            if let Some(mounted) = self.mounted.get(key) {
                mounted.responder().set_opacity(if shown { 1. } else { 0. });
            }
        }
    }
}
