use super::*;

fn drag_button(button: &gtk::Button, press_y: f64, x: f64, y: f64) {
    let click = |kind, signal, x, y| {
        let mut event = gdk::Event::new(kind)
            .downcast::<gdk::EventButton>()
            .expect("button event");
        event.as_mut().button = 1;
        event.as_mut().x = x;
        event.as_mut().y = y;
        let event: &gdk::Event = &event;
        assert!(button.emit_by_name::<bool>(signal, &[event]));
    };
    click(
        gdk::EventType::ButtonPress,
        "button-press-event",
        10.,
        press_y,
    );
    let mut motion = gdk::Event::new(gdk::EventType::MotionNotify)
        .downcast::<gdk::EventMotion>()
        .expect("motion event");
    motion.as_mut().state = gdk::ModifierType::BUTTON1_MASK.bits();
    motion.as_mut().x = x;
    motion.as_mut().y = y;
    let event: &gdk::Event = &motion;
    assert!(button.emit_by_name::<bool>("motion-notify-event", &[event]));
    click(gdk::EventType::ButtonRelease, "button-release-event", x, y);
}

fn scroll_hours(root: &gtk::Widget) {
    let track = get::<gtk::Button>(root, "calendar-time-scroll");
    let start = std::time::Instant::now();
    while !track.is_mapped() || track.allocated_height() < 120 {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "calendar track layout"
        );
        glib::MainContext::default().iteration(false);
    }
    assert_eq!(track.allocated_width(), 16);
    let end = f64::from(track.allocated_height()) - 8.;
    drag_button(&track, 8., 8., end);
    get::<gtk::Button>(root, "slot-0-23");
    assert!(find(root, "slot-0-0").is_none());
    drag_button(&track, end, 8., 8.);
    get::<gtk::Button>(root, "slot-0-0");
    assert!(find(root, "agenda-title").is_none());
    println!("GTK calendar scrollbar reached both ends without creating an event");
}

fn draw_time_range(root: &gtk::Widget) {
    let slot = (0..24)
        .map(|h| format!("slot-0-{h}"))
        .filter(|k| find(root, k).is_some())
        .nth(1)
        .expect("second visible hour");
    let button = get::<gtk::Button>(root, &slot);
    let start = std::time::Instant::now();
    while !button.is_mapped() || button.allocated_height() < 32 {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "calendar layout"
        );
        glib::MainContext::default().iteration(false);
    }
    drag_button(&button, 4., 10., 60.);
    get::<gtk::Button>(root, "calendar-composer-more").emit_clicked();
    let hour = slot
        .strip_prefix("slot-0-")
        .expect("day slot")
        .parse::<u32>()
        .expect("hour");
    let from = get::<gtk::Entry>(root, "event-start").text();
    let to = get::<gtk::Entry>(root, "event-end").text();
    assert!(
        from.ends_with(&format!("T{hour:02}:00")),
        "{slot} began at {from}"
    );
    assert!(
        to.ends_with(&format!("T{:02}:30", hour + 1)),
        "{slot} ended at {to}"
    );
    get::<gtk::Button>(root, "agenda-cancel").emit_clicked();
    println!("GTK calendar range passed");
}

