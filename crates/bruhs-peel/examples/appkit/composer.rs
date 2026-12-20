use super::mac::{draft, save_view, schedule_driver, test_window};
use bruhs_models::num::ToIntSaturating;
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSTextInputClient, NSWindow};
use objc2_foundation::NSPoint;
use std::path::PathBuf;

fn later(run: impl FnOnce() + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(120)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
                std::process::exit(1);
            }
        })
        .expect("schedule composer step");
}

#[derive(Clone, Copy)]
struct Area {
    outer: (isize, isize, isize, isize),
    inner: (isize, isize, isize, isize),
}

fn pixel_bounds(window: &NSWindow, view: &objc2_app_kit::NSView) -> (isize, isize, isize, isize) {
    let content = window.contentView().expect("content view");
    let frame = view.convertRect_toView(view.bounds(), Some(&content));
    let scale = window.backingScaleFactor();
    let px = |value: f64| isize::try_from((value * scale).round().to_i64_saturating()).unwrap_or(0);
    let top = content.bounds().size.height - frame.origin.y - frame.size.height;
    (
        px(frame.origin.x),
        px(top),
        px(frame.origin.x + frame.size.width),
        px(top + frame.size.height),
    )
}

fn area(window: &NSWindow) -> Area {
    let editor = draft(window);
    let scroll = editor.enclosingScrollView().expect("draft scroll view");
    let inner = pixel_bounds(window, &scroll);
    Area {
        outer: (inner.0 - 40, inner.1 - 80, inner.2 + 40, inner.3 + 80),
        inner,
    }
}

fn pixels(window: &NSWindow, area: Area) -> Vec<[u8; 3]> {
    let view = window.contentView().expect("content view");
    view.layoutSubtreeIfNeeded();
    view.displayIfNeeded();
    let rep = view
        .bitmapImageRepForCachingDisplayInRect(view.bounds())
        .expect("bitmap");
    view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &rep);
    let (left, top, right, bottom) = area.outer;
    let mut out = Vec::new();
    for y in top.max(0)..bottom.min(rep.pixelsHigh()) {
        for x in left.max(0)..right.min(rep.pixelsWide()) {
            let (l, t, r, b) = area.inner;
            if x >= l && x < r && y >= t && y < b {
                continue;
            }
            let color = rep.colorAtX_y(x, y).expect("pixel");
            out.push(
                [
                    color.redComponent(),
                    color.greenComponent(),
                    color.blueComponent(),
                ]
                .map(|channel| (channel * 255.).round().to_u8_saturating()),
            );
        }
    }
    out
}

fn changed(before: &[[u8; 3]], after: &[[u8; 3]]) -> usize {
    before.iter().zip(after).filter(|(a, b)| a != b).count()
}

fn point_at(window: &NSWindow, key: &str) {
    let view = super::mac::control(window, key);
    let size = view.bounds().size;
    let point = view.convertPoint_toView(NSPoint::new(size.width / 2., size.height / 2.), None);
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::MouseMoved, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 0, 0, 0.,
    ).expect("hover");
    let content = window.contentView().expect("composer window content");
    // SAFETY: The content view receives a mouse move for its own window on the main thread.
    unsafe {
        let _: () = objc2::msg_send![&content, mouseMoved: &*event];
    }
}

pub(super) fn check_header_hover(window: &NSWindow, key: &str) {
    let button = super::mac::control(window, key);
    let area = Area {
        outer: pixel_bounds(window, &button),
        inner: (0, 0, 0, 0),
    };
    point_at(window, "draft");
    let before = pixels(window, area);
    point_at(window, key);
    let hovered = pixels(window, area);
    assert!(
        changed(&before, &hovered) > before.len() / 3,
        "missing header hover on {key}"
    );
    point_at(window, "draft");
    assert_eq!(
        changed(&before, &pixels(window, area)),
        0,
        "stale {key} hover"
    );
}

fn rest(directory: PathBuf) {
    let window = test_window();
    let editor = draft(&window);
    assert_eq!(
        editor.registeredDraggedTypes().count(),
        0,
        "the draft leaves file drops to the composer"
    );
    let content = window.contentView().expect("content view");
    assert!(
        content
            .registeredDraggedTypes()
            .iter()
            .any(|kind| kind.to_string() == "public.file-url"),
        "the window accepts dropped files"
    );
    editor.setEditable(false);
    editor.setEditable(true);
    assert!(window.makeFirstResponder(None));
    later(move || {
        let window = test_window();
        let content = window.contentView().expect("content view");
        point_at(&window, "draft");
        save_view(&content, &directory.join("composer-rest.png"));
        let area = area(&window);
        let before = pixels(&window, area);
        point_at(&window, "attach");
        assert!(
            changed(&before, &pixels(&window, area)) > 180,
            "attach hover"
        );
        save_view(&content, &directory.join("composer-hover.png"));
        point_at(&window, "draft");
        assert!(
            changed(&before, &pixels(&window, area)) < 40,
            "hover clears"
        );
        assert!(window.makeFirstResponder(Some(&draft(&window))));
        later(move || focused(directory, area, before));
    });
}

fn focused(directory: PathBuf, area: Area, before: Vec<[u8; 3]>) {
    let window = test_window();
    let content = window.contentView().expect("content view");
    save_view(&content, &directory.join("composer-focus.png"));
    let ring = changed(&before, &pixels(&window, area));
    assert!(ring > 400, "focus rings the composer ({ring} pixels)");
    assert!(window.makeFirstResponder(None));
    later(move || {
        let left = changed(&before, &pixels(&test_window(), area));
        assert!(left < 40, "losing focus clears the ring ({left} pixels)");
        let editor = draft(&test_window());
        let end = editor.string().length();
        // SAFETY: The range is the empty end of this plain-text draft, on the main thread.
        unsafe {
            editor.insertText_replacementRange(
                &objc2_foundation::NSString::from_str("a"),
                objc2_foundation::NSRange::new(end, 0),
            );
        }
        later(move || {
            assert_eq!(
                draft(&test_window()).registeredDraggedTypes().count(),
                0,
                "the draft gives file drops back after AppKit registers them again"
            );
            println!("AppKit composer focus and drops passed: {ring} ring pixels");
            std::process::exit(0);
        });
    });
}

/// Capture the composer at rest and focused in `directory`, and check that
/// the window, not the draft, takes dropped files.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
    let model = desktop_with_files(
        None,
        None,
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false)),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || later(move || rest(directory)));
    peel::run("Peel checks", 1280, 900, model)
}
