use super::{send, style, Event};
use crate::{edit, Control, Input, Key, Node, Rect, Role, Rows, Scene, Theme};
use gtk::{gdk, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn row_menu(
    table: &gtk::TreeView,
    key: Key,
    rows: &Rows,
    path: &gtk::TreePath,
) -> Option<gtk::Menu> {
    let row = rows
        .items()
        .get(usize::try_from(*path.indices().first()?).ok()?)?;
    let commands = row.commands.as_ref()?;
    let id = row.id;
    let menu = gtk::Menu::builder().attach_widget(table).build();
    for command in commands.iter() {
        if command.is_separator() {
            menu.append(&gtk::SeparatorMenuItem::new());
            continue;
        }
        let item = gtk::MenuItem::with_label(&command.label);
        if !row.command_enabled(command.key) {
            item.set_sensitive(false);
            menu.append(&item);
            continue;
        }
        let command = command.key;
        item.connect_activate(move |_| {
            send(Event::Input(key, Input::ContextMenu(id, command)));
        });
        menu.append(&item);
    }
    menu.connect_selection_done(|menu| menu.detach());
    menu.show_all();
    Some(menu)
}

fn row_pointer(
    table: &gtk::TreeView,
    checks: Option<&gtk::TreeViewColumn>,
    draggable: bool,
    rows: &Rc<RefCell<Rows>>,
    key: Key,
) {
    let rows = rows.clone();
    let checks = checks.cloned();
    let hit = Rc::new(move |table: &gtk::TreeView, event: &gdk::EventButton| {
        if event.window() != table.bin_window() {
            return None;
        }
        let (x, y) = event.position();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "GTK hit testing uses integer pixels"
        )]
        let (Some(path), Some(column), ..) =
            table.path_at_pos(x.floor() as i32, y.floor() as i32)?
        else {
            return None;
        };
        let rows = rows.borrow();
        let row = rows
            .items()
            .get(usize::try_from(*path.indices().first()?).ok()?)?;
        match row.checked {
            Some(checked) if checks.as_ref() == Some(&column) => {
                Some(Input::Check(row.id, !checked))
            }
            Some(_) => Some(Input::Open(row.id)),
            None => draggable.then_some(Input::Open(row.id)),
        }
    });
    fn point(table: &gtk::TreeView, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let (bx, by) = table.convert_bin_window_to_widget_coords(0, 0);
        let (dx, dy) =
            table.translate_coordinates(&table.ancestor(gtk::Layout::static_type())?, bx, by)?;
        Some((x + f64::from(dx), y + f64::from(dy)))
    }
    let pressed = Rc::new(Cell::new(None));
    let down = pressed.clone();
    let start = hit.clone();
    table.connect_button_press_event(move |table, event| {
        if event.button() == 1 {
            if event.event_type() != gdk::EventType::ButtonPress {
                return start(table, event).is_some().into();
            }
            down.take();
            if let Some(input) = start(table, event) {
                table.grab_focus();
                if let Input::Open(id) = input {
                    if let Some((x, y)) = point(table, event.position()) {
                        send(Event::Row(crate::RowPointer::Press(key, id, x, y)));
                    }
                }
                down.set(Some(input));
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    table.add_events(gdk::EventMask::BUTTON1_MOTION_MASK);
    let moving = pressed.clone();
    table.connect_motion_notify_event(move |table, event| {
        let input = moving.take();
        let title = matches!(input, Some(Input::Open(_)));
        moving.set(input);
        if title && event.state().contains(gdk::ModifierType::BUTTON1_MASK) {
            if let Some((x, y)) = point(table, event.position()) {
                return send(Event::Row(crate::RowPointer::Move(x, y))).into();
            }
        }
        glib::Propagation::Proceed
    });
    let lost = pressed.clone();
    table.connect_grab_broken_event(move |_, _| {
        if lost.take().is_some() {
            send(Event::Row(crate::RowPointer::Cancel));
        }
        glib::Propagation::Proceed
    });
    table.connect_button_release_event(move |table, event| {
        if event.button() == 1 {
            if let Some(input) = pressed.take() {
                if matches!(input, Input::Open(_))
                    && point(table, event.position())
                        .is_some_and(|(x, y)| send(Event::Row(crate::RowPointer::Release(x, y))))
                {
                    return glib::Propagation::Stop;
                }
                if hit(table, event).as_ref() == Some(&input) {
                    send(Event::Input(key, input));
                }
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
}

struct List {
    checkable: bool,
    draggable: bool,
    wrap: bool,
    model: gtk::ListStore,
    table: gtk::TreeView,
    rows: Rc<RefCell<Rows>>,
}
impl List {
    fn new(key: Key, checkable: bool, draggable: bool, wrap: bool) -> Self {
        let model = if checkable {
            gtk::ListStore::new(&[
                String::static_type(),
                bool::static_type(),
                bool::static_type(),
            ])
        } else {
            gtk::ListStore::new(&[String::static_type()])
        };
        let table = gtk::TreeView::with_model(&model);
        table.set_headers_visible(false);
        table.set_enable_search(false);
        table.set_activate_on_single_click(true);
        let rows = Rc::new(RefCell::new(Rows::default()));
        let checks = checkable.then(|| {
            let column = gtk::TreeViewColumn::new();
            let toggle = gtk::CellRendererToggle::new();
            toggle.set_activatable(true);
            toggle.set_padding(5, 3);
            gtk::prelude::TreeViewColumnExt::pack_start(&column, &toggle, false);
            gtk::prelude::TreeViewColumnExt::add_attribute(&column, &toggle, "active", 1);
            gtk::prelude::TreeViewColumnExt::add_attribute(&column, &toggle, "visible", 2);
            let source = rows.clone();
            toggle.connect_toggled(move |_, path| {
                let row = path
                    .indices()
                    .first()
                    .and_then(|n| usize::try_from(*n).ok())
                    .and_then(|i| {
                        let rows = source.borrow();
                        let row = rows.items().get(i)?;
                        Some(Input::Check(row.id, !row.checked?))
                    });
                if let Some(input) = row {
                    send(Event::Input(key, input));
                }
            });
            table.append_column(&column);
            column
        });
        let column = gtk::TreeViewColumn::new();
        let cell = gtk::CellRendererText::new();
        cell.set_ellipsize(gtk::pango::EllipsizeMode::End);
        cell.set_padding(6, 6);
        gtk::prelude::TreeViewColumnExt::pack_start(&column, &cell, true);
        gtk::prelude::TreeViewColumnExt::add_attribute(&column, &cell, "text", 0);
        table.append_column(&column);
        let on_row = |handler: fn(u64) -> Input| {
            let rows = rows.clone();
            move |path: &gtk::TreePath| {
                let id = path
                    .indices()
                    .first()
                    .and_then(|n| usize::try_from(*n).ok())
                    .and_then(|n| rows.borrow().items().get(n).map(|item| item.id));
                if let Some(id) = id {
                    send(Event::Input(key, handler(id)));
                }
            }
        };
        let modifiers = gdk::ModifierType::SHIFT_MASK
            | gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::MOD1_MASK
            | gdk::ModifierType::SUPER_MASK;
        table.connect_key_press_event(move |_, event| {
            if event.state().intersects(modifiers) {
                return glib::Propagation::Proceed;
            }
            match event.keyval() {
                gdk::keys::constants::Up if wrap => send(Event::Input(key, Input::Up)).into(),
                gdk::keys::constants::Down if wrap => send(Event::Input(key, Input::Down)).into(),
                gdk::keys::constants::F2 => send(Event::Input(key, Input::EditRow)).into(),
                gdk::keys::constants::space if checkable => {
                    send(Event::Input(key, Input::ToggleCheck)).into()
                }
                gdk::keys::constants::Return | gdk::keys::constants::KP_Enter if checkable => {
                    send(Event::Input(key, Input::Activate)).into()
                }
                _ => glib::Propagation::Proceed,
            }
        });
        if checkable || draggable {
            row_pointer(&table, checks.as_ref(), draggable, &rows, key);
        }
        let pointer_rows = rows.clone();
        table.connect_button_press_event(move |table, event| {
            let double = event.button() == 1
                && event.event_type() == gdk::EventType::DoubleButtonPress
                && !event.state().intersects(modifiers);
            if double || (event.button() == 3 && event.event_type() == gdk::EventType::ButtonPress)
            {
                let (x, y) = event.position();
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "GTK hit testing uses integer pixels"
                )]
                let path = table.path_at_pos(x.floor() as i32, y.floor() as i32);
                if let Some((Some(path), ..)) = path {
                    if double {
                        let id = path
                            .indices()
                            .first()
                            .and_then(|n| usize::try_from(*n).ok())
                            .and_then(|n| pointer_rows.borrow().items().get(n).map(|row| row.id));
                        return id
                            .is_some_and(|id| send(Event::Input(key, Input::DoubleClick(id))))
                            .into();
                    }
                    if let Some(menu) = row_menu(table, key, &pointer_rows.borrow(), &path) {
                        menu.popup_at_pointer(Some(event));
                        return glib::Propagation::Stop;
                    }
                }
            }
            glib::Propagation::Proceed
        });
        let keyboard_rows = rows.clone();
        table.connect_popup_menu(move |table| {
            let Some((model, iter)) = table.selection().selected() else {
                return false;
            };
            let (Some(path), Some(window)) = (model.path(&iter), table.bin_window()) else {
                return false;
            };
            let Some(menu) = row_menu(table, key, &keyboard_rows.borrow(), &path) else {
                return false;
            };
            let rect = table.background_area(Some(&path), None::<&gtk::TreeViewColumn>);
            menu.popup_at_rect(
                &window,
                &rect,
                gdk::Gravity::SouthWest,
                gdk::Gravity::NorthWest,
                gtk::current_event().as_ref(),
            );
            menu.select_first(true);
            true
        });
        let open = on_row(|id| {
            if gtk::current_event_state()
                .is_some_and(|state| state.contains(gdk::ModifierType::SHIFT_MASK))
            {
                Input::ExtendOpen(id)
            } else {
                Input::Open(id)
            }
        });
        table.connect_row_activated(move |_, path, column| {
            if checks.as_ref() != Some(column) {
                open(path);
            }
        });
        let select = on_row(Input::Select);
        table.selection().connect_changed(move |selection| {
            if let Some((model, iter)) = selection.selected() {
                if let Some(path) = model.path(&iter) {
                    select(&path);
                }
            }
        });
        Self {
            model,
            table,
            rows,
            checkable,
            draggable,
            wrap,
        }
    }

    fn sync(&self, rows: &Rows, selected: Option<u64>, preserve_scroll: bool) {
        if !self.rows.borrow().same_snapshot(rows) {
            self.model.clear();
            self.rows.replace(rows.clone());
            for item in rows.items() {
                if self.checkable {
                    self.model.insert_with_values(
                        None,
                        &[
                            (0, &item.display_without_check("\n").as_ref()),
                            (1, &item.checked.unwrap_or(false)),
                            (2, &item.checked.is_some()),
                        ],
                    );
                } else {
                    self.model
                        .insert_with_values(None, &[(0, &item.display_text("\n").as_ref())]);
                }
            }
        }
        if let Some(index) = selected
            .and_then(|id| rows.position(id))
            .and_then(|i| i32::try_from(i).ok())
        {
            let path = gtk::TreePath::from_indicesv(&[index]);
            if !self.table.selection().path_is_selected(&path) {
                if preserve_scroll {
                    self.table.selection().select_path(&path);
                    return;
                }
                gtk::prelude::TreeViewExt::set_cursor(
                    &self.table,
                    &path,
                    None::<&gtk::TreeViewColumn>,
                    false,
                );
                self.table
                    .scroll_to_cell(Some(&path), None::<&gtk::TreeViewColumn>, false, 0., 0.);
            }
        } else if self.table.selection().count_selected_rows() > 0 {
            self.table.selection().unselect_all();
        }
    }
}

fn field(key: Key) -> gtk::Entry {
    let field = gtk::Entry::new();
    field.connect_focus_out_event(move |_, _| {
        send(Event::Input(key, Input::Blur));
        glib::Propagation::Proceed
    });
    field.connect_changed(move |field| {
        send(Event::Input(key, Input::Edit(field.text().to_string())));
    });
    field.connect_activate(move |_| {
        let shift = gtk::current_event_state()
            .is_some_and(|state| state.contains(gdk::ModifierType::SHIFT_MASK));
        send(Event::Input(
            key,
            if shift {
                Input::Extend
            } else {
                Input::Activate
            },
        ));
    });
    field.connect_key_press_event(move |_, event| {
        let action = match event.keyval() {
            gdk::keys::constants::Up => Input::Up,
            gdk::keys::constants::Down => Input::Down,
            _ => return glib::Propagation::Proceed,
        };
        send(Event::Input(key, action)).into()
    });
    field
}

fn contents(buffer: &gtk::TextBuffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn selection(buffer: &gtk::TextBuffer) -> (String, std::ops::Range<usize>) {
    let source = contents(buffer);
    let (start, end) = buffer.selection_bounds().unwrap_or_else(|| {
        let iter = buffer.iter_at_offset(buffer.cursor_position());
        (iter, iter)
    });
    let to_byte = |iter: gtk::TextIter| {
        source
            .char_indices()
            .nth(usize::try_from(iter.offset()).expect("text offset"))
            .map_or(source.len(), |(byte, _)| byte)
    };
    let range = to_byte(start)..to_byte(end);
    (source, range)
}

fn key_edit(
    buffer: &gtk::TextBuffer,
    event: &gdk::EventKey,
    handler: edit::CommandHandler,
) -> bool {
    let shift = event.state().contains(gdk::ModifierType::SHIFT_MASK);
    let command = match event.keyval() {
        gdk::keys::constants::Return | gdk::keys::constants::KP_Enter => {
            if shift {
                edit::Command::ShiftEnter
            } else {
                edit::Command::Enter
            }
        }
        gdk::keys::constants::Tab => edit::Command::Tab,
        gdk::keys::constants::ISO_Left_Tab => edit::Command::ShiftTab,
        _ => return false,
    };
    let (source, range) = selection(buffer);
    let Some((edit, next)) = edit::resolve_command(handler, &source, range, command) else {
        return false;
    };
    let position = |s: &str, index: usize| {
        buffer.iter_at_offset(i32::try_from(s[..index].chars().count()).expect("text position"))
    };
    let mut first = position(&source, edit.range.start);
    let mut last = position(&source, edit.range.end);
    buffer.begin_user_action();
    buffer.delete(&mut first, &mut last);
    buffer.insert(&mut first, &edit.text);
    buffer.select_range(
        &position(&next, edit.selection.end),
        &position(&next, edit.selection.start),
    );
    buffer.end_user_action();
    true
}

struct Editor {
    id: u64,
    suspended_selection: Cell<Option<(i32, i32)>>,
    command: Rc<Cell<Option<edit::CommandHandler>>>,
}
impl Editor {
    fn new(key: Key, id: u64, view: &gtk::TextView) -> Self {
        let command = Rc::new(Cell::new(None));
        let handler = command.clone();
        let buffer = view.buffer().expect("editor buffer");
        let editing = Rc::new(Cell::new(false));
        let replacing = editing.clone();
        buffer.connect_changed(move |buffer| {
            if !replacing.get() {
                send(Event::Input(key, Input::Edit(contents(buffer))));
            }
        });
        view.connect_key_press_event(move |view, event| {
            let Some(handler) = handler.get() else {
                return glib::Propagation::Proceed;
            };
            if view.im_context_filter_keypress(event) {
                return glib::Propagation::Stop;
            }
            editing.set(true);
            let handled = key_edit(&buffer, event, handler);
            editing.set(false);
            if handled {
                send(Event::Input(key, Input::Edit(contents(&buffer))));
            }
            let submit = matches!(
                event.keyval(),
                gdk::keys::constants::Return | gdk::keys::constants::KP_Enter
            ) && !event.state().contains(gdk::ModifierType::SHIFT_MASK);
            (handled || (submit && send(Event::Input(key, Input::Activate)))).into()
        });
        Self {
            id,
            command,
            suspended_selection: Cell::new(None),
        }
    }
}

fn viewport_pointer(button: &gtk::Button) {
    use crate::ViewportPointer::*;
    fn point(button: &gtk::Button, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let (dx, dy) =
            button.translate_coordinates(&button.ancestor(gtk::Layout::static_type())?, 0, 0)?;
        Some((x + f64::from(dx), y + f64::from(dy)))
    }
    button.add_events(gdk::EventMask::BUTTON1_MOTION_MASK);
    button.connect_button_press_event(|button, event| {
        if event.button() == 1
            && event.event_type() == gdk::EventType::ButtonPress
            && point(button, event.position()).is_some_and(|(x, y)| send(Event::Range(Press(x, y))))
        {
            button.grab_focus();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    button.connect_motion_notify_event(|button, event| {
        (event.state().contains(gdk::ModifierType::BUTTON1_MASK)
            && point(button, event.position()).is_some_and(|(x, y)| send(Event::Range(Move(x, y)))))
        .into()
    });
    button.connect_button_release_event(|button, event| {
        (event.button() == 1
            && point(button, event.position())
                .is_some_and(|(x, y)| send(Event::Range(Release(x, y)))))
        .into()
    });
    button.connect_grab_broken_event(|_, _| {
        send(Event::Range(Cancel));
        glib::Propagation::Proceed
    });
}

fn divider(key: Key) -> gtk::EventBox {
    use crate::DividerEvent::*;
    let area = gtk::EventBox::builder()
        .visible_window(false)
        .above_child(true)
        .build();
    area.add_events(
        gdk::EventMask::BUTTON_PRESS_MASK
            | gdk::EventMask::BUTTON_RELEASE_MASK
            | gdk::EventMask::BUTTON1_MOTION_MASK
            | gdk::EventMask::ENTER_NOTIFY_MASK
            | gdk::EventMask::LEAVE_NOTIFY_MASK,
    );
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GTK logical coordinates are rounded and saturated"
    )]
    let point = |v: f64| v.round() as i32;
    area.connect_enter_notify_event(move |_, event| {
        if let Some(window) = event.window() {
            let cursor = gdk::Cursor::from_name(&window.display(), "col-resize");
            window.set_cursor(cursor.as_ref());
        }
        send(Event::Input(key, Input::Divider(Hover(true))));
        glib::Propagation::Proceed
    });
    area.connect_leave_notify_event(move |_, _| {
        send(Event::Input(key, Input::Divider(Hover(false))));
        glib::Propagation::Proceed
    });
    area.connect_button_press_event(move |_, event| {
        if event.button() != 1 {
            return glib::Propagation::Proceed;
        }
        send(Event::Input(
            key,
            Input::Divider(Press(point(event.root().0))),
        ));
        glib::Propagation::Stop
    });
    area.connect_motion_notify_event(move |_, event| {
        if !event.state().contains(gdk::ModifierType::BUTTON1_MASK) {
            return glib::Propagation::Proceed;
        }
        send(Event::Input(
            key,
            Input::Divider(Move(point(event.root().0))),
        ));
        glib::Propagation::Stop
    });
    area.connect_button_release_event(move |_, event| {
        if event.button() != 1 {
            return glib::Propagation::Proceed;
        }
        send(Event::Input(key, Input::Divider(Release)));
        glib::Propagation::Stop
    });
    area.connect_grab_broken_event(move |_, _| {
        send(Event::Input(key, Input::Divider(Cancel)));
        glib::Propagation::Proceed
    });
    area
}

enum Widget {
    Divider(gtk::EventBox),
    Label(gtk::Label),
    Button(gtk::Button),
    Field(gtk::Entry),
    Text(gtk::TextView, Option<Editor>, style::Document),
    List(List),
    Drawing(gtk::DrawingArea, super::drawing::Layer),
    Canvas(gtk::DrawingArea, Rc<RefCell<Scene>>),
}

pub(super) struct Mounted {
    binding: Option<crate::ButtonBinding>,
    scrollbar: bool,
    presentation: Option<u64>,
    range: bool,
    preedit: Option<Rc<Cell<bool>>>,
    widget: Widget,
    scroll: Option<gtk::ScrolledWindow>,
    bounds: Option<Rect>,
    role: Role,
}

impl Mounted {
    pub fn editor_selection(&self) -> Option<(String, std::ops::Range<usize>)> {
        let Widget::Text(view, Some(_), _) = &self.widget else {
            return None;
        };
        if self.composing() {
            return None;
        }
        Some(selection(&view.buffer()?))
    }

    pub fn composing(&self) -> bool {
        self.preedit.as_ref().is_some_and(|active| active.get())
    }

    pub fn new<A>(key: Key, control: &Control<A>, theme: Option<Theme>) -> Self {
        let widget = match control {
            Control::Divider { .. } => Widget::Divider(divider(key)),
            Control::Label { heading, .. } => {
                let label = gtk::Label::new(None);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                if *heading {
                    label.style_context().add_class("peel-heading");
                }
                Widget::Label(label)
            }
            Control::Button { range, .. } => {
                let button = gtk::Button::new();
                if range.is_some() {
                    viewport_pointer(&button);
                }
                if control.is_scrollbar() {
                    button.add_events(
                        gdk::EventMask::ENTER_NOTIFY_MASK | gdk::EventMask::LEAVE_NOTIFY_MASK,
                    );
                    button.connect_enter_notify_event(move |_, _| {
                        send(Event::ScrollbarHover(key, true));
                        glib::Propagation::Proceed
                    });
                    button.connect_leave_notify_event(move |_, _| {
                        send(Event::ScrollbarHover(key, false));
                        glib::Propagation::Proceed
                    });
                }
                button.connect_clicked(move |button| {
                    if button.parent().is_some() {
                        send(Event::Input(key, Input::Activate));
                    }
                });
                Widget::Button(button)
            }
            Control::Field { .. } => Widget::Field(field(key)),
            Control::Editor { .. } | Control::Document { .. } => {
                let view = gtk::TextView::new();
                view.set_wrap_mode(gtk::WrapMode::WordChar);
                view.set_left_margin(10);
                view.set_right_margin(10);
                view.set_top_margin(8);
                let editor = if let Control::Editor { document_id, .. } = control {
                    Some(Editor::new(key, *document_id, &view))
                } else {
                    None
                };
                let document = style::Document::default();
                if editor.is_none() {
                    document.connect(&view, key);
                    view.connect_scroll_event(move |_, event| {
                        use gdk::ScrollDirection as Dir;
                        let lines = match event.direction() {
                            Dir::Up => 1.,
                            Dir::Down => -1.,
                            Dir::Smooth => -event.delta().1,
                            _ => return glib::Propagation::Proceed,
                        };
                        send(Event::Wheel(key, lines)).into()
                    });
                }
                view.set_editable(editor.is_some());
                view.set_cursor_visible(editor.is_some());
                Widget::Text(view, editor, document)
            }
            Control::List {
                check,
                transfer,
                wrap,
                ..
            } => Widget::List(List::new(key, check.is_some(), transfer.is_some(), *wrap)),
            Control::Canvas {
                drawing: Some(layer),
                ..
            } => {
                let area = gtk::DrawingArea::new();
                let state = super::drawing::Layer::attach(&area, key, &layer.drawing);
                Widget::Drawing(area, state)
            }
            Control::Canvas { scene, .. } => {
                let area = gtk::DrawingArea::new();
                let scene = Rc::new(RefCell::new(scene.clone()));
                let shown = scene.clone();
                area.connect_draw(move |view, ctx| {
                    let scene = shown.borrow();
                    let (r, g, b) = style::components(scene.background);
                    ctx.set_source_rgb(r, g, b);
                    let _ = ctx.paint();
                    let rect = view.allocation();
                    ctx.scale(f64::from(rect.width()), f64::from(rect.height()));
                    for &[x, y, w, h, r, g, b, a] in scene.instances() {
                        ctx.set_source_rgba(r.into(), g.into(), b.into(), a.into());
                        ctx.rectangle(x.into(), y.into(), w.into(), h.into());
                        let _ = ctx.fill();
                    }
                    glib::Propagation::Proceed
                });
                Widget::Canvas(area, scene)
            }
        };
        let preedit = match &widget {
            Widget::Field(field) => {
                let active = Rc::new(Cell::new(false));
                let flag = active.clone();
                field.connect_preedit_changed(move |_, text| flag.set(!text.is_empty()));
                Some(active)
            }
            Widget::Text(view, Some(_), _) => {
                let active = Rc::new(Cell::new(false));
                let flag = active.clone();
                view.connect_preedit_changed(move |_, text| flag.set(!text.is_empty()));
                Some(active)
            }
            _ => None,
        };
        let mut this = Self {
            preedit,
            widget,
            scroll: None,
            bounds: None,
            presentation: None,
            role: control.role(),
            binding: control.button_binding().cloned(),
            scrollbar: control.is_scrollbar(),
            range: matches!(control, Control::Button { range: Some(_), .. }),
        };
        this.responder().set_widget_name(key);
        if theme.is_some() {
            this.responder().style_context().add_class("peel");
        }
        if matches!(
            control,
            Control::Document { .. } | Control::Editor { .. } | Control::List { .. }
        ) {
            let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
            scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
            scroll.add(this.responder());
            this.scroll = Some(scroll);
        }
        this
    }
    pub fn detach(&self, layout: &gtk::Layout) {
        if let Widget::Text(view, Some(editor), _) = &self.widget {
            let buffer = view.buffer().expect("editor buffer");
            let anchor = buffer
                .selection_bound()
                .map(|mark| buffer.iter_at_mark(&mark).offset());
            editor
                .suspended_selection
                .set(anchor.map(|a| (buffer.cursor_position(), a)));
        }
        layout.remove(self.view());
    }

    pub fn reattach(&mut self, layout: &gtk::Layout) {
        self.bounds = None;
        layout.put(self.view(), 0, 0);
        self.view().show_all();
        if let Widget::Text(view, Some(editor), _) = &self.widget {
            if let Some((head, anchor)) = editor.suspended_selection.take() {
                let buffer = view.buffer().expect("editor buffer");
                buffer.select_range(&buffer.iter_at_offset(head), &buffer.iter_at_offset(anchor));
            }
        }
    }

    pub fn editor_id(&self) -> Option<u64> {
        match &self.widget {
            Widget::Text(_, Some(e), _) => Some(e.id),
            _ => None,
        }
    }

    pub fn matches<A>(&self, control: &Control<A>) -> bool {
        if self.binding.as_ref() != control.button_binding()
            || self.scrollbar != control.is_scrollbar()
            || self.range != matches!(control, Control::Button { range: Some(_), .. })
        {
            return false;
        }
        match (&self.widget, control) {
            (Widget::Text(_, Some(e), _), Control::Editor { document_id, .. }) => {
                e.id == *document_id
            }
            (
                Widget::List(list),
                Control::List {
                    check,
                    transfer,
                    wrap,
                    ..
                },
            ) => {
                list.checkable == check.is_some()
                    && list.draggable == transfer.is_some()
                    && list.wrap == *wrap
            }
            (Widget::Drawing(..), _) => matches!(
                control,
                Control::Canvas {
                    drawing: Some(_),
                    ..
                }
            ),
            (Widget::Canvas(..), _) => matches!(control, Control::Canvas { drawing: None, .. }),
            _ => self.role == control.role(),
        }
    }
    pub fn open_row_menu(&self, key: Key, id: u64) {
        let Widget::List(list) = &self.widget else {
            return;
        };
        let (table, rows) = (list.table.clone(), list.rows.clone());
        glib::idle_add_local_once(move || {
            let Some(index) = rows
                .borrow()
                .position(id)
                .and_then(|i| i32::try_from(i).ok())
            else {
                return;
            };
            let path = gtk::TreePath::from_indicesv(&[index]);
            let (Some(menu), Some(window)) = (
                row_menu(&table, key, &rows.borrow(), &path),
                table.bin_window(),
            ) else {
                return;
            };
            let rect = table.background_area(Some(&path), None::<&gtk::TreeViewColumn>);
            menu.popup_at_rect(
                &window,
                &rect,
                gdk::Gravity::SouthWest,
                gdk::Gravity::NorthWest,
                None,
            );
            menu.select_first(true);
        });
    }

    pub fn responder(&self) -> &gtk::Widget {
        match &self.widget {
            Widget::Label(v) => v.upcast_ref(),
            Widget::Button(v) => v.upcast_ref(),
            Widget::Field(v) => v.upcast_ref(),
            Widget::Text(v, ..) => v.upcast_ref(),
            Widget::List(list) => list.table.upcast_ref(),
            Widget::Divider(v) => v.upcast_ref(),
            Widget::Drawing(v, _) | Widget::Canvas(v, _) => v.upcast_ref(),
        }
    }
    pub fn view(&self) -> &gtk::Widget {
        self.scroll
            .as_ref()
            .map_or_else(|| self.responder(), |s| s.upcast_ref())
    }
    pub fn sync<A>(&mut self, layout: &gtk::Layout, node: &Node<A>) {
        if self.bounds == Some(node.bounds)
            && self.presentation == Some(node.presentation_revision)
            && matches!(
                node.control,
                Control::Label { rich: None, .. } | Control::Button { .. }
            )
        {
            return;
        }
        self.presentation = Some(node.presentation_revision);
        if self.bounds != Some(node.bounds) {
            let b = node.bounds;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "GTK uses integral logical pixels, saturating at widget coordinate limits"
            )]
            let pixels = |n: f64| n.round() as i32;
            layout.move_(self.view(), pixels(b.x), pixels(b.y));
            self.view()
                .set_size_request(pixels(b.width), pixels(b.height));
            self.bounds = Some(b);
        }
        if let Some(accessible) = self.responder().accessible() {
            let name = node
                .control
                .accessibility_label()
                .unwrap_or_else(|| node.control.name());
            gtk::atk::prelude::AtkObjectExt::set_name(&accessible, name);
        }
        match (&mut self.widget, &node.control) {
            (Widget::Divider(_), Control::Divider { .. }) => {}
            (Widget::Label(v), Control::Label { text, style, .. }) => {
                let wrap = style.as_ref().is_some_and(|s| s.wrap_label);
                v.set_line_wrap(wrap);
                v.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
                v.set_ellipsize(if wrap {
                    gtk::pango::EllipsizeMode::None
                } else {
                    gtk::pango::EllipsizeMode::End
                });
                v.set_xalign(if style.as_ref().is_some_and(|s| s.centered) {
                    0.5
                } else if style.as_ref().is_some_and(|s| s.trailing) {
                    1.
                } else {
                    0.
                });
                v.set_text(text);
            }
            (
                Widget::Button(v),
                Control::Button {
                    title,
                    enabled,
                    radio,
                    ..
                },
            ) => {
                v.set_can_focus(!matches!(radio, Some((_, false))));
                if node.control.hit_label().is_some() {
                    v.style_context().add_class("peel-hit");
                } else {
                    v.style_context().remove_class("peel-hit");
                }
                if v.label().as_deref() != Some(title.as_str()) {
                    v.set_label(title);
                    if let Some(label) = v
                        .child()
                        .and_then(|child| child.downcast::<gtk::Label>().ok())
                    {
                        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    }
                }
                v.set_sensitive(*enabled);
            }
            (Widget::Field(v), Control::Field { name, value, .. }) => {
                v.set_placeholder_text(Some(name));
                if v.text().as_str() != value {
                    v.set_text(value);
                }
            }
            (Widget::List(list), Control::List { rows, .. }) => {
                list.sync(rows, node.selected, node.preserve_scroll)
            }
            (Widget::Text(v, Some(editor), _), Control::Editor { value, command, .. }) => {
                editor.command.set(*command);
                let buffer = v.buffer().expect("editor buffer");
                if contents(&buffer) != *value {
                    buffer.set_text(value);
                }
            }
            (
                Widget::Text(v, None, shown),
                Control::Document {
                    text,
                    style,
                    actions,
                    ..
                },
            ) => {
                let horizontal = style.as_ref().is_some_and(|s| s.horizontal_scroll);
                if horizontal != (v.wrap_mode() == gtk::WrapMode::None) {
                    let scroll = self.scroll.as_ref().expect("document scroll view");
                    if horizontal {
                        scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
                        v.set_wrap_mode(gtk::WrapMode::None);
                    } else {
                        v.set_wrap_mode(gtk::WrapMode::WordChar);
                        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
                    }
                }
                shown.sync(v, text, actions, style.as_deref());
            }
            (
                Widget::Drawing(area, shown),
                Control::Canvas {
                    drawing: Some(layer),
                    ..
                },
            ) => shown.sync(area, &layer.drawing),
            (Widget::Canvas(area, shown), Control::Canvas { scene, .. }) => {
                if !scene.same_snapshot(&shown.borrow()) {
                    shown.replace(scene.clone());
                    area.queue_draw();
                }
            }
            _ => unreachable!("changed GTK control without remount"),
        }
    }
}

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_preview(&mut self) {
        let Some(preview) = self.session.row_preview() else {
            if let Some((view, _)) = self.preview.take() {
                self.layout.remove(&view);
            }
            return;
        };
        let (view, width) = self.preview.get_or_insert_with(|| {
            let view = gtk::EventBox::new();
            let label = gtk::Label::new(Some(&preview.item.title()));
            label.set_widget_name("peel-row-preview");
            label.style_context().add_class("peel");
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            view.add(&label);
            self.layout.put(&view, 0, 0);
            view.show_all();
            let width = f64::from(label.layout().map_or(0, |layout| layout.pixel_size().0));
            (view, width)
        });
        let b = preview.bounds(*width);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "GTK uses integral logical coordinates"
        )]
        let pixels = |n: f64| n.round() as i32;
        view.set_size_request(pixels(b.width), pixels(b.height));
        self.layout.move_(view, pixels(b.x), pixels(b.y));
    }
}
