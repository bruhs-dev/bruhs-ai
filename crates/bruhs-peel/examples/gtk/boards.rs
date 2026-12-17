use super::{
    board_fixture,
    linux::{find, get},
};
use bruhs_models::whiteboard::{Color, Rect, ShapeKind};
use gtk::{
    cairo,
    gdk::{self, keys::constants as key, ModifierType as Mod},
    glib::{self, translate::ToGlibPtr},
    prelude::*,
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

fn press(widget: &gtk::Widget, value: gdk::keys::Key, code: u16, flags: Mod) {
    let keyboard = widget
        .display()
        .default_seat()
        .and_then(|seat| seat.keyboard());
    for (kind, signal) in [
        (gdk::EventType::KeyPress, "key-press-event"),
        (gdk::EventType::KeyRelease, "key-release-event"),
    ] {
        let mut event = gdk::Event::new(kind)
            .downcast::<gdk::EventKey>()
            .expect("board key");
        event.as_mut().window = widget.window().expect("board window").to_glib_full();
        event.set_device(keyboard.as_ref());
        event.as_mut().keyval = *value;
        event.as_mut().hardware_keycode = code;
        event.as_mut().state = flags.bits();
        let event: &gdk::Event = &event;
        let handled = widget.emit_by_name::<bool>(signal, &[event]);
        assert!(
            kind == gdk::EventType::KeyRelease || handled,
            "unhandled board key {value:?}"
        );
    }
}

fn launch(root: &gtk::Widget) {
    let backend = root.display().type_().name();
    if let Ok(expected) = std::env::var("GDK_BACKEND") {
        assert!(
            backend.to_lowercase().contains(&expected),
            "{backend} did not match {expected}"
        );
    }
    get::<gtk::Button>(root, "apps").emit_clicked();
    let apps = get::<gtk::TreeView>(root, "apps-list");
    press(apps.upcast_ref(), key::Up, 111, Mod::empty());
    let path = gtk::TreePath::from_indicesv(&[4]);
    assert!(
        apps.selection().path_is_selected(&path),
        "Whiteboard not selected"
    );
    apps.row_activated(&path, &apps.column(0).expect("Apps column"));
}

fn draw(root: &gtk::Widget, area: &gtk::DrawingArea) {
    assert!(area.is_focus());
    get::<gtk::Button>(root, "board-rectangle").emit_clicked();
    let window = area.window().expect("canvas window");
    let pointer = area
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer());
    let button = |kind, x, y| {
        let mut event = gdk::Event::new(kind)
            .downcast::<gdk::EventButton>()
            .expect("board button");
        event.as_mut().window = window.to_glib_full();
        event.set_device(pointer.as_ref());
        event.as_mut().button = 1;
        event.as_mut().x = x;
        event.as_mut().y = y;
        event
    };
    let down = button(gdk::EventType::ButtonPress, 80., 64.);
    let mut motion = gdk::Event::new(gdk::EventType::MotionNotify)
        .downcast::<gdk::EventMotion>()
        .expect("board motion");
    motion.as_mut().window = window.to_glib_full();
    motion.set_device(pointer.as_ref());
    motion.as_mut().state = Mod::BUTTON1_MASK.bits();
    motion.as_mut().x = 208.;
    motion.as_mut().y = 144.;
    let up = button(gdk::EventType::ButtonRelease, 208., 144.);
    let events: [(&str, &gdk::Event); 3] = [
        ("button-press-event", &down),
        ("motion-notify-event", &motion),
        ("button-release-event", &up),
    ];
    for (signal, event) in events {
        assert!(
            area.emit_by_name::<bool>(signal, &[event]),
            "unhandled {signal}"
        );
    }
    assert!(area.is_focus());
}

fn check_paint(area: &gtk::DrawingArea, background: Color, fill: Color, nudged: bool) {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, 240, 170).expect("board surface");
    area.draw(&cairo::Context::new(&surface).expect("board context"));
    let stride = usize::try_from(surface.stride()).expect("positive stride");
    let pixels = surface.data().expect("board pixels");
    let matches = |x: usize, y: usize, color: Color| {
        let at = y * stride + x * 4;
        let pixel = u32::from_ne_bytes(pixels[at..at + 4].try_into().expect("ARGB pixel"));
        pixel
            .to_be_bytes()
            .into_iter()
            .zip([color.a, color.r, color.g, color.b])
            .all(|(a, b)| a.abs_diff(b) <= 2)
    };
    assert!(matches(20, 20, background), "missing canvas background");
    assert!(matches(144, 104, fill), "missing rectangle fill");
    assert_eq!(matches(79, 104, background), nudged, "stale left edge");
}

