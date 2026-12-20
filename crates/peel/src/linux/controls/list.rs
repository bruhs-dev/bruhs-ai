use super::*;

pub(super) fn row_menu(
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
    modifiers: gdk::ModifierType,
) {
    let rows = rows.clone();
    let spots = rows.clone();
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
    let spot = move |table: &gtk::TreeView, event_y: f64, x: f64| {
        row_spot(table, &spots.borrow(), x, event_y)
    };
    let release_spot = spot.clone();
    let down = pressed.clone();
    let start = hit.clone();
    table.connect_button_press_event(move |table, event| {
        if event.button() == 1 {
            if event.event_type() != gdk::EventType::ButtonPress {
                let hit = start(table, event);
                if let (gdk::EventType::DoubleButtonPress, Some(Input::Open(id))) =
                    (event.event_type(), &hit)
                {
                    let pending = down.take();
                    if pending == hit && !event.state().intersects(modifiers) {
                        send(Event::Row(crate::RowPointer::Cancel));
                        if send(Event::Input(key, Input::DoubleClick(*id))) {
                            return glib::Propagation::Stop;
                        }
                    }
                    down.set(pending);
                }
                return hit.is_some().into();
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
                let (bx, by) = event.position();
                let over = spot(table, by, bx);
                return send(Event::Row(crate::RowPointer::MoveOver(x, y, over))).into();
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
                let (bx, by) = event.position();
                let over = release_spot(table, by, bx);
                if matches!(input, Input::Open(_))
                    && point(table, event.position()).is_some_and(|(x, y)| {
                        send(Event::Row(crate::RowPointer::ReleaseOver(x, y, over)))
                    })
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

fn row_spot(table: &gtk::TreeView, rows: &Rows, x: f64, y: f64) -> Option<crate::RowSpot> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GTK hit testing uses integer pixels"
    )]
    let (px, py) = (x.floor() as i32, y.floor() as i32);
    let count = rows.items().len();
    let (path, area) = match table.path_at_pos(px, py) {
        Some((Some(path), ..)) => {
            let area = table.cell_area(Some(&path), None::<&gtk::TreeViewColumn>);
            (path, area)
        }
        _ => {
            let last = gtk::TreePath::from_indicesv(&[i32::try_from(count.checked_sub(1)?).ok()?]);
            let area = table.cell_area(Some(&last), None::<&gtk::TreeViewColumn>);
            if py < area.y() + area.height() {
                return None;
            }
            (last, area)
        }
    };
    let item = rows
        .items()
        .get(usize::try_from(*path.indices().first()?).ok()?)?;
    Some(crate::RowSpot {
        id: item.id,
        after: f64::from(py) >= f64::from(area.y()) + f64::from(area.height()) / 2.,
    })
}

pub(super) fn mark_move(list: &List, spot: Option<crate::RowSpot>) {
    let rows = list.rows.borrow();
    let target = spot.and_then(|spot| {
        let index = rows.position(spot.id)?;
        let position = if rows.disclosure_at(index).is_some() {
            gtk::TreeViewDropPosition::IntoOrBefore
        } else if spot.after {
            gtk::TreeViewDropPosition::After
        } else {
            gtk::TreeViewDropPosition::Before
        };
        Some((
            gtk::TreePath::from_indicesv(&[i32::try_from(index).ok()?]),
            position,
        ))
    });
    match target {
        Some((path, position)) => list.table.set_drag_dest_row(Some(&path), position),
        None => list
            .table
            .set_drag_dest_row(None, gtk::TreeViewDropPosition::Before),
    }
}

pub(super) struct List {
    pub(super) checkable: bool,
    pub(super) draggable: bool,
    pub(super) wrap: bool,
    model: gtk::ListStore,
    pub(super) table: gtk::TreeView,
    pub(super) rows: Rc<RefCell<Rows>>,
}
impl List {
    pub(super) fn new(key: Key, checkable: bool, draggable: bool, wrap: bool) -> Self {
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
            row_pointer(&table, checks.as_ref(), draggable, &rows, key, modifiers);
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

    pub(super) fn sync(&self, rows: &Rows, selected: Option<u64>, preserve_scroll: bool) {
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

#[cfg(test)]
mod tests;
