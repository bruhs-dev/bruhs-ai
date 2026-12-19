#[cfg(target_os = "linux")]
#[path = "support/boards.rs"]
mod board_fixture;
#[cfg(target_os = "linux")]
#[path = "gtk/boards.rs"]
mod boards;
#[cfg(target_os = "linux")]
#[path = "support/chat.rs"]
mod chat;
#[cfg(target_os = "linux")]
#[path = "gtk/preview.rs"]
mod preview;

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("This check requires Linux");
    std::process::exit(1)
}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    gtk::init().expect("GTK display");
    if std::env::args().nth(1).as_deref() == Some("--preview") {
        return preview::run();
    }
    if std::env::args().nth(1).as_deref() == Some("--boards") {
        return boards::run();
    }
    if std::env::args().nth(1).as_deref() == Some("--files") {
        let project = bruhs_os::temp::tempdir()?;
        let file = project.path().join("orange.txt");
        std::fs::write(&file, b"synthetic attachment")?;
        linux::pick_file(file);
        peel::run(
            "Peel files",
            780,
            640,
            chat::incomplete_login(project.path())?,
        )?;
        println!("GTK native file selection and removal passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--setup-copy") {
        let project = bruhs_os::temp::tempdir()?;
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
            if std::panic::catch_unwind(linux::setup_copy).is_err() {
                std::process::exit(1);
            }
            gtk::main_quit();
        });
        peel::run(
            "Peel setup",
            1280,
            740,
            chat::incomplete_login(project.path())?,
        )?;
        println!("GTK setup copy passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--question") {
        let (model, answers) = chat::questions();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
            if std::panic::catch_unwind(linux::question).is_err() {
                std::process::exit(1);
            }
            gtk::main_quit();
        });
        peel::run("Peel question", 1280, 740, model)?;
        chat::verify_answers(&answers);
        println!("GTK questions passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--inbox") {
        linux::inbox();
        peel::run("Peel Inbox", 1280, 900, chat::inbox()?)?;
        println!("GTK Inbox grant and focus passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--permission") {
        let (model, choices) = chat::reviews();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
            if std::panic::catch_unwind(linux::permission).is_err() {
                std::process::exit(1);
            }
            gtk::main_quit();
        });
        peel::run("Peel review", 1280, 740, model)?;
        assert_eq!(
            *choices.lock().expect("log"),
            [("first", false), ("second", true)]
        );
        println!("GTK permission passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--turn-diff") {
        let root = bruhs_os::temp::tempdir()?;
        linux::turn_diff();
        return peel::run("Peel review", 1280, 740, chat::turn_diff(root.path())?);
    }
    if std::env::args().nth(1).as_deref() == Some("--terminal") {
        let root = bruhs_os::temp::tempdir()?;
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
            if std::panic::catch_unwind(linux::terminal).is_err() {
                std::process::exit(1);
            }
            gtk::main_quit();
        });
        return peel::run("Peel terminal", 1280, 740, chat::terminal(root.path())?);
    }
    if std::env::args().nth(1).as_deref() == Some("--chat") {
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
            if std::panic::catch_unwind(linux::chat).is_err() {
                std::process::exit(1);
            }
        });
        return peel::run("Peel chat", 1410, 740, chat::fixture(true));
    }
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
        if std::panic::catch_unwind(linux::check).is_err() {
            std::process::exit(1);
        }
        gtk::main_quit();
    });
    peel::run("Peel checks", 1280, 640, bruhs_peel::sidebar())
}

#[cfg(target_os = "linux")]
mod linux {
    use gtk::{gdk, glib, prelude::*};

    fn shortcut(root: &gtk::Widget, key: gdk::keys::Key) {
        key_press(root, key, gdk::ModifierType::CONTROL_MASK);
    }

    pub(super) fn key_press(root: &gtk::Widget, key: gdk::keys::Key, flags: gdk::ModifierType) {
        let mut event = gdk::Event::new(gdk::EventType::KeyPress)
            .downcast::<gdk::EventKey>()
            .expect("key press");
        event.as_mut().keyval = *key;
        event.as_mut().state = flags.bits();
        let event: &gdk::Event = &event;
        assert!(root.emit_by_name::<bool>("key-press-event", &[event]));
    }

