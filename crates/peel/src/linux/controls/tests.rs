use super::*;

#[test]
#[ignore = "requires a GTK display (Xvfb or Weston)"]
fn editor_glyph_click_keeps_selection_across_an_emoji_and_a_line_break() {
    use glib::translate::ToGlibPtr;
    gtk::init().unwrap();
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    let view = gtk::TextView::new();
    window.add(&view);
    window.set_default_size(300, 110);
    let buffer = view.buffer().unwrap();
    let source = "- [x] 🍊\n- [ ] Review";
    buffer.set_text(source);
    let editor = Editor::new("draft", 1, &view);
    editor.command.set(Some(|source, selection, command| {
        let at = source.find("[ ]")? + 1;
        (command == edit::Command::Click(at)).then(|| edit::TextEdit {
            range: at..at + 1,
            text: "x".into(),
            selection,
        })
    }));
    window.show_all();
    while glib::MainContext::default().iteration(false) {}
    buffer.select_range(&buffer.iter_at_offset(7), &buffer.iter_at_offset(6));
    let updates = Rc::new(RefCell::new(Vec::new()));
    let output = updates.clone();
    let previous = crate::linux::HANDLER.replace(Some(Rc::new(move |event| {
        if let Event::Input("draft", Input::Edit(text)) = event {
            output.borrow_mut().push(text);
        }
        true
    })));
    let rect = view.iter_location(&buffer.iter_at_offset(11));
    let kind = gtk::TextWindowType::Text;
    let (x, y) = view.buffer_to_window_coords(
        kind,
        rect.x() + rect.width() / 2,
        rect.y() + rect.height() / 2,
    );
    let mut event = gdk::Event::new(gdk::EventType::ButtonPress)
        .downcast::<gdk::EventButton>()
        .unwrap();
    event.as_mut().window = TextViewExt::window(&view, kind).unwrap().to_glib_full();
    event.as_mut().button = 1;
    event.as_mut().x = f64::from(x);
    event.as_mut().y = f64::from(y);
    let pointer = view
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer());
    event.set_device(pointer.as_ref());
    let event: &gdk::Event = &event;
    view.emit_by_name::<bool>("button-press-event", &[event]);
    crate::linux::HANDLER.replace(previous);
    let expected = "- [x] 🍊\n- [x] Review";
    assert_eq!(selection(&buffer), (expected.into(), 6..10));
    assert_eq!(*updates.borrow(), [expected]);
    window.close();
}
