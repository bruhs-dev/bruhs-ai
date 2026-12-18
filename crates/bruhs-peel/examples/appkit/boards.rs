use super::mac::{control, enter, find_control, press, schedule_driver, send_key, test_window};
use crate::board_fixture::Store;
use bruhs_models::whiteboard::{Rect, ShapeKind};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSButton, NSEvent, NSEventModifierFlags as Mod, NSEventType, NSTextField, NSWindow,
};
use objc2_foundation::NSPoint;
use std::time::{Duration, Instant};
fn focused(window: &NSWindow) {
    assert!(
        window.firstResponder().as_deref() == Some(&*control(window, "board-surface")),
        "canvas focus"
    );
}

fn draw(window: &NSWindow) {
    focused(window);
    press(window, "board-rectangle");
    let canvas = control(window, "board-surface");
    let event = |kind, x, y| {
        let point = canvas.convertPoint_toView(NSPoint::new(x, y), None);
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, Mod::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("local whiteboard pointer")
    };
    canvas.mouseDown(&event(NSEventType::LeftMouseDown, 80., 64.));
    canvas.mouseDragged(&event(NSEventType::LeftMouseDragged, 208., 144.));
    canvas.mouseUp(&event(NSEventType::LeftMouseUp, 208., 144.));
    focused(window);
}

fn verify_renderer(window: &NSWindow) {
    if std::env::var_os("PEEL_RENDERER").as_deref() == Some("hybrid".as_ref()) {
        use objc2::{runtime::NSObjectProtocol, ClassType};
        use objc2_quartz_core::CAMetalLayer;
        let canvas = control(window, "board-surface");
        window.displayIfNeeded();
        let layer = canvas.layer().expect("layer-backed canvas");
        // SAFETY: The mounted view owns these CALayer children. Inspect them synchronously on the main thread.
        let children = unsafe { layer.sublayers() }.expect("canvas layers");
        assert!(children
            .iter()
            .any(|layer| layer.isKindOfClass(CAMetalLayer::class()) && !layer.isHidden()));
        println!("Metal board attached");
    }
}

fn cancel_rename(window: &NSWindow) {
    press(window, "board-tools");
    let search = control(window, "board-command-search")
        .downcast::<NSTextField>()
        .expect("board field");
    assert!(search.currentEditor().is_some());
    super::native::search(&search, "Rename board");
    enter(window);
    let title = control(window, "board-dialog-field")
        .downcast::<NSTextField>()
        .expect("board field");
    assert!(title.currentEditor().is_some());
    assert_eq!(title.stringValue().to_string(), "Untitled board");
    super::native::search(&title, "Discard this");
    send_key(window, "\u{1b}", 53, Mod::empty());
    focused(window);
    let heading = control(window, "board-title")
        .downcast::<NSTextField>()
        .expect("board field");
    assert_eq!(heading.stringValue().to_string(), "Untitled board");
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

impl Store {
    fn advance(&self, step: Step) -> Option<Step> {
        let window = test_window();
        match step {
            Step::Apps => {
                press(&window, "apps");
                send_key(&window, "\u{f700}", 126, Mod::Function);
                enter(&window);
                Some(Step::Catalog)
            }
            Step::Catalog => {
                if find_control(&window, "board-new").is_some_and(|button| {
                    button
                        .downcast::<NSButton>()
                        .expect("board button")
                        .isEnabled()
                }) {
                    press(&window, "board-new");
                    Some(Step::Canvas)
                } else {
                    Some(step)
                }
            }
            Step::Canvas => {
                if find_control(&window, "board-surface").is_none() {
                    return Some(step);
                }
                draw(&window);
                Some(Step::Drawn)
            }
            Step::Drawn | Step::Nudged | Step::Undone | Step::Cancelled => {
                let (revision, x) = match step {
                    Step::Drawn => (1, 80.),
                    Step::Nudged => (2, 81.),
                    _ => (3, 80.),
                };
                let saved = self
                    .saved
                    .lock()
                    .expect("board fixture lock")
                    .clone()
                    .expect("saved board");
                if saved.revision < revision
                    || !control(&window, "board-back")
                        .downcast::<NSButton>()
                        .expect("board button")
                        .isEnabled()
                {
                    return Some(step);
                }
                verify_renderer(&window);
                assert_eq!(saved.revision, revision);
                assert_eq!(saved.title, "Untitled board");
                assert_eq!(saved.shapes.len(), 1);
                let shape = saved.shapes.values().next().expect("saved rectangle");
                assert!(matches!(shape.kind, ShapeKind::Rectangle));
                assert_eq!(shape.rect, Rect::new(x, 64., 128., 80.));
                focused(&window);
                match step {
                    Step::Drawn => {
                        send_key(&window, "\u{f703}", 124, Mod::Function);
                        Some(Step::Nudged)
                    }
                    Step::Nudged => {
                        send_key(&window, "z", 6, Mod::Command);
                        Some(Step::Undone)
                    }
                    Step::Undone => {
                        cancel_rename(&window);
                        Some(Step::Cancelled)
                    }
                    Step::Cancelled => None,
                    _ => unreachable!(),
                }
            }
        }
    }
}

fn drive(root: bruhs_os::temp::TempDir, store: Store, step: Step, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(
            Instant::now() < deadline,
            "Whiteboard probe stalled at {step:?}"
        );
        store.advance(step)
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(40)).expect("probe interval");
        DispatchQueue::main()
            .after(delay, move || drive(root, store, next, deadline))
            .expect("whiteboard probe");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit whiteboards passed");
        std::process::exit(0);
    }
    std::process::exit(1);
}

pub(super) fn run() -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let (store, model) = crate::board_fixture::fixture(root.path())?;
    schedule_driver(true, move || {
        drive(
            root,
            store,
            Step::Apps,
            Instant::now() + Duration::from_secs(8),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
