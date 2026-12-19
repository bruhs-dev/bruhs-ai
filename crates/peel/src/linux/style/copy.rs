use crate::HoverReveal;
use gtk::{gdk, prelude::*};
use std::{cell::RefCell, rc::Rc};

pub(super) type Reveals = Rc<RefCell<Rc<[HoverReveal]>>>;

pub(super) fn connect(view: &gtk::TextView, reveals: Reveals) {
    view.connect_copy_clipboard(move |view| {
        let shown = reveals.borrow().clone();
        if shown.is_empty() {
            return;
        }
        let Some(buffer) = view.buffer() else {
            return;
        };
        let Some((left, right)) = buffer.selection_bounds() else {
            return;
        };
        let Some(text) = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true) else {
            return;
        };
        let text = text.to_string();
        let units = |at: &gtk::TextIter| {
            let count = usize::try_from(at.offset()).unwrap_or(0);
            text.chars().take(count).map(char::len_utf16).sum::<usize>()
        };
        let Some(copied) =
            crate::copied_without_reveals(&text, units(&left)..units(&right), &shown)
        else {
            return;
        };
        view.stop_signal_emission_by_name("copy-clipboard");
        view.clipboard(&gdk::SELECTION_CLIPBOARD).set_text(&copied);
    });
}