    pub(super) fn find(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if root.widget_name() == name {
            return Some(root.clone());
        }
        root.downcast_ref::<gtk::Container>()?
            .children()
            .iter()
            .find_map(|v| find(v, name))
    }
    pub(super) fn get<T: glib::IsA<gtk::Widget>>(root: &gtk::Widget, name: &str) -> T {
        find(root, name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .downcast::<T>()
            .expect("widget type")
    }
    fn fold(table: &gtk::TreeView, name: &str) {
        let rows = table.model().expect("table model");
        let prefix = format!("{name} (");
        let index = (0..rows.iter_n_children(None))
            .find(|&index| {
                rows.iter_nth_child(None, index)
                    .and_then(|row| rows.value(&row, 0).get::<String>().ok())
                    .is_some_and(|text| text.starts_with(&prefix))
            })
            .expect("shelf header");
        table.row_activated(
            &gtk::TreePath::from_indicesv(&[index]),
            &table.column(0).expect("list column"),
        );
    }

    pub(super) fn value(view: &gtk::TextView) -> String {
        let buffer = view.buffer().expect("text buffer");
        buffer
            .text(&buffer.start_iter(), &buffer.end_iter(), true)
            .expect("buffer contents")
            .to_string()
    }
    pub fn pick_file(file: std::path::PathBuf) {
        let mut stage = 0;
        let mut ticks = 0;
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ticks += 1;
                assert!(ticks < 180, "GTK picker stuck at {stage}");
                let windows = gtk::Window::list_toplevels();
                let root = windows
                    .iter()
                    .find(|w| find(w, "draft").is_some())
                    .expect("Peel window");
                let chooser = windows
                    .iter()
                    .filter_map(|w| w.downcast_ref::<gtk::FileChooserDialog>())
                    .find(|w| w.is_visible());
                let editor = get::<gtk::TextView>(root, "draft");
                match stage {
                    0 => {
                        editor.buffer().expect("draft buffer").set_text("Draft 🍊");
                        get::<gtk::Button>(root, "attach").emit_clicked();
                        stage = 1;
                    }
                    1 => {
                        if let Some(dialog) = chooser {
                            assert!(dialog.selects_multiple());
                            assert_eq!(dialog.action(), gtk::FileChooserAction::Open);
                            assert!(dialog.set_filename(&file));
                            stage = 2;
                        }
                    }
                    2 => {
                        if let Some(dialog) = chooser {
                            if dialog.filenames() == [file.clone()] {
                                stage = 3;
                                dialog.response(gtk::ResponseType::Accept);
                            }
                        }
                    }
                    _ => {
                        if find(root, "file-status").is_some()
                            && get::<gtk::Label>(root, "file-status").text() == "Ready"
                        {
                            assert!(get::<gtk::Label>(root, "file-name")
                                .text()
                                .contains("orange.txt"));
                            get::<gtk::Button>(root, "remove-file").emit_clicked();
                            assert!(find(root, "file-name").is_none());
                            assert_eq!(value(&editor), "Draft 🍊");
                            gtk::main_quit();
                            return glib::ControlFlow::Break;
                        }
                    }
                }
                glib::ControlFlow::Continue
            }))
            .unwrap_or_else(|_| std::process::exit(1))
        });
    }

    pub fn setup_copy() {
        let root = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| find(w, "setup-command").is_some())
            .expect("setup window");
        let editor = get::<gtk::TextView>(&root, "draft");
        editor.buffer().expect("draft buffer").set_text("Draft 🍊");
        let copy = get::<gtk::Button>(&root, "setup-copy");
        assert_eq!(
            get::<gtk::Label>(&root, "setup-command").text(),
            "codex login"
        );
        copy.emit_clicked();
        assert_eq!(copy.label().expect("copy status"), "Copied");
        let clipboard = gtk::Clipboard::default(&gdk::Display::default().expect("test display"))
            .expect("test clipboard");
        assert_eq!(
            clipboard.wait_for_text().expect("copied command"),
            "codex login"
        );
        get::<gtk::Button>(&root, "setup-login").emit_clicked();
        assert!(find(&root, "setup-copy").is_none());
        assert_eq!(value(&editor), "Draft 🍊");
        let buffer = editor.buffer().expect("draft");
        buffer.select_range(&buffer.iter_at_offset(6), &buffer.iter_at_offset(7));
        get::<gtk::Button>(&root, "dictate").emit_clicked();
        get::<gtk::Button>(&root, "dictation-stop").emit_clicked();
        assert_eq!(value(&editor), "Draft spoken pear");
        println!("GTK dictation replaced selected emoji");
        buffer.set_text("Draft 🍊");
        editor.grab_focus();
        buffer.select_range(&buffer.iter_at_offset(6), &buffer.iter_at_offset(7));
        let voice_key = |pressed: bool, key: gdk::keys::Key, code| {
            use glib::translate::ToGlibPtr;
            let (kind, signal) = if pressed {
                (gdk::EventType::KeyPress, "key-press-event")
            } else {
                (gdk::EventType::KeyRelease, "key-release-event")
            };
            let mut event = gdk::Event::new(kind)
                .downcast::<gdk::EventKey>()
                .expect("voice key");
            event.as_mut().window = root.window().expect("Peel window").to_glib_full();
            let keyboard = root
                .display()
                .default_seat()
                .and_then(|seat| seat.keyboard());
            event.set_device(keyboard.as_ref());
            event.as_mut().keyval = *key;
            event.as_mut().hardware_keycode = code;
            event.as_mut().state =
                (gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::MOD1_MASK).bits();
            let event: &gdk::Event = &event;
            let handled = root.emit_by_name::<bool>(signal, &[event]);
            assert!(!pressed || handled);
        };
        voice_key(true, gdk::keys::constants::v, 55);
        voice_key(true, gdk::keys::constants::v, 55);
        voice_key(false, gdk::keys::constants::c, 54);
        assert!(find(&root, "dictation-stop").is_some());
        voice_key(false, gdk::keys::constants::Alt_L, 64);
        voice_key(false, gdk::keys::constants::v, 55);
        assert_eq!(value(&editor), "Draft spoken pear");
        assert!(editor.is_focus());
        println!("GTK dictation shortcut, repeat, modifier release and focus passed");
    }

    pub fn question() {
        let root = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| find(w, "draft").is_some())
            .expect("Peel question window");
        let editor = get::<gtk::TextView>(&root, "draft");
        let draft = editor.buffer().expect("composer");
        let click = |key| get::<gtk::Button>(&root, key).emit_clicked();
        draft.set_text("Release");
        click("send");
        draft.set_text("Later 🍊");
        let answer = get::<gtk::TextView>(&root, "question-text");
        answer.buffer().expect("answer").set_text("Build 🍊");
        let body = get::<gtk::TextView>(&root, "question-body");
        assert!(value(&body).contains("Which build"));
        body.grab_focus();
        let mut event = gdk::Event::new(gdk::EventType::KeyPress)
            .downcast::<gdk::EventKey>()
            .expect("digit");
        event.as_mut().keyval = u32::from(b'1');
        let event: &gdk::Event = &event;
        assert!(root.emit_by_name::<bool>("key-press-event", &[event]));
        let stale = get::<gtk::Button>(&root, "question-choice-1");
        click("question-next");
        stale.emit_clicked();
        click("question-choice-0");
        click("question-choice-1");
        click("question-back");
        assert_eq!(value(&get(&root, "question-text")), "Build 🍊");
        click("question-next");
        click("question-next");
        assert_eq!(value(&editor), "Later 🍊");
    }

    pub fn inbox() {
        let mut stage = 0;
        let mut ticks = 0;
        glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ticks += 1;
                assert!(ticks < 100, "Inbox stalled at {stage}");
                let root = gtk::Window::list_toplevels()
                    .into_iter()
                    .find(|w| find(w, "settings").is_some() || find(w, "settings-close").is_some())
                    .expect("Inbox fixture");
                let press = |key| get::<gtk::Button>(&root, key).emit_clicked();
                match stage {
                    0 => {
                        press("settings");
                        let appearance = get::<gtk::Button>(&root, "settings-appearance");
                        appearance.emit_clicked();
                        assert!(appearance.is_focus());
                        key_press(
                            &root,
                            gdk::keys::constants::Down,
                            gdk::ModifierType::empty(),
                        );
                        assert!(get::<gtk::Button>(&root, "settings-keyboard").is_focus());
                        press("settings-keyboard");
                        let filter = get::<gtk::Entry>(&root, "keyboard-search");
                        filter.set_text("Pin thread");
                        filter.emit_activate();
                        press("keyboard-record");
                        shortcut(&root, gdk::keys::constants::b);
                        assert_eq!(
                            get::<gtk::Entry>(&root, "keyboard-key").text().as_str(),
                            "mod+b"
                        );
                        assert!(get::<gtk::Label>(&root, "keyboard-feedback")
                            .text()
                            .contains("Toggle sidebar"));
                        for (key, name) in [
                            (gdk::keys::constants::F6, "mod+f6"),
                            (gdk::keys::constants::Left, "mod+left"),
                        ] {
                            press("keyboard-record");
                            shortcut(&root, key);
                            assert_eq!(
                                get::<gtk::Entry>(&root, "keyboard-key").text().as_str(),
                                name
                            );
                        }
                        press("keyboard-record");
                        key_press(
                            &root,
                            gdk::keys::Key::from_unicode('8'),
                            gdk::ModifierType::MOD1_MASK,
                        );
                        assert_eq!(
                            get::<gtk::Entry>(&root, "keyboard-key").text().as_str(),
                            "alt+8"
                        );
                        press("keyboard-cancel");
                        assert!(find(&root, "keyboard-list").is_some());
                        println!("GTK keyboard recording, conflict and cancellation passed");
                        press("settings-appearance");
                        key_press(
                            &root,
                            gdk::keys::constants::Down,
                            gdk::ModifierType::empty(),
                        );
                        key_press(
                            &root,
                            gdk::keys::constants::Down,
                            gdk::ModifierType::empty(),
                        );
                        assert!(get::<gtk::Button>(&root, "settings-inbox").is_focus());
                        key_press(
                            &root,
                            gdk::keys::constants::Home,
                            gdk::ModifierType::empty(),
                        );
                        assert!(get::<gtk::Button>(&root, "settings-notifications").is_focus());
                        assert!(find(&root, "width-wide").is_some());
                        shortcut(&root, gdk::keys::constants::f);
                        let field = get::<gtk::Entry>(&root, "settings-search");
                        assert!(field.is_focus());
                        field.set_text("outlook");
                        field.set_position(-1);
                        shortcut(&root, gdk::keys::constants::f);
                        assert_eq!(field.selection_bounds(), Some((0, 7)));
                        let results = get::<gtk::TreeView>(&root, "settings-results");
                        assert_eq!(results.selection().selected_rows().0[0].indices(), [0]);
                        field.emit_activate();
                        assert!(find(&root, "settings-results").is_none());
                        println!("GTK Settings search and Inbox selection passed");
                        stage = 1;
                    }
                    1 if find(&root, "inbox-overview").is_some() => {
                        let list = get::<gtk::TreeView>(&root, "inbox-overview");
                        assert_eq!(
                            list.model()
                                .expect("Inbox list model")
                                .iter_n_children(None),
                            10
                        );
                        let open = |row| {
                            let list = get::<gtk::TreeView>(&root, "inbox-overview");
                            list.row_activated(
                                &gtk::TreePath::from_indicesv(&[row]),
                                list.columns().last().expect("account title column"),
                            );
                        };
                        open(2);
                        let expanded = get::<gtk::TreeView>(&root, "inbox-overview");
                        assert_eq!(
                            expanded
                                .model()
                                .expect("Inbox expanded model")
                                .iter_n_children(None),
                            12
                        );
                        assert_eq!(expanded.selection().selected_rows().0[0].indices(), [2]);
                        assert!(expanded.is_focus());
                        open(2);
                        let collapsed = get::<gtk::TreeView>(&root, "inbox-overview");
                        assert_eq!(
                            collapsed
                                .model()
                                .expect("Inbox collapsed model")
                                .iter_n_children(None),
                            10
                        );
                        open(0);
                        assert!(find(&root, "inbox-access").is_some());
                    }
                    1 if find(&root, "inbox-access").is_some() => {
                        press("inbox-access");
                        let list = get::<gtk::TreeView>(&root, "inbox-bruhs");
                        assert!(list.is_focus());
                        let mut key = gdk::Event::new(gdk::EventType::KeyPress)
                            .downcast::<gdk::EventKey>()
                            .expect("space key");
                        key.as_mut().keyval = *gdk::keys::constants::space;
                        let event: &gdk::Event = &key;
                        assert!(list.emit_by_name::<bool>("key-press-event", &[event]));
                        stage = 2;
                    }
                    2 if find(&root, "inbox-access-busy").is_none() => {
                        let list = get::<gtk::TreeView>(&root, "inbox-bruhs");
                        assert!(list.is_focus());
                        assert_eq!(list.selection().selected_rows().0[0].indices(), [1]);
                        press("settings-close");
                        let summary = get::<gtk::Button>(&root, "inbox-access");
                        assert!(summary.is_focus());
                        assert_eq!(summary.label().as_deref(), Some("Bruhs with access: ash"));
                        gtk::main_quit();
                        return glib::ControlFlow::Break;
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            }))
            .unwrap_or_else(|_| std::process::exit(1))
        });
    }

    pub fn permission() {
        let root = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| find(w, "draft").is_some())
            .expect("Peel review window");
        let editor = get::<gtk::TextView>(&root, "draft");
        let draft = editor.buffer().expect("draft");
        draft.set_text("Review");
        get::<gtk::Button>(&root, "send").emit_clicked();
        let approve = || get::<gtk::Button>(&root, "permission-approve");
        let first = approve();
        draft.set_text("Draft 🍊");
        assert_eq!(first, approve());
        assert!(value(&get(&root, "permission-input")).contains("fixture.txt"));
        get::<gtk::Button>(&root, "permission-deny").emit_clicked();
        let second = approve();
        assert_ne!(first, second);
        first.emit_clicked();
        assert_eq!(second, approve());
        second.emit_clicked();
        assert!(find(&root, "permission-approve").is_none());
        assert_eq!(value(&editor), "Draft 🍊");
    }

    fn check_columns(doc: &gtk::TextView, content: &str) {
        use gtk::{cairo, TextWindowType};
        let mut surface = cairo::ImageSurface::create(
            cairo::Format::ARgb32,
            doc.allocated_width(),
            doc.allocated_height(),
        )
        .expect("capture");
        doc.draw(&cairo::Context::new(&surface).expect("context"));
        let buffer = doc.buffer().expect("document");
        let stride = usize::try_from(surface.stride()).expect("positive stride");
        let pixels = surface.data().expect("pixels");
        for (i, row) in content.lines().enumerate() {
            if row == "12 unmodified lines" {
                let at = buffer.iter_at_line(i32::try_from(i).expect("divider"));
                let x = doc.iter_location(&at).x();
                assert!(x > 60, "GTK divider starts at {x}");
            }
            if !row.starts_with("-old")
                && !row.starts_with("+historical")
                && !row.starts_with("-fn original")
                && !row.starts_with("+fn changed")
            {
                continue;
            }
            let rect =
                doc.iter_location(&buffer.iter_at_line(i32::try_from(i).expect("fixture line")));
            let (_, top) = doc.buffer_to_window_coords(TextWindowType::Widget, 0, rect.y());
            let ink = |x: usize| {
                (top..top + rect.height()).any(|y| {
                    let start = usize::try_from(y).expect("visible row") * stride + 4 * x;
                    pixels[start..start + 4 * 16]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[0] > 75 && p[1] > 75 && p[2] > 75)
                })
            };
            assert_eq!(
                (ink(22), ink(62)),
                (row.starts_with('-'), row.starts_with('+')),
                "GTK columns for {row}"
            );
        }
    }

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

    fn click_review_cell(table: &gtk::TreeView, index: i32, release: i32) {
        use glib::translate::ToGlibPtr;
        let path = gtk::TreePath::from_indicesv(&[0]);
        let column = table.column(index).expect("review column");
        let start = std::time::Instant::now();
        let (x, y) = loop {
            let area = table.background_area(Some(&path), Some(&column));
            let x = area.x() + area.width() / 2;
            let y = area.y() + area.height() / 2;
            if let Some((Some(row), Some(col), ..)) = table.path_at_pos(x, y) {
                if row == path && col == column {
                    break (x, y);
                }
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(5),
                "review cell {index}"
            );
            glib::MainContext::default().iteration(false);
        };
        let pointer = table
            .display()
            .default_seat()
            .and_then(|seat| seat.pointer());
        for (kind, signal) in [
            (gdk::EventType::ButtonPress, "button-press-event"),
            (gdk::EventType::ButtonRelease, "button-release-event"),
        ] {
            let mut click = gdk::Event::new(kind)
                .downcast::<gdk::EventButton>()
                .expect("click");
            click.as_mut().window = table.bin_window().expect("row window").to_glib_full();
            click.as_mut().button = 1;
            let x = if kind == gdk::EventType::ButtonRelease && release != index {
                let other = table.column(release).expect("release column");
                let area = table.background_area(Some(&path), Some(&other));
                area.x() + area.width() / 2
            } else {
                x
            };
            click.as_mut().x = f64::from(x);
            click.as_mut().y = f64::from(y);
            click.set_device(pointer.as_ref());
            let event: &gdk::Event = &click;
            table.emit_by_name::<bool>(signal, &[event]);
        }
    }

    fn check_review_button(button: &gtk::Button) {
        use gtk::cairo;
        let (width, height) = (button.allocated_width(), button.allocated_height());
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, width, height)
            .expect("button capture");
        button.draw(&cairo::Context::new(&surface).expect("button context"));
        let pixels = surface.data().expect("button pixels");
        let mut ink = 0;
        let mut paper = 0;
        for pixel in pixels.as_chunks::<4>().0 {
            if pixel[3] > 240 && pixel[..3].iter().all(|&c| c > 120) {
                ink += 1;
            }
            if pixel[3] < 16 || pixel[..3].iter().all(|&c| c < 80) {
                paper += 1;
            }
        }
        assert!(
            ink >= 10 && paper > pixels.len() / 8,
            "Unreadable Open button, {ink} bright and {paper} dark or clear pixels"
        );
        assert_eq!(
            (width, height),
            (56, 24),
            "GTK button exceeded its layout slot"
        );
        let accessible = button.accessible().expect("Open button accessibility");
        assert_eq!(
            gtk::atk::prelude::AtkObjectExt::name(&accessible).as_deref(),
            Some("Open demo.rs in editor")
        );
    }

    fn click_link(view: &gtk::TextView, label: &str, drag: bool) {
        use glib::translate::ToGlibPtr;
        static TIME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1000);
        let time = TIME.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
        let text = value(view);
        let offset = text[..text.rfind(label).expect("inline action")]
            .chars()
            .count();
        let buffer = view.buffer().expect("reply buffer");
        let window = TextViewExt::window(view, gtk::TextWindowType::Text).expect("text window");
        let pointer = view.display().default_seat().and_then(|s| s.pointer());
        for kind in [gdk::EventType::ButtonPress, gdk::EventType::ButtonRelease] {
            let at = if drag && kind == gdk::EventType::ButtonRelease {
                0
            } else {
                offset
            };
            let rect =
                view.iter_location(&buffer.iter_at_offset(at.try_into().expect("link offset")));
            let (x, y) =
                view.buffer_to_window_coords(gtk::TextWindowType::Text, rect.x() + 1, rect.y() + 2);
            let mut click = gdk::Event::new(kind)
                .downcast::<gdk::EventButton>()
                .expect("button event");
            click.as_mut().time = time + u32::from(kind == gdk::EventType::ButtonRelease) * 25;
            click.as_mut().window = window.to_glib_full();
            click.as_mut().button = 1;
            click.as_mut().x = x.into();
            click.as_mut().y = y.into();
            click.set_device(pointer.as_ref());
            let event: &gdk::Event = &click;
            view.event(event);
        }
    }

    pub fn turn_diff() {
        let mut card_step = 0;
        let mut stage = 0;
        let mut ticks = 0;
        glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ticks += 1;
                assert!(ticks < 160, "GTK turn diff stalled at {stage}");
                let Some(root) = gtk::Window::list_toplevels()
                    .into_iter()
                    .find(|w| find(w, "draft").is_some())
                else {
                    return glib::ControlFlow::Continue;
                };
                let draft = get::<gtk::TextView>(&root, "draft");
                match stage {
                    0 => {
                        draft.buffer().expect("draft").set_text("Review");
                        get::<gtk::Button>(&root, "send").emit_clicked();
                    }
                    1 => {
                        let reply = get::<gtk::TextView>(&root, "reply");
                        let text = value(&reply);
                        let buffer = reply.buffer().expect("reply buffer");
                        let code = super::chat::SELECTED_CODE;
                        if let Some(wake) = super::chat::pending_edit() {
                            assert!(!text.contains("Open diff"));
                            let start = text[..text.find(code).expect("selected code")]
                                .chars()
                                .count();
                            let at = |n: usize| {
                                buffer.iter_at_offset(n.try_into().expect("code offset"))
                            };
                            buffer.select_range(&at(start), &at(start + code.len()));
                            wake.wake();
                        }
                        if !text.contains("Tail Done") {
                            return glib::ControlFlow::Continue;
                        }
                        if card_step == 0 {
                            let (a, b) = buffer.selection_bounds().expect("selected code");
                            assert_eq!(buffer.text(&a, &b, true).as_deref(), Some(code));
                            println!("GTK code selection survived edit output and completion");
                        }
                        match card_step {
                            0 => {
                                draft.buffer().expect("draft").set_text("keep 🍊");
                                click_link(&reply, "changed file", true);
                                assert!(value(&reply).contains("⌄"));
                            }
                            1 => {
                                click_link(&reply, "file  +", false);
                                assert!(value(&reply).contains("›"));
                            }
                            2 => {
                                click_link(&reply, "changed file", false);
                                assert!(value(&reply).contains("⌄"));
                            }
                            _ => click_link(&reply, "Open diff", false),
                        }
                        card_step += 1;
                        if card_step <= 3 {
                            return glib::ControlFlow::Continue;
                        }
                    }
                    2..=4 => {
                        if find(&root, "panel-content").is_none() {
                            return glib::ControlFlow::Continue;
                        }
                        let doc = get::<gtk::TextView>(&root, "panel-content");
                        let content = value(&doc);
                        assert!(doc.border_window_size(gtk::TextWindowType::Left) >= 80);
                        root.downcast_ref::<gtk::Window>()
                            .expect("fixture window")
                            .check_resize();
                        if !doc.is_mapped() || doc.allocated_width() < 80 {
                            return glib::ControlFlow::Continue;
                        }
                        doc.size_allocate(&doc.allocation());
                        check_columns(&doc, &content);
                        check_review_button(&get(&root, "panel-open-editor"));
                        let git = stage == 3;
                        assert!(content.contains(if git {
                            "-fn original()"
                        } else {
                            "-old\n+historical"
                        }));
                        assert_eq!(content.contains("+historical 🍊"), !git, "{content}");
                        assert_eq!(content.contains("+fn changed()"), git, "{content}");
                        if stage == 2 {
                            get::<gtk::Button>(&root, "panel-docs").emit_clicked();
                            assert!(find(&root, "panel-content").is_none());
                            get::<gtk::Button>(&root, "panel-all").emit_clicked();
                            let files = get::<gtk::TreeView>(&root, "panel-review");
                            click_review_cell(&files, 0, 1);
                            assert_eq!(value(&get(&root, "panel-content")), content);
                            assert_eq!(
                                get::<gtk::Label>(&root, "panel-viewed").text(),
                                "0 of 1 viewed"
                            );
                            click_review_cell(&files, 1, 1);
                            assert_eq!(
                                get::<gtk::Label>(&root, "panel-viewed").text(),
                                "0 of 1 viewed"
                            );
                            assert!(!value(&get(&root, "panel-content")).contains("+historical"));
                            click_review_cell(&files, 1, 1);
                            assert_eq!(value(&get(&root, "panel-content")), content);
                            click_review_cell(&files, 0, 0);
                            assert_eq!(
                                get::<gtk::Label>(&root, "panel-viewed").text(),
                                "1 of 1 viewed"
                            );
                            assert!(!value(&get(&root, "panel-content")).contains("+historical"));
                            let mut key = gdk::Event::new(gdk::EventType::KeyPress)
                                .downcast::<gdk::EventKey>()
                                .expect("key press");
                            key.as_mut().keyval = *gdk::keys::constants::space;
                            let event: &gdk::Event = &key;
                            assert!(files.emit_by_name::<bool>("key-press-event", &[event]));
                            assert_eq!(
                                get::<gtk::Label>(&root, "panel-viewed").text(),
                                "0 of 1 viewed"
                            );
                            assert_eq!(value(&get(&root, "panel-content")), content);
                            println!("GTK review filters, marking and folding passed");
                        }
                        if stage == 4 {
                            get::<gtk::Button>(&root, "panel-close").emit_clicked();
                            assert_eq!(value(&draft), "keep 🍊");
                            println!("GTK recorded turn, working tree and draft passed");
                            gtk::main_quit();
                            return glib::ControlFlow::Break;
                        }
                        if git {
                            super::chat::check_git_review(&content);
                            stage = 8;
                        } else {
                            get::<gtk::Button>(&root, "panel-open-editor").emit_clicked();
                            stage = 5;
                        }
                        return glib::ControlFlow::Continue;
                    }
                    5 => {
                        if find(&root, "panel-editor-choices").is_none() {
                            return glib::ControlFlow::Continue;
                        }
                        let list = get::<gtk::TreeView>(&root, "panel-editor-choices");
                        assert_eq!(list.model().expect("editors").iter_n_children(None), 1);
                        list.row_activated(
                            &gtk::TreePath::from_indicesv(&[0]),
                            &list.column(0).expect("editor column"),
                        );
                    }
                    8..=11 => {
                        let doc = get::<gtk::TextView>(&root, "panel-content");
                        let content = value(&doc);
                        let buf = doc.buffer().expect("patch buffer");
                        let at = |s: &str| {
                            buf.iter_at_offset(
                                i32::try_from(
                                    content[..content.find(s).expect("long line")]
                                        .chars()
                                        .count(),
                                )
                                .expect("offset"),
                            )
                        };
                        let first = doc.iter_location(&at("+fn changed"));
                        let last = at("THE_LINE_END");
                        let pos = doc.iter_location(&last);
                        let scroll = doc.hadjustment().expect("horizontal adjustment");
                        if stage == 8 {
                            let mut end = last;
                            end.forward_chars(
                                i32::try_from("THE_LINE_END".len()).expect("marker length"),
                            );
                            buf.select_range(&last, &end);
                        }
                        let (a, b) = buf.selection_bounds().expect("selection");
                        assert_eq!(buf.text(&a, &b, true).as_deref(), Some("THE_LINE_END"));
                        if stage == 8 || stage == 11 {
                            assert!(pos.y() > first.y());
                            assert_eq!(scroll.value(), 0.);
                        } else {
                            assert_eq!(pos.y(), first.y());
                            assert!(scroll.upper() > scroll.page_size());
                            assert!(pos.x() > doc.visible_rect().width());
                        }
                        match stage {
                            8 => get::<gtk::Button>(&root, "panel-wrap").emit_clicked(),
                            9 => scroll.set_value(scroll.upper() - scroll.page_size()),
                            10 => {
                                let visible = doc.visible_rect();
                                assert!(
                                    visible.x() > 0
                                        && (visible.x()..visible.x() + visible.width())
                                            .contains(&pos.x())
                                );
                                get::<gtk::Button>(&root, "panel-wrap").emit_clicked();
                            }
                            _ => {
                                super::chat::check_git_review(&content);
                                println!("GTK diff wrap, selection and horizontal scroll passed");
                                let start = at("+fn changed");
                                let mut end = start;
                                end.forward_chars(3);
                                buf.select_range(&start, &end);
                                get::<gtk::Button>(&root, "panel-wrap").emit_clicked();
                            }
                        }
                    }
                    12..=14 => {
                        let doc = get::<gtk::TextView>(&root, "panel-content");
                        let buf = doc.buffer().expect("document");
                        let selected = || {
                            let (a, b) = buf.selection_bounds().expect("selection");
                            buf.text(&a, &b, true).expect("text")
                        };
                        match stage {
                            12 => {
                                doc.grab_focus();
                                shortcut(&root, gdk::keys::constants::f);
                                let query = get::<gtk::Entry>(&root, "panel-find");
                                assert!(query.is_focus());
                                query.set_text("the_line_end");
                            }
                            13 => {
                                assert_eq!(selected(), "THE_LINE_END");
                                let (a, _) = buf.selection_bounds().expect("match");
                                let x = doc.iter_location(&a).x();
                                let rect = doc.visible_rect();
                                if !(rect.x()..rect.x() + rect.width()).contains(&x) {
                                    return glib::ControlFlow::Continue;
                                }
                                assert!(get::<gtk::Entry>(&root, "panel-find").is_focus());
                                get::<gtk::Button>(&root, "panel-find-close").emit_clicked();
                            }
                            _ => {
                                assert_eq!(selected(), "+fn");
                                assert!(doc.is_focus());
                                assert!(find(&root, "panel-find").is_none());
                                println!("GTK diff find, selection, scrolling and focus passed");
                                get::<gtk::Button>(&root, "panel-wrap").emit_clicked();
                                get::<gtk::Button>(&root, "panel-open-editor").emit_clicked();
                                stage = 7;
                                return glib::ControlFlow::Continue;
                            }
                        }
                    }
                    6 | 7 => {
                        let git = stage == 7;
                        let message = get::<gtk::Label>(&root, "panel-editor-status").text();
                        if message == "Opening…" {
                            return glib::ControlFlow::Continue;
                        }
                        assert_eq!(
                            message,
                            if git {
                                "Opened in fixture Git"
                            } else {
                                "Opened in fixture turn"
                            }
                        );
                        println!("GTK editor intent passed, {message}");
                        stage = if git { 3 } else { 2 };
                        get::<gtk::Button>(&root, "panel-scope").emit_clicked();
                        let list = get::<gtk::TreeView>(&root, "panel-scopes");
                        assert_eq!(list.model().expect("scopes").iter_n_children(None), 2);
                        list.row_activated(
                            &gtk::TreePath::from_indicesv(&[i32::from(git)]),
                            &list.column(0).expect("scope column"),
                        );
                    }
                    _ => unreachable!(),
                }
                stage += 1;
                glib::ControlFlow::Continue
            }))
            .unwrap_or_else(|_| std::process::exit(1))
        });
    }

    pub fn terminal() {
        use gdk::keys::constants as k;
        let root = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| find(w, "draft").is_some())
            .expect("terminal test window");
        let draft = get::<gtk::TextView>(&root, "draft");
        draft.buffer().expect("draft buffer").set_text("keep 🍊");
        get::<gtk::Button>(&root, "terminal-toggle").emit_clicked();
        let screen = get::<gtk::TextView>(&root, "terminal");
        assert!(screen.is_focus());
        let key = |key: gdk::keys::Key| {
            for (kind, signal) in [
                (gdk::EventType::KeyPress, "key-press-event"),
                (gdk::EventType::KeyRelease, "key-release-event"),
            ] {
                let mut event = gdk::Event::new(kind)
                    .downcast::<gdk::EventKey>()
                    .expect("terminal key event");
                use glib::translate::ToGlibPtr;
                event.as_mut().window = root.window().expect("Peel window").to_glib_full();
                let keyboard = root
                    .display()
                    .default_seat()
                    .and_then(|seat| seat.keyboard());
                event.set_device(keyboard.as_ref());
                event.as_mut().keyval = *key;
                let event: &gdk::Event = &event;
                let consumed = root.emit_by_name::<bool>(signal, &[event]);
                if kind == gdk::EventType::KeyPress {
                    assert!(consumed, "unhandled key {key:?}");
                }
            }
        };
        key(k::x);
        key(k::_3);
        key(gdk::keys::Key::from_unicode('🍊'));
        key(k::Left);
        shortcut(&root, k::c);
        key(k::Return);
        assert_eq!(value(&screen), "x3🍊<left>^<c><enter>");
        get::<gtk::Button>(&root, "terminal-new").emit_clicked();
        key(k::y);
        assert_eq!(value(&screen), "y");
        get::<gtk::Button>(&root, "terminal-before").emit_clicked();
        assert_eq!(value(&screen), "x3🍊<left>^<c><enter>");
        get::<gtk::Button>(&root, "terminal-hide").emit_clicked();
        assert!(draft.is_focus());
        assert_eq!(value(&draft), "keep 🍊");
        get::<gtk::Button>(&root, "panel-toggle").emit_clicked();
        key(k::s);
        let docked = get::<gtk::TextView>(&root, "terminal");
        assert!(docked.is_focus());
        key(k::z);
        assert_eq!(value(&docked), "x3🍊<left>^<c><enter>z");
        let divider = get::<gtk::EventBox>(&root, "panel-resize");
        let layout = divider
            .parent()
            .expect("divider parent")
            .downcast::<gtk::Layout>()
            .expect("layout");
        let before = layout.child_x(&divider);
        let mut press = gdk::Event::new(gdk::EventType::ButtonPress)
            .downcast::<gdk::EventButton>()
            .expect("button press");
        press.as_mut().button = 1;
        press.as_mut().x_root = 700.;
        let mut motion = gdk::Event::new(gdk::EventType::MotionNotify)
            .downcast::<gdk::EventMotion>()
            .expect("pointer motion");
        motion.as_mut().state = gdk::ModifierType::BUTTON1_MASK.bits();
        motion.as_mut().x_root = 660.;
        let mut release = gdk::Event::new(gdk::EventType::ButtonRelease)
            .downcast::<gdk::EventButton>()
            .expect("button release");
        release.as_mut().button = 1;
        let events: [(&str, &gdk::Event); 3] = [
            ("button-press-event", &press),
            ("motion-notify-event", &motion),
            ("button-release-event", &release),
        ];
        for (signal, event) in events {
            assert!(divider.emit_by_name::<bool>(signal, &[event]));
        }
        assert_eq!(layout.child_x(&divider), before - 40);
        assert!(docked.is_focus());
        assert_eq!(value(&docked), "x3🍊<left>^<c><enter>z");
        println!("GTK divider signals and terminal focus passed");
        get::<gtk::Button>(&root, "panel-close").emit_clicked();
        assert!(draft.is_focus());
        assert_eq!(value(&draft), "keep 🍊");
        println!("GTK side terminal and focus passed");
        println!("GTK terminal keys, tabs and draft focus passed");
    }

    pub fn chat() {
        use glib::translate::ToGlibPtr;
        let root = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| find(w, "draft").is_some())
            .expect("Peel chat window");
        let editor = get::<gtk::TextView>(&root, "draft");
        editor.buffer().expect("editor").set_text("Hi 🍊");
        let mut event = gdk::Event::new(gdk::EventType::KeyPress)
            .downcast::<gdk::EventKey>()
            .expect("Return");
        let window =
            TextViewExt::window(&editor, gtk::TextWindowType::Text).expect("editor window");
        event.as_mut().window = window.to_glib_full();
        let keyboard = root
            .display()
            .default_seat()
            .and_then(|seat| seat.keyboard());
        event.set_device(keyboard.as_ref());
        event.as_mut().keyval = *gdk::keys::constants::Return;
        let event: &gdk::Event = &event;
        assert!(editor.emit_by_name::<bool>("key-press-event", &[event]));
        assert_eq!(value(&editor), "");
        assert!(value(&get(&root, "reply")).contains("Hi 🍊"));
        glib::idle_add_local_once(|| {
            if std::panic::catch_unwind(|| {
                let window = gtk::Window::list_toplevels()
                    .into_iter()
                    .find(|w| find(w, "reply").is_some())
                    .expect("Peel chat window");
                let text = value(&get(&window, "reply"));
                assert!(text.ends_with("local reply"), "{text}");
                let buffer = get::<gtk::TextView>(&window, "reply")
                    .buffer()
                    .expect("transcript buffer");
                let start = buffer.char_count() - 11;
                buffer.select_range(&buffer.iter_at_offset(start), &buffer.end_iter());
                get::<gtk::Button>(&window, "activity").emit_clicked();
                assert!(value(&get(&window, "reply")).contains("expanded 🍊"));
                let (left, right) = buffer
                    .selection_bounds()
                    .expect("selected answer survives tool expansion");
                assert_eq!(
                    buffer
                        .text(&left, &right, true)
                        .expect("selected text")
                        .as_str(),
                    "local reply"
                );
                let click = |key| get::<gtk::Button>(&window, key).emit_clicked();
                get::<gtk::TextView>(&window, "draft")
                    .buffer()
                    .expect("composer")
                    .set_text("parent draft");
                click("toggle");
                assert!(find(&window, "detail-new-side-chat").is_some());
                assert!(find(&window, "reply").is_some());
                assert_eq!(value(&get(&window, "draft")), "parent draft");
                click("details-toggle");
                assert!(find(&window, "detail-new-side-chat").is_none());
                click("toggle");
                click("toggle");
                assert!(find(&window, "detail-new-side-chat").is_none());
                click("details-toggle");
                click("toggle");
                assert!(find(&window, "detail-new-side-chat").is_none());
                assert_eq!(value(&get(&window, "draft")), "parent draft");
                println!(
                    "GTK inline details and draft passed on {}",
                    window.display().type_().name()
                );
                click("details-toggle");
                click("detail-new-side-chat");
                assert_eq!(value(&get(&window, "draft")), "");
                click("details-toggle");
                click("detail-parent");
                assert_eq!(value(&get(&window, "draft")), "parent draft");
                assert!(value(&get(&window, "reply")).contains("local reply"));
                println!(
                    "GTK side chat and parent draft passed on {}",
                    window.display().type_().name()
                );
                println!("GTK chat passed on {}", window.display().type_().name());
            })
            .is_err()
            {
                std::process::exit(1);
            }
            gtk::main_quit();
        });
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
}
