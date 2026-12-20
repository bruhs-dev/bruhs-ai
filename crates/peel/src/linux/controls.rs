mod groups;
mod list;
#[cfg(test)]
mod tests;

use super::{send, style, Event};
use crate::{edit, Control, Input, Key, Node, Rect, Role, Rows, Scene, Theme};
pub(super) use groups::relate as relate_groups;
use gtk::{gdk, glib, prelude::*};
use list::{row_menu, List};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn field(key: Key, secure: bool) -> gtk::Entry {
    let field = gtk::Entry::new();
    if secure {
        field.set_visibility(false);
        field.set_input_purpose(gtk::InputPurpose::Password);
        field.set_input_hints(gtk::InputHints::NO_SPELLCHECK);
    }
    field.connect_focus_out_event(move |_, _| {
        send(Event::Input(key, Input::Blur));
        glib::Propagation::Proceed
    });
    field.connect_changed(move |field| {
        let value = field.text().to_string();
        let input = if secure {
            Input::Secret(crate::SecretText::new(value))
        } else {
            Input::Edit(value)
        };
        send(Event::Input(key, input));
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
    apply_edit(buffer, handler, command, selection(buffer))
}

fn apply_edit(
    buffer: &gtk::TextBuffer,
    handler: edit::CommandHandler,
    command: edit::Command,
    (source, range): (String, std::ops::Range<usize>),
) -> bool {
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
    preedit: Rc<Cell<bool>>,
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
        view.connect_paste_clipboard(|view| {
            if send(Event::EditorPaste) {
                view.stop_signal_emission_by_name("paste-clipboard");
            }
        });
        let preedit = Rc::new(Cell::new(false));
        let flag = preedit.clone();
        view.connect_preedit_changed(move |_, text| flag.set(!text.is_empty()));
        let marked = preedit.clone();
        let mouse_handler = command.clone();
        let replacing = editing.clone();
        view.connect_button_press_event(move |view, event| {
            use gdk::ModifierType as Mods;
            let modifiers = Mods::SHIFT_MASK
                | Mods::CONTROL_MASK
                | Mods::MOD1_MASK
                | Mods::SUPER_MASK
                | Mods::META_MASK;
            if event.button() != 1
                || event.event_type() != gdk::EventType::ButtonPress
                || event.state().intersects(modifiers)
                || marked.get()
                || !view.is_editable()
                || event.window() != TextViewExt::window(view, gtk::TextWindowType::Text)
            {
                return glib::Propagation::Proceed;
            }
            let (Some(handler), Some(buffer), Some(iter)) = (
                mouse_handler.get(),
                view.buffer(),
                style::text_hit(view, event.position()),
            ) else {
                return glib::Propagation::Proceed;
            };
            let state = selection(&buffer);
            let Some((byte, _)) = state
                .0
                .char_indices()
                .nth(usize::try_from(iter.offset()).expect("character offset"))
            else {
                return glib::Propagation::Proceed;
            };
            replacing.set(true);
            let handled = apply_edit(&buffer, handler, edit::Command::Click(byte), state);
            replacing.set(false);
            if handled {
                view.grab_focus();
                send(Event::Input(key, Input::Edit(contents(&buffer))));
            }
            handled.into()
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
            preedit,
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
    Text(gtk::TextView, Option<Editor>, Box<style::Document>),
    List(List),
    Drawing(gtk::DrawingArea, super::drawing::Layer),
    Canvas(gtk::DrawingArea, Rc<RefCell<Scene>>),
    Group(gtk::Box),
}

pub(super) struct Mounted {
    binding: Option<crate::ButtonBinding>,
    scrollbar: bool,
    presentation: Option<u64>,
    expanded: Option<bool>,
    range: bool,
    preedit: Option<Rc<Cell<bool>>>,
    widget: Widget,
    scroll: Option<gtk::ScrolledWindow>,
    bounds: Option<Rect>,
    role: Role,
    secure: Option<u64>,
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
            Control::Group(group) => Widget::Group(groups::widget(group.alert)),
            Control::Button { range, .. } => {
                let button = if control.is_checkbox() {
                    gtk::CheckButton::new().upcast::<gtk::Button>()
                } else if control.toggled().is_some() {
                    gtk::ToggleButton::new().upcast::<gtk::Button>()
                } else {
                    gtk::Button::new()
                };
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
                    if button.parent().is_some() && !groups::syncing() {
                        send(Event::Input(key, Input::Activate));
                    }
                });
                Widget::Button(button)
            }
            Control::Field { .. } => Widget::Field(field(key, control.is_secure())),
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
                let document = Box::<style::Document>::default();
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
            Widget::Text(_, Some(editor), _) => Some(editor.preedit.clone()),
            _ => None,
        };
        let mut this = Self {
            preedit,
            widget,
            scroll: None,
            bounds: None,
            presentation: None,
            expanded: None,
            role: control.role(),
            binding: control.button_binding().cloned(),
            scrollbar: control.is_scrollbar(),
            range: matches!(control, Control::Button { range: Some(_), .. }),
            secure: control.secure_clear(),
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
            || self.secure.is_some() != control.is_secure()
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
            (Widget::Button(v), Control::Button { .. }) => {
                v.is::<gtk::ToggleButton>() == control.toggled().is_some()
                    && v.is::<gtk::CheckButton>() == control.is_checkbox()
            }
            (Widget::Group(_), Control::Group(group)) => groups::same(self.responder(), group),
            _ => self.role == control.role(),
        }
    }
    pub fn mark_move(&self, spot: Option<crate::RowSpot>) {
        if let Widget::List(list) = &self.widget {
            list::mark_move(list, spot);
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
            Widget::Group(v) => v.upcast_ref(),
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
            use gtk::atk::{ffi, prelude::AtkObjectExt};
            AtkObjectExt::set_name(&accessible, name);
            let expanded = node.control.expanded();
            if self.expanded != expanded {
                AtkObjectExt::set_description(
                    &accessible,
                    match expanded {
                        Some(true) => "Expanded",
                        Some(false) => "Collapsed",
                        None => "",
                    },
                );
                AtkObjectExt::notify_state_change(
                    &accessible,
                    u64::try_from(ffi::ATK_STATE_EXPANDED).expect("ATK state"),
                    expanded == Some(true),
                );
                self.expanded = expanded;
            }
        }
        match (&mut self.widget, &node.control) {
            (Widget::Divider(_), Control::Divider { .. }) => {}
            (Widget::Group(_), Control::Group(_)) => {}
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
                groups::press(v, node.control.toggled());
            }
            (Widget::Field(v), Control::Field { name, value, .. }) => {
                v.set_sensitive(node.control.is_enabled());
                v.set_placeholder_text(Some(name));
                if let Some(clear) = node.control.secure_clear() {
                    if self.secure.replace(clear) != Some(clear) {
                        v.set_text("");
                    }
                    let shown = node.control.secure_shown();
                    if gtk::prelude::EntryExt::is_visible(v) != shown {
                        v.set_visibility(shown);
                    }
                } else if v.text().as_str() != value {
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
                    reveals,
                    ..
                },
            ) => {
                shown.set_reveals(reveals);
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
            if let Some((view, ..)) = self.preview.take() {
                self.layout.remove(&view);
            }
            return;
        };
        if self
            .preview
            .as_ref()
            .is_some_and(|(_, _, badge)| *badge != preview.badge)
        {
            if let Some((view, ..)) = self.preview.take() {
                self.layout.remove(&view);
            }
        }
        let (view, width, _) = self.preview.get_or_insert_with(|| {
            let view = gtk::EventBox::new();
            let title = match preview.badge {
                Some(badge) => format!("{}  {badge}", preview.item.title()),
                None => preview.item.title().into_owned(),
            };
            let label = gtk::Label::new(Some(&title));
            label.set_widget_name("peel-row-preview");
            label.style_context().add_class("peel");
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            view.add(&label);
            self.layout.put(&view, 0, 0);
            view.show_all();
            let width = f64::from(label.layout().map_or(0, |layout| layout.pixel_size().0));
            (view, width, preview.badge)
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