fn drag_board_task(root: &gtk::Widget) {
    use glib::translate::ToGlibPtr;
    get::<gtk::Button>(root, "task-mode-board").emit_clicked();
    let table = get::<gtk::TreeView>(root, "board-backlog");
    let heading = find(root, "board-todo-title").expect("column heading");
    let start = std::time::Instant::now();
    while !table.is_mapped() || table.allocated_width() < 50 || heading.allocated_width() < 20 {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "board layout"
        );
        glib::MainContext::default().iteration(false);
    }
    let area = table.background_area(
        Some(&gtk::TreePath::from_indicesv(&[0])),
        table.column(0).as_ref(),
    );
    let (x, y) = heading
        .translate_coordinates(&table, 10, 10)
        .expect("shared window");
    let (x, y) = table.convert_widget_to_bin_window_coords(x, y);
    let pointer = table.display().default_seat().and_then(|s| s.pointer());
    let button = |kind, signal: &str, x, y| {
        let mut click = gdk::Event::new(kind)
            .downcast::<gdk::EventButton>()
            .expect("mouse button");
        click.as_mut().window = table.bin_window().expect("row window").to_glib_full();
        click.as_mut().button = 1;
        click.as_mut().x = f64::from(x);
        click.as_mut().y = f64::from(y);
        click.set_device(pointer.as_ref());
        let event: &gdk::Event = &click;
        assert!(table.emit_by_name::<bool>(signal, &[event]), "{signal}");
    };
    button(
        gdk::EventType::ButtonPress,
        "button-press-event",
        area.x() + area.width() / 2,
        area.y() + area.height() / 2,
    );
    let mut motion = gdk::Event::new(gdk::EventType::MotionNotify)
        .downcast::<gdk::EventMotion>()
        .expect("mouse drag");
    motion.as_mut().window = table.bin_window().expect("row window").to_glib_full();
    motion.as_mut().x = f64::from(x);
    motion.as_mut().y = f64::from(y);
    motion.as_mut().state = gdk::ModifierType::BUTTON1_MASK.bits();
    motion.set_device(pointer.as_ref());
    let event: &gdk::Event = &motion;
    table.emit_by_name::<bool>("motion-notify-event", &[event]);
    assert_eq!(get::<gtk::Label>(root, "peel-row-preview").text(), "Review");
    button(gdk::EventType::ButtonRelease, "button-release-event", x, y);
    assert!(find(root, "peel-row-preview").is_none());
    assert_eq!(
        get::<gtk::TreeView>(root, "board-todo")
            .model()
            .expect("rows")
            .iter_n_children(None),
        1
    );
    assert!(find(root, "task-body").is_none());
    get::<gtk::Button>(root, "task-mode-list").emit_clicked();
}

