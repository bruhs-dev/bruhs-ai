mod alert;
mod controls;
mod drawing;
mod pointer;
mod style;
mod transfer;
use crate::{App, Completion, Input, Key, Session, Shortcut, ShortcutKey, ShortcutRelease};
use controls::Mounted;
use gtk::{gdk, glib, prelude::*};
use std::{any::Any, cell::RefCell, collections::HashMap, io, rc::Rc};

enum Event {
    Draw(Option<Key>, crate::DrawEvent),
    DrawKey(gdk::EventKey),
    Row(crate::RowPointer),
    ScrollbarHover(Key, bool),
    Hover(Option<(f64, f64)>),
    DoubleClick(f64, f64),
    Range(crate::ViewportPointer),
    Shortcut(Shortcut, u16, bool),
    Release(ShortcutRelease),
    Character(char),
    Wheel(Key, f64),
    ScrollAt(f64, f64, f64),
    Escape,
    Move(Input),
    Document(gdk::EventKey),
    Paste(Key, crate::TextSnapshot, String),
    EditorPaste,
    Resize(i32, i32),
    Input(Key, Input),
    Local,
    Focus,
    DragFiles(Option<(f64, f64)>),
    DropFiles(f64, f64, Vec<std::path::PathBuf>),
    Active(bool),
    Alert(String),
    Ready(Box<dyn Any>),
}
type Handler = Rc<dyn Fn(Event) -> bool>;
thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const {RefCell::new(None)};
}
fn send(event: Event) -> bool {
    HANDLER.with_borrow(Clone::clone).is_some_and(|f| f(event))
}

fn named_key(code: gdk::keys::Key) -> Option<ShortcutKey> {
    use gdk::keys::constants as k;
    Some(match code {
        k::Return | k::KP_Enter => ShortcutKey::Enter,
        k::Tab | k::ISO_Left_Tab => ShortcutKey::Tab,
        k::Escape => ShortcutKey::Escape,
        k::BackSpace => ShortcutKey::Backspace,
        k::Home => ShortcutKey::Home,
        k::End => ShortcutKey::End,
        k::Insert => ShortcutKey::Insert,
        k::Delete => ShortcutKey::Delete,
        k::Up => ShortcutKey::Up,
        k::Down => ShortcutKey::Down,
        k::Left => ShortcutKey::Left,
        k::Right => ShortcutKey::Right,
        k::Page_Up => ShortcutKey::PageUp,
        k::Page_Down => ShortcutKey::PageDown,
        value if (*k::F1..=*k::F24).contains(&*value) => {
            ShortcutKey::Function(u8::try_from(*value - *k::F1).ok()? + 1)
        }
        _ => return None,
    })
}

fn shortcut(event: &gdk::EventKey) -> Option<Shortcut> {
    use gdk::ModifierType as Mod;
    let flags = event.state();
    let primary = flags.contains(Mod::CONTROL_MASK);
    if !flags.intersects(Mod::CONTROL_MASK | Mod::MOD1_MASK)
        || flags.intersects(Mod::SUPER_MASK | Mod::META_MASK | Mod::MOD4_MASK | Mod::MOD5_MASK)
    {
        return None;
    }
    let shift = flags.contains(Mod::SHIFT_MASK);
    let alt = flags.contains(Mod::MOD1_MASK);
    let Some(key) = named_key(event.keyval()) else {
        let ch = event.keyval().to_unicode().filter(|ch| !ch.is_control())?;
        return Some(Shortcut {
            primary,
            ..Shortcut::character(ch, shift, alt)
        });
    };
    Some(Shortcut {
        primary,
        key,
        shift,
        alt,
    })
}

fn document_key(event: &gdk::EventKey) -> Option<crate::DocumentKey> {
    use gdk::ModifierType as Mod;
    let state = event.state();
    if state.intersects(Mod::SUPER_MASK | Mod::META_MASK | Mod::MOD4_MASK) {
        return None;
    }
    let shift = state.contains(Mod::SHIFT_MASK);
    let control = state.contains(Mod::CONTROL_MASK);
    let alt = state.contains(Mod::MOD1_MASK);
    let mut scratch = [0; 4];
    let name = if let Some(key) = named_key(event.keyval()) {
        key.name(&mut scratch)?
    } else if control && event.keyval() == gdk::keys::constants::space {
        "space"
    } else {
        let ch = event.keyval().to_unicode().filter(|ch| !ch.is_control())?;
        if !control && !alt {
            return Some(crate::DocumentKey::Text(ch.to_string()));
        }
        ch.to_ascii_lowercase().encode_utf8(&mut scratch)
    };
    Some(crate::DocumentKey::Key {
        name: name.into(),
        shift,
        control,
        alt,
    })
}

