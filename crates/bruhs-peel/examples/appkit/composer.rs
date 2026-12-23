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

pub(super) fn check_button_hover(window: &NSWindow, key: &str) {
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
        "missing hover on {key}"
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
    editor.updateDragTypeRegistration();
    assert_eq!(
        editor.registeredDraggedTypes().count(),
        0,
        "AppKit must not reclaim drops when the draft becomes editable"
    );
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

fn check_growth(window: &NSWindow, directory: &std::path::Path) {
    use objc2_foundation::{NSRange, NSSize, NSString};
    let editor = draft(window);
    assert!(window.makeFirstResponder(Some(&editor)));
    let viewport = editor.enclosingScrollView().expect("draft viewport");
    let height = || viewport.frame().size.height;
    let initial = height();
    let replace = |value: &str| {
        // SAFETY: The replacement covers exactly this synthetic draft's current UTF-16 range.
        unsafe {
            editor.insertText_replacementRange(
                &NSString::from_str(value),
                NSRange::new(0, editor.string().length()),
            );
        }
        assert_eq!(editor.string().to_string(), value);
        assert!(window.firstResponder().as_deref() == Some(&*editor));
    };
    replace(&"x".repeat(162));
    assert_eq!(height(), initial);
    replace(&"x".repeat(163));
    assert_eq!(
        height(),
        initial + 20.,
        "third soft row must fit the prompt"
    );
    assert_eq!(
        editor.textContainerOrigin().y + 1.,
        f64::from(bruhs_ui::tokens::CHAT_COMPOSER_INPUT_INSET)
    );
    for (text, growth) in [
        ("好".repeat(140), 20.),
        ("e\u{301}".repeat(100), 0.),
        ("👩‍💻".repeat(100), 20.),
        ("好\n\n".to_owned(), 20.),
    ] {
        replace(&text);
        assert_eq!(height(), initial + growth, "native draft line count");
    }
    replace("first\nsecond");
    assert_eq!(height(), initial, "two lines fit at rest");
    let fits = || {
        let content = editor.bounds().size.height;
        assert!(
            content <= height() + 0.5,
            "a fitting draft scrolls: {content} in {}",
            height()
        );
    };
    fits();
    replace(&format!("**{}**\nlast", "x".repeat(79)));
    save_view(&viewport, &directory.join("hidden.png"));
    assert_eq!(height(), initial, "hidden delimiters added a blank row");
    fits();
    editor.setSelectedRange(NSRange::new(3, 0));
    save_view(&viewport, &directory.join("revealed.png"));
    assert_eq!(height(), initial + 20., "revealed markers need another row");
    fits();
    let inside = NSRange::new(2, 5);
    editor.setSelectedRange(inside);
    window.setContentSize(NSSize::new(740., 900.));
    window.setContentSize(NSSize::new(1280., 900.));
    assert_eq!(editor.selectedRange(), inside);
    assert_eq!(
        height(),
        initial + 20.,
        "resize lost the revealed selection"
    );
    editor.setSelectedRange(NSRange::new(editor.string().length(), 0));
    assert_eq!(height(), initial, "hidden markers should release their row");
    fits();
    replace(&format!("- [ ] {}\nlast", "x".repeat(76)));
    save_view(&viewport, &directory.join("task.png"));
    assert_eq!(height(), initial, "task source added a blank row");
    fits();
    replace(&format!("9. {}\n10. next", "x".repeat(78)));
    save_view(&viewport, &directory.join("ordered.png"));
    assert_eq!(
        height(),
        initial + 20.,
        "ordered list gutter clipped the last row"
    );
    fits();
    replace("first\nsecond\nthird");
    assert_eq!(height(), initial + 20.);
    fits();
    let text = format!("🍊 {}", "word ".repeat(70));
    replace(&text);
    let wrapped = height();
    assert!(wrapped >= initial + 60., "wrapping must raise the composer");
    let selection = NSRange::new(0, 2);
    editor.setSelectedRange(selection);
    window.setContentSize(NSSize::new(740., 900.));
    assert!(height() > wrapped);
    window.setContentSize(NSSize::new(1280., 900.));
    assert_eq!(height(), wrapped);
    assert_eq!(editor.selectedRange(), selection);
    assert_eq!(editor.string().to_string(), text);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    replace(&"line\n".repeat(32));
    assert_eq!(height(), initial + 160.);
    assert!(editor.bounds().size.height > height());
    replace("");
    assert_eq!(height(), initial);
    println!("AppKit composer grows through ten rows and retains focus and selection on resize");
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
            check_growth(&test_window(), &directory);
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

pub(super) fn composer_edge(window: &NSWindow) -> impl Fn(&NSWindow) -> Vec<[u8; 3]> {
    let (left, top, right, _) = area(window).inner;
    let bounds = Area {
        outer: (left, top - 35, right, top),
        inner: (0, 0, 0, 0),
    };
    move |window| pixels(window, bounds)
}

pub(super) fn check_covered_edge(focused: &[[u8; 3]], covered: &[[u8; 3]]) {
    assert!(
        changed(focused, covered) > 100,
        "project menu retained the composer's focus ring"
    );
}

pub(super) fn button_sample(window: &NSWindow, key: &str) -> [u8; 3] {
    let button = super::mac::control(window, key);
    let (left, top, right, bottom) = pixel_bounds(window, &button);
    let x = left + (right - left) * 3 / 4;
    let y = top + (bottom - top) / 2;
    pixels(
        window,
        Area {
            outer: (x, y, x + 1, y + 1),
            inner: (0, 0, 0, 0),
        },
    )[0]
}
