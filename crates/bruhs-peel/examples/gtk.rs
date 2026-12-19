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
#[path = "gtk/linux"]
mod linux {
    mod checks;
    mod turn_diff;

    pub use checks::check;
    pub use turn_diff::turn_diff;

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
}