struct Host<M: App> {
    preview: Option<(gtk::EventBox, f64, Option<&'static str>)>,
    suspended: crate::runtime::SuspendedEditors<Mounted>,
    window: gtk::Window,
    session: Session<M>,
    layout: gtk::Layout,
    fills: Rc<RefCell<Vec<crate::Background>>>,
    mounted: HashMap<Key, Mounted>,
    covered: Option<HashMap<Key, Mounted>>,
}

impl<M: App> Host<M> {
    fn handle(&mut self, event: Event) -> bool {
        let before = self.session.revision();
        match event {
            Event::DrawKey(ref e) => {
                let Some((&key, _)) = self.mounted.iter().find(|(_, m)| m.responder().is_focus())
                else {
                    return false;
                };
                if !matches!(
                    self.session.node(key).map(|n| &n.control),
                    Some(crate::Control::Canvas {
                        drawing: Some(_),
                        ..
                    })
                ) {
                    return false;
                }
                let Some(crate::DocumentKey::Key {
                    name,
                    shift,
                    control,
                    alt: false,
                }) = document_key(e)
                else {
                    return false;
                };
                if !self.session.draw_input(
                    key,
                    crate::DrawEvent::Key {
                        key: name,
                        primary: control,
                        shift,
                    },
                ) {
                    return false;
                }
            }
            Event::Draw(target, input) => {
                let Some(key) = target.or_else(|| {
                    self.mounted
                        .iter()
                        .find(|(_, m)| m.responder().is_focus())
                        .map(|(&k, _)| k)
                }) else {
                    return false;
                };
                if !self.session.draw_input(key, input) {
                    return false;
                }
            }
            Event::ScrollbarHover(key, over) => {
                if self.session.hover_scrollbar(key, over) {
                    self.sync_fills();
                }
                return true;
            }
            Event::Hover(point) => {
                if self.session.hover_at(point) {
                    self.sync_reveals();
                    self.sync_fills();
                }
                return true;
            }
            Event::DoubleClick(x, y) => {
                if !self.session.double_click_at(x, y) {
                    return false;
                }
            }
            Event::DragFiles(point) => {
                let accepts = point.and_then(|(x, y)| self.session.drop_zone_at(x, y));
                if self.session.drag_files(point) {
                    self.sync_fills();
                }
                return accepts.is_some();
            }
            Event::DropFiles(x, y, paths) => {
                if !self.session.drop_files(x, y, paths) {
                    self.sync_fills();
                    return false;
                }
            }
            Event::Range(pointer) => {
                let revision = self.session.revision();
                let handled = self.session.viewport_pointer(pointer);
                if revision == self.session.revision() {
                    if handled {
                        self.sync_fills();
                    }
                    return handled;
                }
            }
            Event::Row(pointer) => {
                let previous = self.session.row_drop_target();
                let moving = self.session.row_move_spot();
                let consumed = self.session.row_pointer(pointer);
                self.sync_preview();
                let moved = self.session.row_move_spot();
                if moving != moved {
                    for (key, mounted) in &self.mounted {
                        mounted.mark_move(moved.filter(|(list, _)| list == key).map(|(_, s)| s));
                    }
                }
                if before == self.session.revision() {
                    if previous != self.session.row_drop_target() {
                        self.sync_fills();
                    }
                    return consumed;
                }
            }
            Event::Document(event) => {
                let Some((&key, control)) =
                    self.mounted.iter().find(|(_, m)| m.responder().is_focus())
                else {
                    return false;
                };
                let Some(crate::Control::Document {
                    key_input: Some(_),
                    text,
                    ..
                }) = self.session.node(key).map(|n| &n.control)
                else {
                    return false;
                };
                if control.composing() {
                    return false;
                }
                use gdk::ModifierType as Mod;
                let mods = event.state();
                if mods.contains(Mod::CONTROL_MASK | Mod::SHIFT_MASK)
                    && !mods.contains(Mod::MOD1_MASK)
                {
                    match event.keyval().to_unicode() {
                        Some('c' | 'C') => return false,
                        Some('v' | 'V') => {
                            let identity = text.clone();
                            let clipboard = self.window.clipboard(&gdk::SELECTION_CLIPBOARD);
                            clipboard.request_text(move |_, value| {
                                if let Some(value) = value {
                                    let value = value.to_string();
                                    glib::idle_add_local_once(move || {
                                        send(Event::Paste(key, identity, value));
                                    });
                                }
                            });
                            return true;
                        }
                        _ => {}
                    }
                }
                let Some(input) = document_key(&event) else {
                    return false;
                };
                if !self.session.input(key, Input::DocumentKey(input)) {
                    return false;
                }
            }
            Event::Paste(key, identity, value) => {
                if !self
                    .mounted
                    .get(key)
                    .is_some_and(|m| m.responder().is_focus())
                    || !matches!(self.session.node(key).map(|n|&n.control),Some(crate::Control::Document{text,..}) if text.same_document(&identity))
                    || !self
                        .session
                        .input(key, Input::DocumentKey(crate::DocumentKey::Paste(value)))
                {
                    return false;
                }
            }
            Event::ScrollAt(x, y, points) => {
                if !self.session.scroll_at(x, y, points) {
                    return false;
                }
            }
            Event::Wheel(key, delta) => {
                if !self.session.scroll_document(key, delta, false) {
                    return false;
                }
            }
            Event::Escape => {
                let Some((&key, focused)) =
                    self.mounted.iter().find(|(_, m)| m.responder().is_focus())
                else {
                    return false;
                };
                if focused.composing() || !self.session.input(key, Input::Cancel) {
                    return false;
                }
            }
            Event::Release(key) => {
                if !self.session.release_shortcut(key) {
                    return false;
                }
            }
            Event::Move(input) => {
                let Some((&key, focused)) =
                    self.mounted.iter().find(|(_, m)| m.responder().is_focus())
                else {
                    return false;
                };
                let revision = self.session.revision();
                let role = self.session.node(key).map(|n| n.control.role());
                if !matches!(role, Some(crate::Role::Button | crate::Role::Editor))
                    || focused.composing()
                    || !self.session.input(key, input)
                {
                    return false;
                }
                if role == Some(crate::Role::Button) && self.session.revision() == revision {
                    if let Some(target) =
                        self.session.take_focus().and_then(|k| self.mounted.get(k))
                    {
                        target.responder().grab_focus();
                    }
                    return true;
                }
            }
            Event::Character(_) | Event::Shortcut(..) | Event::EditorPaste => {
                let focused = self.mounted.iter().find(|(_, m)| m.responder().is_focus());
                if focused.is_some_and(|(_, m)| m.composing()) {
                    return false;
                }
                let focus = focused.map(|(&key, _)| key);
                let handled = match event {
                    Event::Character(ch) => self.session.character(ch, focus),
                    Event::EditorPaste => self.session.paste_command(focus, |editor| {
                        self.mounted.get(editor)?.editor_selection()
                    }),
                    Event::Shortcut(shortcut, code, repeat) => {
                        self.session
                            .press_shortcut(shortcut, focus, code, repeat, |editor| {
                                self.mounted.get(editor)?.editor_selection()
                            })
                    }
                    _ => unreachable!(),
                };
                if !handled {
                    return false;
                }
            }
            Event::Resize(w, h) => {
                self.session.resize(f64::from(w), f64::from(h));
                if before == self.session.revision() {
                    return true;
                }
            }
            Event::Input(key, input) => {
                if !self.session.input_with_selection(key, input, |editor| {
                    self.mounted.get(editor)?.editor_selection()
                }) {
                    return false;
                }
            }
            Event::Local => {}
            Event::Focus => {
                let focus = self
                    .mounted
                    .iter()
                    .find_map(|(&key, control)| control.responder().is_focus().then_some(key));
                let fills = self.session.set_focus(focus);
                self.sync_reveals();
                if !fills {
                    return false;
                }
            }
            Event::Active(active) => self.session.set_active(active),
            Event::Alert(target) => {
                if !self.session.activate_alert(&target) {
                    return false;
                }
                self.window.present();
            }
            Event::Ready(result) => {
                if !result.downcast::<Completion<M::Action>>().is_ok_and(|r| {
                    self.session.complete_with_focus(*r, |key| {
                        self.mounted
                            .get(key)
                            .is_some_and(|control| control.responder().is_focus())
                    })
                }) {
                    return false;
                }
            }
        }
        self.sync();
        true
    }