fn cancel_rename(root: &gtk::Widget) {
    get::<gtk::Button>(root, "board-tools").emit_clicked();
    let search = get::<gtk::Entry>(root, "board-command-search");
    assert!(search.is_focus());
    search.set_text("Rename board");
    search.emit_activate();
    let title = get::<gtk::Entry>(root, "board-dialog-field");
    assert!(title.is_focus());
    assert_eq!(title.text(), "Untitled board");
    title.set_text("Discard me");
    press(root, key::Escape, 9, Mod::empty());
    assert!(get::<gtk::DrawingArea>(root, "board-surface").is_focus());
    assert_eq!(
        get::<gtk::Label>(root, "board-title").text(),
        "Untitled board"
    );
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Apps,
    Catalog,
    Canvas,
    Drawn,
    Nudged,
    Undone,
    Cancelled,
}

fn advance(root: &gtk::Widget, store: &board_fixture::Store, step: Step) -> Option<Step> {
    match step {
        Step::Apps => {
            launch(root);
            Some(Step::Catalog)
        }
        Step::Catalog => {
            let new = get::<gtk::Button>(root, "board-new");
            if !new.is_sensitive() {
                return Some(step);
            }
            new.emit_clicked();
            Some(Step::Canvas)
        }
        Step::Canvas => {
            let Some(area) = find(root, "board-surface") else {
                return Some(step);
            };
            if !area.is_mapped() || area.allocated_width() < 240 || area.allocated_height() < 170 {
                return Some(step);
            }
            draw(
                root,
                &area.downcast::<gtk::DrawingArea>().expect("native canvas"),
            );
            Some(Step::Drawn)
        }
        Step::Drawn | Step::Nudged | Step::Undone | Step::Cancelled => {
            let (revision, x) = match step {
                Step::Drawn => (1, 80.),
                Step::Nudged => (2, 81.),
                _ => (3, 80.),
            };
            let saved = store
                .saved
                .lock()
                .expect("board log")
                .clone()
                .expect("created board");
            if saved.revision < revision || !get::<gtk::Button>(root, "board-back").is_sensitive() {
                return Some(step);
            }
            assert_eq!(saved.revision, revision);
            assert_eq!(saved.title, "Untitled board");
            assert_eq!(saved.shapes.len(), 1);
            let shape = saved.shapes.values().next().expect("saved rectangle");
            assert!(matches!(shape.kind, ShapeKind::Rectangle));
            assert_eq!(shape.rect, Rect::new(x, 64., 128., 80.));
            let area = get::<gtk::DrawingArea>(root, "board-surface");
            assert!(area.is_focus());
            check_paint(
                &area,
                saved.background,
                shape.style.fill.expect("rectangle fill"),
                matches!(step, Step::Nudged),
            );
            match step {
                Step::Drawn => {
                    press(root, key::Right, 114, Mod::empty());
                    Some(Step::Nudged)
                }
                Step::Nudged => {
                    press(root, key::z, 52, Mod::CONTROL_MASK);
                    Some(Step::Undone)
                }
                Step::Undone => {
                    cancel_rename(root);
                    Some(Step::Cancelled)
                }
                Step::Cancelled => None,
                _ => unreachable!(),
            }
        }
    }
}

pub(super) fn run() -> std::io::Result<()> {
    let project = bruhs_os::temp::tempdir()?;
    let (store, model) = board_fixture::fixture(project.path())?;
    let success = Rc::new(Cell::new(false));
    let done = success.clone();
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut step = Step::Apps;
    let mut window = None;
    glib::timeout_add_local(Duration::from_millis(100), move || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(Instant::now() < deadline, "GTK board stalled at {step:?}");
            let root = window.get_or_insert_with(|| {
                gtk::Window::list_toplevels()
                    .into_iter()
                    .find(|w| find(w, "draft").is_some())
                    .expect("board fixture window")
            });
            if let Some(next) = advance(root, &store, step) {
                step = next;
                glib::ControlFlow::Continue
            } else {
                done.set(true);
                gtk::main_quit();
                glib::ControlFlow::Break
            }
        }))
        .unwrap_or_else(|_| std::process::exit(1))
    });
    peel::run("Peel boards", 1280, 820, model)?;
    assert!(success.get(), "GTK board closed before verification");
    println!("GTK whiteboards passed");
    Ok(())
}
