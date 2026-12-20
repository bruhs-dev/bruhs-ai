use super::*;

#[test]
#[ignore = "requires a GTK display (Xvfb is sufficient)"]
fn draggable_row_double_click_cancels_the_second_press_and_edits_once() {
    use glib::translate::ToGlibPtr;
    gtk::init().unwrap();
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    let layout = gtk::Layout::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    let list = List::new("rows", false, true, false);
    let table = &list.table;
    table.set_size_request(240, 100);
    layout.put(table, 0, 0);
    window.add(&layout);
    window.set_default_size(240, 100);
    list.sync(
        &Rows::new([crate::Item::new(17, "Thread")]).unwrap(),
        Some(17),
        false,
    );
    window.show_all();
    while glib::MainContext::default().iteration(false) {}
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = calls.clone();
    let editable = Rc::new(Cell::new(true));
    let edit = editable.clone();
    let previous = crate::linux::HANDLER.replace(Some(Rc::new(move |event| {
        log.borrow_mut().push(match event {
            Event::Row(crate::RowPointer::Press("rows", 17, ..)) => "press",
            Event::Row(crate::RowPointer::Cancel) => "cancel",
            Event::Input("rows", Input::Open(17)) => "open",
            Event::Input("rows", Input::DoubleClick(17)) if edit.get() => "edit",
            _ => return false,
        });
        true
    })));
    let pointer = table
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer());
    let click = |kind| {
        let mut event = gdk::Event::new(kind)
            .downcast::<gdk::EventButton>()
            .unwrap();
        event.as_mut().window = table.bin_window().unwrap().to_glib_full();
        event.as_mut().button = 1;
        event.as_mut().x = 24.;
        event.as_mut().y = 8.;
        event.set_device(pointer.as_ref());
        let event: &gdk::Event = &event;
        let signal = if kind == gdk::EventType::ButtonRelease {
            "button-release-event"
        } else {
            "button-press-event"
        };
        table.emit_by_name::<bool>(signal, &[event]);
    };
    use gdk::EventType::{ButtonPress, ButtonRelease, DoubleButtonPress};
    let sequence = [
        ButtonPress,
        ButtonRelease,
        ButtonPress,
        DoubleButtonPress,
        ButtonRelease,
    ];
    sequence.into_iter().for_each(click);
    let handled = calls.take();
    editable.set(false);
    sequence.into_iter().for_each(click);
    crate::linux::HANDLER.replace(previous);
    window.close();
    assert_eq!(
        handled,
        ["press", "open", "press", "cancel", "edit"],
        "draggable GTK row swallowed double-click"
    );
    assert_eq!(
        *calls.borrow(),
        ["press", "open", "press", "cancel", "open"],
        "a row without an editor should still open"
    );
}