    fn sync_fills(&self) {
        if self.fills.borrow().as_slice() != self.session.backgrounds() {
            self.session
                .backgrounds()
                .clone_into(&mut self.fills.borrow_mut());
            self.layout.queue_draw();
        }
    }

    fn sync(&mut self) {
        self.session.poll_frame(|| {
            glib::idle_add_once(|| {
                send(Event::Local);
            });
        });
        let theme = self.session.model().theme();
        self.sync_fills();
        self.sync_preview();
        if self.session.dialog_bounds().is_some() {
            if self.covered.is_none() {
                for control in self.mounted.values() {
                    control.view().hide();
                }
                self.covered = Some(std::mem::take(&mut self.mounted));
            }
        } else if let Some(previous) = self.covered.take() {
            for control in self.mounted.values() {
                self.layout.remove(control.view());
            }
            self.mounted = previous;
            for control in self.mounted.values() {
                control.view().show();
            }
        }
        self.session.sync_suspended_editor(
            &mut self.suspended,
            &mut self.mounted,
            Mounted::editor_id,
            |m| m.detach(&self.layout),
            |m| m.reattach(&self.layout),
        );
        self.mounted.retain(|key, mount| {
            let keep = self
                .session
                .node(key)
                .is_some_and(|node| mount.matches(&node.control));
            if !keep {
                self.layout.remove(mount.view());
            }
            keep
        });
        for node in self.session.nodes() {
            let mount = self.mounted.entry(node.key).or_insert_with(|| {
                let mount = Mounted::new(node.key, &node.control, theme);
                self.layout.put(mount.view(), 0, 0);
                mount.view().show_all();
                mount
            });
            mount.sync(&self.layout, node);
        }
        controls::relate_groups(self.session.nodes(), &self.mounted);
        if let Some((key, selection)) = self.session.take_editor_selection() {
            if let Some(control) = self.mounted.get(key) {
                let view = control.responder();
                view.grab_focus();
                if let (Some(range), Some(editor), Some(crate::Control::Editor { value, .. })) = (
                    selection,
                    view.downcast_ref::<gtk::TextView>(),
                    self.session.node(key).map(|node| &node.control),
                ) {
                    if let Some(buffer) = editor.buffer() {
                        let position = |byte: usize| {
                            buffer.iter_at_offset(
                                i32::try_from(value[..byte].chars().count()).unwrap_or(i32::MAX),
                            )
                        };
                        let mut iter = position(range.end);
                        buffer.select_range(&iter, &position(range.start));
                        editor.scroll_to_iter(&mut iter, 0., false, 0., 0.);
                    }
                }
                if matches!(
                    self.session.node(key).map(|node| &node.control),
                    Some(crate::Control::Field {
                        select_on_focus: true,
                        ..
                    })
                ) {
                    if let Some(field) = view.downcast_ref::<gtk::Entry>() {
                        field.select_region(0, -1);
                    }
                }
            }
        }
        if let Some((key, id)) = self.session.take_row_menu() {
            if let Some(control) = self.mounted.get(key) {
                control.open_row_menu(key, id);
            }
        }
        if let Some(prompt) = self.session.take_file_prompt() {
            let parent = self.window.clone();
            glib::idle_add_local_once(move || {
                let dialog = gtk::FileChooserNative::new(
                    Some(prompt.title),
                    Some(&parent),
                    if prompt.suggested_name.is_some() {
                        gtk::FileChooserAction::Save
                    } else if prompt.folder {
                        gtk::FileChooserAction::SelectFolder
                    } else {
                        gtk::FileChooserAction::Open
                    },
                    Some(prompt.title),
                    Some("Cancel"),
                );
                if let Some(name) = prompt.suggested_name.as_deref() {
                    dialog.set_current_name(name);
                    dialog.set_do_overwrite_confirmation(true);
                } else {
                    dialog.set_select_multiple(!prompt.folder);
                }
                let paths = match dialog.run() {
                    gtk::ResponseType::Accept => Ok(dialog.filenames()),
                    gtk::ResponseType::Cancel | gtk::ResponseType::DeleteEvent => Ok(Vec::new()),
                    _ => Err(io::Error::other("File chooser unavailable")),
                };
                if let Some(result) = prompt.finish(paths) {
                    send(Event::Ready(Box::new(result)));
                }
            });
        }
        self.sync_reveals();
        for request in self.session.take_requests() {
            std::thread::spawn(move || {
                if let Some(result) = request.run_on_worker() {
                    glib::idle_add_once(move || {
                        send(Event::Ready(Box::new(result)));
                    });
                }
            });
        }
    }
}

pub(super) fn run<M: App>(title: &str, width: u16, height: u16, model: M) -> io::Result<()> {
    gtk::init().map_err(|e| io::Error::other(e.to_string()))?;
    if HANDLER.with_borrow(Option::is_some) {
        return Err(io::Error::other("Peel is already running"));
    }
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title(title);
    window.set_default_size(width.into(), height.into());
    window.set_size_request(i32::from(width.min(340)), i32::from(height.min(250)));
    let layout = gtk::Layout::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    if let Some(t) = model.theme() {
        style::appearance(&window, t)?;
    }
    let fills = Rc::new(RefCell::new(Vec::<crate::Background>::new()));
    let paint = fills.clone();
    layout.connect_draw(move |_, ctx| {
        for fill in paint.borrow().iter().flat_map(crate::Background::layers) {
            let b = fill.bounds;
            let crate::Rgb(r, g, blue) = fill.color;
            ctx.set_source_rgb(
                f64::from(r) / 255.,
                f64::from(g) / 255.,
                f64::from(blue) / 255.,
            );
            ctx.rectangle(b.x, b.y, b.width, b.height);
            let _ = ctx.fill();
        }
        glib::Propagation::Proceed
    });
    window.add(&layout);
    accept_files(&layout);
    pointer::track(&window, &layout);
    window.add_events(gdk::EventMask::SCROLL_MASK | gdk::EventMask::SMOOTH_SCROLL_MASK);
    let scroll_layout = layout.downgrade();
    window.connect_scroll_event(move |_, event| {
        use gdk::ScrollDirection as Dir;
        let lines = match event.direction() {
            Dir::Up => -1.,
            Dir::Down => 1.,
            Dir::Smooth => event.delta().1,
            _ => return glib::Propagation::Proceed,
        };
        let Some(native) = scroll_layout
            .upgrade()
            .and_then(|layout| layout.bin_window())
        else {
            return glib::Propagation::Proceed;
        };
        let (_, left, top) = native.origin();
        let (x, y) = event.root();
        send(Event::ScrollAt(
            x - f64::from(left),
            y - f64::from(top),
            lines * 40.,
        ))
        .into()
    });
    let held = Rc::new(RefCell::new(std::collections::HashSet::new()));
    let released = held.clone();
    window.connect_key_release_event(move |_, event| {
        use gdk::keys::constants as key;
        released.borrow_mut().remove(&event.hardware_keycode());
        send(Event::Release(match event.keyval() {
            key::Control_L | key::Control_R => ShortcutRelease::Primary,
            key::Alt_L | key::Alt_R => ShortcutRelease::Alt,
            key::Shift_L | key::Shift_R => ShortcutRelease::Shift,
            _ => ShortcutRelease::Key(event.hardware_keycode()),
        }));
        glib::Propagation::Proceed
    });
    window.connect_set_focus(|_, _| {
        glib::idle_add_local_once(|| {
            send(Event::Focus);
        });
    });
    let reset = held.clone();
    window.connect_focus_out_event(move |_, _| {
        reset.borrow_mut().clear();
        send(Event::Range(crate::ViewportPointer::Cancel));
        send(Event::Row(crate::RowPointer::Cancel));
        send(Event::Draw(None, crate::DrawEvent::Cancel));
        send(Event::Release(ShortcutRelease::Deactivated));
        glib::Propagation::Proceed
    });
    window.connect_key_press_event(move |_, event| {
        use gdk::ModifierType as Mod;
        let code = event.hardware_keycode();
        let fresh = held.borrow_mut().insert(code);
        if send(Event::DrawKey(event.clone())) {
            return glib::Propagation::Stop;
        }
        if let Some(ch) = event.keyval().to_unicode().filter(char::is_ascii_graphic) {
            let modifiers = Mod::CONTROL_MASK
                | Mod::SHIFT_MASK
                | Mod::MOD1_MASK
                | Mod::SUPER_MASK
                | Mod::META_MASK
                | Mod::MOD4_MASK
                | Mod::MOD5_MASK;
            if fresh && !event.state().intersects(modifiers) && send(Event::Character(ch)) {
                return glib::Propagation::Stop;
            }
        }
        let movement = || {
            use gdk::keys::constants;
            if event
                .state()
                .intersects(Mod::SHIFT_MASK | Mod::CONTROL_MASK | Mod::MOD1_MASK | Mod::SUPER_MASK)
            {
                return false;
            }
            send(Event::Move(match event.keyval() {
                constants::Up => Input::Up,
                constants::Down => Input::Down,
                constants::Left => Input::Left,
                constants::Right => Input::Right,
                constants::Home => Input::Home,
                constants::End => Input::End,
                _ => return false,
            }))
        };
        ((event.keyval() == gdk::keys::constants::Escape
            && (send(Event::Range(crate::ViewportPointer::Cancel))
                || send(Event::Row(crate::RowPointer::Cancel))
                || send(Event::Escape)))
            || shortcut(event).is_some_and(|key| send(Event::Shortcut(key, code, !fresh)))
            || movement()
            || send(Event::Document(event.clone())))
        .into()
    });
    layout.connect_size_allocate(|_, allocation| {
        send(Event::Resize(allocation.width(), allocation.height()));
    });
    window.connect_is_active_notify(|window| {
        send(Event::Active(window.is_active()));
    });
    window.connect_destroy(|_| gtk::main_quit());
    let mut session = Session::new(model, width.into(), height.into());
    let name = title.to_owned();
    session.set_alert_sink(move |alert| alert::post(&name, alert));
    alert::listen(|target| {
        send(Event::Alert(target));
    });
    session.set_announcer(|_| {});
    session.set_transfer_reader(transfer::read);
    session.set_clipboard_reader(|| {
        gtk::Clipboard::default(&gdk::Display::default()?)?
            .wait_for_text()
            .map(|text| text.to_string())
    });
    session.set_clipboard_writer(|text| {
        let Some(clipboard) = gdk::Display::default().and_then(|d| gtk::Clipboard::default(&d))
        else {
            return false;
        };
        clipboard.set_text(text);
        clipboard.store();
        true
    });
    let mut host = Host {
        window: window.clone(),
        session,
        layout,
        fills,
        mounted: HashMap::new(),
        preview: None,
        suspended: Default::default(),
        covered: None,
    };
    host.sync();
    let host = RefCell::new(host);
    HANDLER.replace(Some(Rc::new(move |event| {
        host.try_borrow_mut()
            .is_ok_and(|mut host| host.handle(event))
    })));
    window.show_all();
    gtk::main();
    HANDLER.take();
    Ok(())
}

fn accept_files(layout: &gtk::Layout) {
    let uris = gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::OTHER_APP, 0);
    layout.drag_dest_set(gtk::DestDefaults::DROP, &[uris], gdk::DragAction::COPY);
    layout.connect_drag_motion(|_, context, x, y, time| {
        let accepts = send(Event::DragFiles(Some((x.into(), y.into()))));
        let action = if accepts {
            gdk::DragAction::COPY
        } else {
            gdk::DragAction::empty()
        };
        context.drag_status(action, time);
        true
    });
    layout.connect_drag_leave(|_, _, _| {
        send(Event::DragFiles(None));
    });
    layout.connect_drag_data_received(|_, _, x, y, data, _, _| {
        let paths = data
            .uris()
            .iter()
            .filter_map(|uri| glib::filename_from_uri(uri).ok().map(|(path, _)| path))
            .collect();
        send(Event::DropFiles(x.into(), y.into(), paths));
    });
}