pub fn check() {
    let root = gtk::Window::list_toplevels()
        .into_iter()
        .find(|w| find(w, "threads").is_some())
        .expect("Peel window");
    let display = root.display();
    let backend = display.type_().name();
    if let Ok(expected) = std::env::var("GDK_BACKEND") {
        assert!(
            backend.to_lowercase().contains(&expected),
            "{backend} did not match {expected}"
        );
    }
    let table = get::<gtk::TreeView>(&root, "threads");
    let rows = table.model().expect("table model");
    assert_eq!(rows.iter_n_children(None), 514);
    assert!(table.allocation().height() > 0);
    shortcut(&root, gdk::keys::constants::_2);
    assert!(get::<gtk::Label>(&root, "title")
        .text()
        .contains("thread 100:"));
    shortcut(&root, gdk::keys::constants::_1);
    assert!(get::<gtk::Label>(&root, "title")
        .text()
        .contains("thread 0:"));
    for expected in [127, 0] {
        shortcut(&root, gdk::keys::constants::k);
        let query = get::<gtk::Entry>(&root, "command-query");
        query.set_text("pin thread");
        query.emit_activate();
        assert!(table
            .selection()
            .path_is_selected(&gtk::TreePath::from_indicesv(&[expected])));
    }
    println!("GTK unpin and repin kept the same active thread");
    let scroll = table.vadjustment().expect("thread list scroll");
    let top = scroll.value();
    get::<gtk::Button>(&root, "previous").emit_clicked();
    assert!(table
        .selection()
        .path_is_selected(&gtk::TreePath::from_indicesv(&[513])));
    assert_eq!(scroll.value(), top);
    get::<gtk::Button>(&root, "next").emit_clicked();
    fold(&table, "Settled");
    assert_eq!(rows.iter_n_children(None), 386);
    for command in ["Settle", "Snooze", "Rename", "Archive thread"] {
        let snooze = command == "Snooze";
        use glib::translate::ToGlibPtr;
        if snooze {
            fold(&table, "Snoozed");
            assert_eq!(rows.iter_n_children(None), 258);
        }
        let start = std::time::Instant::now();
        let path = gtk::TreePath::from_indicesv(&[1]);
        let area = loop {
            let area = table.background_area(Some(&path), None::<&gtk::TreeViewColumn>);
            if let Some((Some(hit), ..)) = table.path_at_pos(12, area.y() + 4) {
                if hit == path {
                    break area;
                }
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "second row unavailable"
            );
            glib::MainContext::default().iteration(false);
        };
        let mut click = gdk::Event::new(gdk::EventType::ButtonPress)
            .downcast::<gdk::EventButton>()
            .expect("pointer event");
        click.as_mut().window = table.bin_window().expect("realized table").to_glib_full();
        click.as_mut().button = 3;
        click.as_mut().x = 12.;
        click.as_mut().y = f64::from(area.y() + 4);
        let pointer = table
            .display()
            .default_seat()
            .and_then(|seat| seat.pointer());
        click.set_device(pointer.as_ref());
        let event: &gdk::Event = &click;
        assert!(table.emit_by_name::<bool>("button-press-event", &[event]));
        let menu = gtk::Menu::for_attach_widget(&table)
            .into_iter()
            .find_map(|w| w.downcast::<gtk::Menu>().ok())
            .expect("thread menu");
        let item = menu
            .children()
            .into_iter()
            .filter_map(|v| v.downcast::<gtk::MenuItem>().ok())
            .find(|item| item.label().as_deref() == Some(command))
            .expect("row command");
        menu.activate_item(&item, true);
        if command == "Archive thread" {
            assert_eq!(rows.iter_n_children(None), 383);
            let press = |key| get::<gtk::Button>(&root, key).emit_clicked();
            press("settings");
            press("settings-archived");
            let open = || {
                let archived = get::<gtk::TreeView>(&root, "archive-list");
                assert_eq!(
                    archived
                        .model()
                        .expect("archive model")
                        .iter_n_children(None),
                    1
                );
                archived.row_activated(
                    &gtk::TreePath::from_indicesv(&[0]),
                    &archived.column(0).expect("archive column"),
                );
                assert_eq!(
                    get::<gtk::Label>(&root, "archive-thread").text(),
                    "Renamed 🍊"
                );
            };
            open();
            press("archive-delete");
            press("archive-cancel");
            open();
            press("archive-restore");
            assert!(find(&root, "archive-empty").is_some());
            press("settings-close");
            assert_eq!(rows.iter_n_children(None), 384);
            println!("GTK archived, canceled deletion and restored a renamed thread");
            continue;
        }
        if command == "Rename" {
            let edit = get::<gtk::Entry>(&root, "rename");
            assert!(edit.text().contains("100:"));
            let before = get::<gtk::Label>(&root, "title").text();
            edit.set_text("  Renamed 🍊  ");
            edit.emit_activate();
            assert!(edit.parent().is_none());
            assert_eq!(get::<gtk::Label>(&root, "title").text(), before);
            let row = rows.iter(&path).expect("renamed row");
            assert!(rows
                .value(&row, 0)
                .get::<String>()
                .expect("renamed row text")
                .starts_with("Renamed 🍊"));
            println!("GTK Rename updated inactive thread without switching");
            continue;
        }
        if snooze {
            let times = get::<gtk::TreeView>(&root, "snooze-options");
            assert_eq!(times.model().expect("times").iter_n_children(None), 5);
            times.row_activated(
                &gtk::TreePath::from_indicesv(&[0]),
                &times.column(0).expect("times column"),
            );
        }
        assert_eq!(rows.iter_n_children(None), if snooze { 257 } else { 385 });
        assert!(table
            .selection()
            .path_is_selected(&gtk::TreePath::from_indicesv(&[0])));
        get::<gtk::Button>(&root, "undo-shelf").emit_clicked();
        if snooze {
            assert_eq!(rows.iter_n_children(None), 258);
            fold(&table, "Snoozed");
        }
        assert_eq!(rows.iter_n_children(None), 386);
        if snooze {
            println!("GTK context menu snoozed another row and restored it");
        } else {
            println!("GTK context menu settled another row and restored it");
        }
    }
    let filter = get::<gtk::Entry>(&root, "filter");
    filter.set_text("no-native-title-matches-this-query");
    assert_eq!(rows.iter_n_children(None), 0);
    let missing = get::<gtk::Label>(&root, "no-matches");
    assert_eq!(missing.text(), "No threads match.");
    assert_eq!(missing.xalign(), 0.5);
    filter.set_text("101: CAFÉ");
    assert!(missing.parent().is_none());
    assert_eq!(rows.iter_n_children(None), 1);
    assert!(table.selection().selected().is_none());
    filter.emit_activate();
    assert!(get::<gtk::Label>(&root, "title").text().contains("101:"));
    let editor = get::<gtk::TextView>(&root, "draft");
    editor.buffer().expect("draft").set_text("Test 🍊 日本語");
    assert!(value(&get(&root, "reply")).contains("with Markdown, café and 日本語."));
    filter.set_text("");
    fold(&table, "Settled");
    assert_eq!(rows.iter_n_children(None), 514);
    let column = table.column(0).expect("list column");
    table.row_activated(&gtk::TreePath::from_indicesv(&[0]), &column);
    assert!(value(&get(&root, "draft")).is_empty());
    filter.set_text("101: CAFÉ");
    filter.emit_activate();
    assert_eq!(value(&get(&root, "draft")), "Test 🍊 日本語");
    get::<gtk::TextView>(&root, "draft").grab_focus();
    shortcut(&root, gdk::keys::constants::s);
    assert!(value(&get(&root, "draft")).is_empty());
    get::<gtk::Button>(&root, "stash").emit_clicked();
    let saved = get::<gtk::TreeView>(&root, "saved-prompts");
    assert_eq!(saved.model().expect("prompt rows").iter_n_children(None), 1);
    saved.row_activated(
        &gtk::TreePath::from_indicesv(&[0]),
        &saved.column(0).expect("prompt column"),
    );
    assert_eq!(value(&get(&root, "draft")), "Test 🍊 日本語");
    get::<gtk::Button>(&root, "stash").emit_clicked();
    get::<gtk::Button>(&root, "save-prompt").emit_clicked();
    assert_eq!(value(&get(&root, "draft")), "Test 🍊 日本語");
    assert_eq!(
        get::<gtk::Button>(&root, "stash")
            .label()
            .expect("prompt count"),
        "Saved prompts (2)"
    );
    let original = get::<gtk::TextView>(&root, "draft");
    shortcut(&root, gdk::keys::constants::k);
    let query = get::<gtk::Entry>(&root, "command-query");
    assert!(query.is_focus());
    query.set_text("toggle sidebar");
    assert_eq!(
        get::<gtk::TreeView>(&root, "command-results")
            .model()
            .expect("commands")
            .iter_n_children(None),
        1
    );
    get::<gtk::Button>(&root, "command-close").emit_clicked();
    get::<gtk::Button>(&root, "apps").emit_clicked();
    let apps = get::<gtk::TreeView>(&root, "apps-list");
    let mut up = gdk::Event::new(gdk::EventType::KeyPress)
        .downcast::<gdk::EventKey>()
        .expect("Up key");
    up.as_mut().window = apps.window().expect("Apps window").to_glib_full();
    let keyboard = display.default_seat().and_then(|seat| seat.keyboard());
    up.set_device(keyboard.as_ref());
    up.as_mut().keyval = *gdk::keys::constants::Up;
    let event: &gdk::Event = &up;
    assert!(apps.emit_by_name::<bool>("key-press-event", &[event]));
    let meetings = gtk::TreePath::from_indicesv(&[3]);
    assert!(
        apps.selection().path_is_selected(&meetings),
        "Apps should wrap to Meetings"
    );
    assert!(apps.emit_by_name::<bool>("key-press-event", &[event]));
    let path = gtk::TreePath::from_indicesv(&[2]);
    assert!(
        apps.selection().path_is_selected(&path),
        "Agenda should precede Meetings"
    );
    apps.row_activated(&path, &apps.column(0).expect("Apps label column"));
    get::<gtk::Button>(&root, "calendar-week").emit_clicked();
    for (kind, signal) in [
        (gdk::EventType::KeyPress, "key-press-event"),
        (gdk::EventType::KeyRelease, "key-release-event"),
    ] {
        let mut key = gdk::Event::new(kind)
            .downcast::<gdk::EventKey>()
            .expect("calendar key");
        key.as_mut().window = root.window().expect("Calendar window").to_glib_full();
        key.set_device(keyboard.as_ref());
        key.as_mut().keyval = *gdk::keys::constants::c;
        key.as_mut().hardware_keycode = 54;
        let event: &gdk::Event = &key;
        let claimed = root.emit_by_name::<bool>(signal, &[event]);
        assert!(kind == gdk::EventType::KeyRelease || claimed);
    }
    assert!(get::<gtk::Entry>(&root, "agenda-title").is_focus());
    get::<gtk::Button>(&root, "agenda-cancel").emit_clicked();
    get::<gtk::Button>(&root, "agenda-meetings").emit_clicked();
    get::<gtk::Button>(&root, "agenda-new").emit_clicked();
    get::<gtk::Entry>(&root, "agenda-title").set_text("Agenda");
    get::<gtk::TextView>(&root, "agenda-body")
        .buffer()
        .expect("meeting note buffer")
        .set_text("notes 🍊");
    get::<gtk::Button>(&root, "agenda-save").emit_clicked();
    assert!(find(&root, "agenda-empty").is_none());
    get::<gtk::Button>(&root, "agenda-chat").emit_clicked();
    assert_eq!(get::<gtk::TextView>(&root, "draft"), original);
    assert_eq!(value(&original), "Test 🍊 日本語");
    get::<gtk::Button>(&root, "model").emit_clicked();
    let models = get::<gtk::Entry>(&root, "model-query");
    assert!(models.is_focus());
    models.set_text("openai 5.4");
    models.emit_activate();
    let options = get::<gtk::TreeView>(&root, "model-options");
    assert!(options.is_focus());
    options.row_activated(
        &gtk::TreePath::from_indicesv(&[1]),
        &options.column(0).expect("effort column"),
    );
    get::<gtk::Button>(&root, "close-model").emit_clicked();
    assert_eq!(
        get::<gtk::Button>(&root, "model").label().expect("model"),
        "GPT-5.4"
    );
    assert_eq!(
        get::<gtk::Button>(&root, "effort").label().expect("effort"),
        "Medium"
    );
    assert_eq!(value(&original), "Test 🍊 日本語");
    get::<gtk::Button>(&root, "project-crumb").emit_clicked();
    assert!(get::<gtk::Entry>(&root, "project-filter").is_focus());
    get::<gtk::Button>(&root, "cancel-project").emit_clicked();
    assert_eq!(get::<gtk::TextView>(&root, "draft"), original);
    assert_eq!(value(&original), "Test 🍊 日本語");
    original.grab_focus();
    shortcut(&root, gdk::keys::constants::k);
    get::<gtk::TreeView>(&root, "command-results").grab_focus();
    let mut escape = gdk::Event::new(gdk::EventType::KeyPress)
        .downcast::<gdk::EventKey>()
        .expect("Escape");
    use glib::translate::ToGlibPtr;
    escape.as_mut().window = root.window().expect("native window").to_glib_full();
    let keyboard = display.default_seat().and_then(|seat| seat.keyboard());
    escape.set_device(keyboard.as_ref());
    escape.as_mut().keyval = *gdk::keys::constants::Escape;
    let escape: &gdk::Event = &escape;
    root.emit_by_name::<bool>("key-press-event", &[escape]);
    assert!(
        find(&root, "command-query").is_none(),
        "Escape from results"
    );
    assert!(original.is_focus());
    get::<gtk::Button>(&root, "palette").emit_clicked();
    let query = get::<gtk::Entry>(&root, "command-query");
    query.set_text("toggle sidebar");
    query.emit_activate();
    assert!(find(&root, "threads").is_none());
    get::<gtk::Button>(&root, "toggle").emit_clicked();
    assert_eq!(get::<gtk::Entry>(&root, "filter").text(), "101: CAFÉ");
    let buffer = original.buffer().expect("original draft buffer");
    buffer.select_range(&buffer.iter_at_offset(5), &buffer.iter_at_offset(6));
    get::<gtk::Button>(&root, "apps").emit_clicked();
    let apps = get::<gtk::TreeView>(&root, "apps-list");
    apps.row_activated(
        &gtk::TreePath::from_indicesv(&[1]),
        &apps.column(0).expect("Apps label column"),
    );
    get::<gtk::Button>(&root, "task-folder").emit_clicked();
    assert!(get::<gtk::Entry>(&root, "project-filter").is_focus());
    get::<gtk::Button>(&root, "cancel-project").emit_clicked();
    assert!(get::<gtk::Button>(&root, "task-folder").is_focus());
    get::<gtk::Button>(&root, "task-new-project").emit_clicked();
    get::<gtk::TreeView>(&root, "task-projects");
    get::<gtk::Button>(&root, "task-new").emit_clicked();
    assert!(get::<gtk::Entry>(&root, "task-title").is_focus());
    get::<gtk::Button>(&root, "task-form-cancel").emit_clicked();
    get::<gtk::Button>(&root, "task-new").emit_clicked();
    let title = get::<gtk::Entry>(&root, "task-title");
    title.set_text("Review");
    title.emit_activate();
    drag_board_task(&root);
    let tasks = get::<gtk::TreeView>(&root, "task-list");
    tasks.row_activated(
        &gtk::TreePath::from_indicesv(&[0]),
        &tasks.column(1).expect("task title after checkbox"),
    );
    let edited = get::<gtk::Entry>(&root, "task-detail-title");
    assert_eq!(edited.text(), "Review");
    edited.set_text("Edited 🍊");
    let due = get::<gtk::Entry>(&root, "task-detail-due");
    due.set_text("2028-01-31");
    get::<gtk::Button>(&root, "task-detail-due-picker").emit_clicked();
    get::<gtk::Button>(&root, "next-month").emit_clicked();
    get::<gtk::Button>(&root, "day-29").emit_clicked();
    assert_eq!(
        get::<gtk::Entry>(&root, "task-detail-due").text(),
        "2028-02-29"
    );
    assert!(get::<gtk::Button>(&root, "task-detail-due-picker").is_focus());
    let text = get::<gtk::TextView>(&root, "task-body");
    let description = text.buffer().expect("description buffer");
    description.set_text("Keep 🍊");
    description.select_range(
        &description.iter_at_offset(5),
        &description.iter_at_offset(6),
    );
    get::<gtk::Button>(&root, "task-detail-high").emit_clicked();
    get::<gtk::Button>(&root, "task-progress").emit_clicked();
    assert_eq!(get::<gtk::TextView>(&root, "task-body"), text);
    let (a, b) = description
        .selection_bounds()
        .expect("description selection");
    assert_eq!(
        description.text(&a, &b, false).expect("description text"),
        "🍊"
    );
    get::<gtk::Button>(&root, "task-delete").emit_clicked();
    assert_eq!(
        get::<gtk::Label>(&root, "remove-prompt").text(),
        "Delete task \"Edited 🍊\"?"
    );
    get::<gtk::Button>(&root, "remove-cancel").emit_clicked();
    get::<gtk::Button>(&root, "task-detail-close").emit_clicked();
    get::<gtk::Button>(&root, "task-new").emit_clicked();
    let title = get::<gtk::Entry>(&root, "task-title");
    title.set_text("Write the brief");
    title.emit_activate();
    assert!(find(&root, "draft").is_none());
    get::<gtk::Button>(&root, "apps").emit_clicked();
    let apps = get::<gtk::TreeView>(&root, "apps-list");
    apps.row_activated(
        &gtk::TreePath::from_indicesv(&[2]),
        &apps.column(0).expect("Apps label column"),
    );
    get::<gtk::Button>(&root, "calendar-plan").emit_clicked();
    get::<gtk::Label>(&root, "day-plan-review");
    get::<gtk::Button>(&root, "day-plan-cancel").emit_clicked();
    assert!(find(&root, "day-plan-apply").is_none());
    scroll_hours(&root);
    draw_time_range(&root);
    let slot = (0..24)
        .map(|h| format!("slot-0-{h}"))
        .find(|key| find(&root, key).is_some())
        .expect("visible hour");
    get::<gtk::Button>(&root, &slot).emit_clicked();
    let title = get::<gtk::Entry>(&root, "agenda-title");
    assert!(title.is_focus());
    title.emit_activate();
    assert!(!get::<gtk::Button>(&root, "agenda-save").is_sensitive());
    title.set_text("Pairing 🍊");
    title.emit_activate();
    get::<gtk::Button>(&root, "block-0-0").emit_clicked();
    assert_eq!(
        get::<gtk::Entry>(&root, "agenda-title").text(),
        "Pairing 🍊"
    );
    get::<gtk::Button>(&root, "agenda-delete").emit_clicked();
    get::<gtk::Button>(&root, "agenda-confirm").emit_clicked();
    assert!(find(&root, "block-0-0").is_none());
    let source = get::<gtk::Button>(&root, "calendar-task-1");
    let target = (0..24)
        .filter_map(|h| find(&root, &format!("slot-0-{h}")))
        .nth(1)
        .expect("next visible hour");
    let wait = std::time::Instant::now();
    while source.allocated_width() < 10 || target.allocated_height() < 30 {
        assert!(wait.elapsed() < std::time::Duration::from_secs(5));
        glib::MainContext::default().iteration(false);
    }
    let (x, y) = target
        .translate_coordinates(&source, 10, 2)
        .expect("same layout");
    drag_button(&source, 4., f64::from(x), f64::from(y));
    assert!(find(&root, "calendar-task-1").is_none());
    assert_eq!(
        get::<gtk::Button>(&root, "block-0-0").label().as_deref(),
        Some("Focus: Write the brief")
    );
    let block = |height| {
        let button = get::<gtk::Button>(&root, "block-0-0");
        let wait = std::time::Instant::now();
        while button.allocated_height() != height {
            assert!(
                wait.elapsed() < std::time::Duration::from_secs(5),
                "expected {height}, got {}",
                button.allocated_height()
            );
            glib::MainContext::default().iteration(false);
        }
        button
    };
    let before = block(39);
    let top = before
        .translate_coordinates(&root, 0, 0)
        .expect("calendar block in fixture")
        .1;
    drag_button(&before, 6., 10., 46.);
    let moved = block(39);
    assert_eq!(
        moved
            .translate_coordinates(&root, 0, 0)
            .expect("calendar block in fixture")
            .1,
        top + 40
    );
    drag_button(&moved, 36., 10., 60.);
    block(59).emit_clicked();
    let from = get::<gtk::Entry>(&root, "event-start").text();
    let to = get::<gtk::Entry>(&root, "event-end").text();
    let day = from
        .strip_suffix("T02:00")
        .expect("moved from the second hour");
    assert_eq!(to.as_str(), format!("{day}T03:30"));
    get::<gtk::Button>(&root, "agenda-cancel").emit_clicked();
    println!("GTK calendar task drop, move and resize passed");
    get::<gtk::Button>(&root, "calendar-connect").emit_clicked();
    get::<gtk::Label>(&root, "inbox-unavailable");
    get::<gtk::Button>(&root, "settings-close").emit_clicked();
    assert!(get::<gtk::Button>(&root, "calendar-connect").is_focus());
    println!("GTK Calendar Inbox focus passed");
    get::<gtk::Button>(&root, "calendar-month").emit_clicked();
    get::<gtk::Button>(&root, "calendar-planning").emit_clicked();
    get::<gtk::Button>(&root, "availability-end-plus").emit_clicked();
    get::<gtk::Button>(&root, "toggle-focus-protection").emit_clicked();
    get::<gtk::Button>(&root, "calendar-planning").emit_clicked();
    get::<gtk::Button>(&root, "calendar-find-0").emit_clicked();
    get::<gtk::Label>(&root, "calendar-rail-empty");
    if find(&root, "booking-title").is_none() {
        get::<gtk::Button>(&root, "booking-toggle").emit_clicked();
    }
    get::<gtk::Entry>(&root, "booking-title").set_text("Local demo");
    get::<gtk::Button>(&root, "booking-create").emit_clicked();
    let links = get::<gtk::TreeView>(&root, "booking-links");
    links.row_activated(
        &gtk::TreePath::from_indicesv(&[0]),
        &links.column(0).expect("link title"),
    );
    get::<gtk::Button>(&root, "booking-slot-0").emit_clicked();
    get::<gtk::Label>(&root, "booking-status");
    get::<gtk::Button>(&root, "booking-back").emit_clicked();
    get::<gtk::Button>(&root, "agenda-chat").emit_clicked();
    assert_eq!(get::<gtk::TextView>(&root, "draft"), original);
    assert!(original.is_focus());
    let (a, b) = buffer.selection_bounds().expect("draft selection");
    assert_eq!(
        buffer.text(&a, &b, false).expect("selected draft text"),
        "🍊"
    );
    get::<gtk::Button>(&root, "apps").emit_clicked();
    let apps = get::<gtk::TreeView>(&root, "apps-list");
    apps.row_activated(
        &gtk::TreePath::from_indicesv(&[2]),
        &apps.column(0).expect("Apps label column"),
    );
    get::<gtk::Button>(&root, "calendar-week").emit_clicked();
    get::<gtk::Button>(&root, "ask-agent-about-schedule").emit_clicked();
    assert!(original.is_focus());
    assert!(value(&original).ends_with("My request: "));
    assert_eq!(buffer.cursor_position(), buffer.char_count());
    println!("PEEL_GTK_PASS {backend}");
}
