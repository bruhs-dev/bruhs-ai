use super::mac::{control, save_window, schedule_driver, test_window};
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_foundation::{NSPoint, NSRange, NSString};
use std::path::PathBuf;

pub fn run(folder: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    schedule_driver(true, move || {
        if std::panic::catch_unwind(|| {
            check(&folder);
        })
        .is_err()
        {
            std::process::exit(1);
        }
        std::process::exit(0);
    });
    peel::run("Peel checks", 1280, 640, bruhs_peel::sidebar())
}

pub(super) fn track(scroll: &NSScrollView, key: &str) -> Retained<NSView> {
    scroll
        .subviews()
        .to_vec()
        .into_iter()
        .find(|v| {
            NSAccessibility::accessibilityIdentifier(&**v).is_some_and(|id| id.to_string() == key)
        })
        .expect("scrollbar track")
}

fn wheel_down(view: &NSView) {
    use objc2_core_graphics::{CGEvent, CGScrollEventUnit};
    let cg = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, -96, 0, 0)
        .expect("wheel input");
    let event = NSEvent::eventWithCGEvent(&cg).expect("local wheel event");
    view.scrollWheel(&event);
}

fn check(folder: &std::path::Path) {
    let window = test_window();
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("sidebar");
    let scroll = table.enclosingScrollView().expect("sidebar scroll view");
    window.displayIfNeeded();
    super::scroll::check_shelves(&table);
    table.scrollPoint(NSPoint::new(0., 0.));
    save_window(&window, &folder.join("top.png"));
    assert!(
        !scroll.hasVerticalScroller(),
        "sidebar still uses the system scroller"
    );
    let bar = track(&scroll, "peel-scroll-y");
    assert!(!bar.isHidden());
    assert_eq!(bar.frame().size.width, 16.);
    let selected = table.selectedRow();
    let pointer = |kind| {
        let point = bar.convertPoint_toView(NSPoint::new(8., 12.), None);
        // SAFETY: These local tracking events carry no user data or graphics context.
        unsafe {
            NSEvent::enterExitEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_trackingNumber_userData(
                kind, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 1, 0, std::ptr::null_mut(),
            ).expect("track crossing")
        }
    };
    bar.mouseEntered(&pointer(NSEventType::MouseEntered));
    save_window(&window, &folder.join("hover.png"));
    bar.mouseExited(&pointer(NSEventType::MouseExited));
    assert_eq!(table.visibleRect().origin.y, 0.);
    wheel_down(&bar);
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSRunLoop};
    let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
    while table.visibleRect().origin.y <= 0. && std::time::Instant::now() < until {
        // SAFETY: AppKit keeps the default run loop mode alive for the process.
        let mode = unsafe { NSDefaultRunLoopMode };
        NSRunLoop::currentRunLoop()
            .runMode_beforeDate(mode, &NSDate::dateWithTimeIntervalSinceNow(0.02));
    }
    window.displayIfNeeded();
    assert!(
        table.visibleRect().origin.y > 0.,
        "wheel input lost over track"
    );
    table.scrollPoint(NSPoint::new(0., 0.));
    let height = bar.bounds().size.height;
    let event = |kind, y| {
        let point = bar.convertPoint_toView(NSPoint::new(8., y), None);
        let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("scrollbar pointer");
        if std::env::var_os("PEEL_CAPTURE_BACKGROUND").is_none() {
            window.sendEvent(&e);
            return;
        }
        if kind == NSEventType::LeftMouseDown {
            let content = window.contentView().expect("window content");
            let hit = content.hitTest(point).expect("pointer target");
            assert_eq!(hit, bar);
            bar.mouseDown(&e);
        } else if kind == NSEventType::LeftMouseDragged {
            bar.mouseDragged(&e);
        } else {
            bar.mouseUp(&e);
        }
    };
    event(NSEventType::LeftMouseDown, 12.);
    event(NSEventType::LeftMouseDragged, height * 0.5);
    assert!(table.visibleRect().origin.y > table.bounds().size.height * 0.35);
    save_window(&window, &folder.join("drag.png"));
    event(NSEventType::LeftMouseDragged, height - 1.);
    event(NSEventType::LeftMouseUp, height - 1.);
    let visible = table.visibleRect();
    assert!((visible.origin.y + visible.size.height - table.bounds().size.height).abs() <= 1.);
    assert_eq!(table.selectedRow(), selected);
    save_window(&window, &folder.join("end.png"));
    event(NSEventType::LeftMouseDown, height * 0.5);
    event(NSEventType::LeftMouseUp, height * 0.5);
    let visible = table.visibleRect();
    assert!((visible.origin.y * 2. + visible.size.height - table.bounds().size.height).abs() <= 2.);
    let field = control(&window, "filter")
        .downcast::<NSTextField>()
        .expect("filter");
    super::native::search(&field, "Saved thread 511:");
    window.displayIfNeeded();
    assert_eq!(table.numberOfRows(), 1);
    assert!(bar.isHidden(), "a list that fits retained a scrollbar");
    super::native::search(&field, "");
    window.displayIfNeeded();
    assert!(!bar.isHidden());
    println!("AppKit sidebar overflow, wheel, drag, selection, track click and filter passed");

    let editor = super::mac::draft(&window);
    let scroll = editor.enclosingScrollView().expect("draft scroll view");
    let indicator = track(&scroll, "peel-scroll-y");
    assert!(indicator.isHidden());
    assert!(window.makeFirstResponder(Some(&editor)));
    // SAFETY: The range is at the beginning of this synthetic editor.
    unsafe {
        editor.insertText_replacementRange(
            &NSString::from_str(&"Line of input\n".repeat(80)),
            NSRange::new(0, 0),
        );
    }
    window.displayIfNeeded();
    assert!(
        !indicator.isHidden(),
        "overflowing composer lost its scroll thumb"
    );
    let selection = NSTextInputClient::selectedRange(&*editor);
    assert!(indicator.accessibilityPerformDecrement());
    assert_eq!(NSTextInputClient::selectedRange(&*editor), selection);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    save_window(&window, &folder.join("editor.png"));
    println!("AppKit composer scroll, focus and selection passed");
}
