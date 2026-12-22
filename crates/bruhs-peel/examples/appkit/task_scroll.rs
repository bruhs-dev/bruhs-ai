use super::mac::{control, enter, press, schedule_driver, send_key};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSScrollView, NSTextField, NSTextInputClient,
    NSTextView, NSView, NSWindow,
};
use objc2_foundation::{NSRange, NSRect, NSSize, NSString};

const SCROLL: &str = "task-detail-scroll";

fn area(window: &NSWindow) -> (Retained<NSScrollView>, Retained<NSView>) {
    let area = control(window, SCROLL)
        .downcast::<NSScrollView>()
        .expect("task panel scroll area");
    let page = area.documentView().expect("task panel page");
    (area, page)
}

fn in_page(view: &NSView, page: &NSView) -> NSRect {
    view.convertRect_toView(view.bounds(), Some(page))
}

fn shown(rect: NSRect, page: &NSView) -> bool {
    let visible = page.visibleRect();
    rect.origin.y >= visible.origin.y - 0.5
        && rect.origin.y + rect.size.height <= visible.origin.y + visible.size.height + 0.5
}

fn focused_in(window: &NSWindow, page: &NSView) -> Option<Retained<NSView>> {
    let mut view = window.firstResponder()?.downcast::<NSView>().ok()?;
    // SAFETY: Views are read on the main thread and objc2 retains each superview.
    while let Some(parent) = unsafe { view.superview() } {
        if &*parent == page {
            return Some(view);
        }
        view = parent;
    }
    None
}

pub(super) fn check(window: &NSWindow, folder: Option<&std::path::Path>, tab: bool) {
    let save = |name: &str| {
        if let Some(dir) = folder {
            super::mac::save_window(window, &dir.join(name));
        }
    };
    let (scroll, page) = area(window);
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*scroll).map(|label| label.to_string()),
        Some("Task details".to_owned())
    );
    let content = window.contentView().expect("content view");
    let order: Vec<String> = NSAccessibility::accessibilityChildren(&*content)
        .expect("content children")
        .to_vec()
        .into_iter()
        .filter_map(|child| {
            let view = child.downcast::<NSView>().ok()?;
            NSAccessibility::accessibilityIdentifier(&*view).map(|id| id.to_string())
        })
        .collect();
    let at = |key: &str| order.iter().position(|id| id == key);
    assert!(
        at("task-list") < at(SCROLL) && at(SCROLL).is_some(),
        "VoiceOver reaches the task list before its detail panel: {order:?}"
    );
    let tall = scroll.frame().size.height;
    assert_eq!(
        page.frame().size.height,
        tall,
        "a tall window fits the whole panel"
    );
    window.setContentSize(NSSize::new(1280., 560.));
    let (scroll, page) = area(window);
    let natural = page.frame().size.height;
    assert!(natural <= tall, "the panel keeps its natural height");
    assert!(
        scroll.frame().size.height < natural - 100.,
        "short windows scroll the panel"
    );
    let track = scroll
        .subviews()
        .to_vec()
        .into_iter()
        .find(|v| {
            objc2_app_kit::NSAccessibility::accessibilityIdentifier(&**v)
                .is_some_and(|id| id.to_string() == "peel-scroll-y")
        })
        .expect("task panel scrollbar");
    assert!(
        !track.isHidden(),
        "an overflowing panel shows its scrollbar"
    );
    save("task-panel-short.png");
    let title = control(window, "task-detail-title");
    let frame = in_page(&title, &page);
    let resized = page.visibleRect().origin.y;
    assert!(window.makeFirstResponder(Some(&title)));
    let revealed = page.visibleRect().origin.y;
    println!("Task detail scroll after resize {resized} pt, title focus {revealed} pt");
    assert!(
        shown(frame, &page),
        "title focus must reveal the entire field"
    );
    if frame.origin.y < resized {
        assert!(
            revealed < resized,
            "title focus scrolls up from the lower fields"
        );
    }
    save("task-panel-title.png");
    page.scrollPoint(objc2_foundation::NSPoint::new(0., 0.));
    assert_eq!(page.visibleRect().origin.y, 0.);
    let cycle = control(window, "task-cycle");
    assert!(!shown(in_page(&cycle, &page), &page));
    let due = control(window, "task-detail-due");
    assert!(window.makeFirstResponder(Some(&due)));
    assert!(
        shown(in_page(&due, &page), &page),
        "focus reveals a partly hidden field"
    );
    let estimate = control(window, "task-estimate");
    assert!(window.makeFirstResponder(Some(&estimate)));
    assert!(shown(in_page(&estimate, &page), &page));
    assert!(!shown(in_page(&cycle, &page), &page));
    if tab {
        let mut reached = false;
        for _ in 0..6 {
            send_key(window, "\t", 48, Mod::empty());
            let Some(view) = focused_in(window, &page) else {
                continue;
            };
            assert!(
                shown(in_page(&view, &page), &page),
                "Tab reveals each focused panel control"
            );
            if cycle.isDescendantOf(&view) {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab reaches a field below the fold");
    } else {
        assert!(window.makeFirstResponder(Some(&cycle)));
        assert!(
            shown(in_page(&cycle, &page), &page),
            "focus reveals a field below the fold"
        );
    }
    save("task-panel-revealed.png");
    let offset = page.visibleRect().origin.y;
    assert!(offset > 0., "focus scrolled the panel");
    press(window, "task-estimate");
    let (_, page) = area(window);
    assert_eq!(
        page.visibleRect().origin.y,
        offset,
        "rebuilds keep the panel's scroll position"
    );
    assert!(window.makeFirstResponder(Some(&due)));
    let field = due.convertRect_toView(due.bounds(), None);
    press(window, "task-detail-due-picker");
    let day = control(window, "day-1");
    let day = day.convertRect_toView(day.bounds(), None);
    assert!(
        day.origin.x > 640. && (day.origin.y - field.origin.y).abs() < 320.,
        "the date picker opens beside the scrolled due field"
    );
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(window.makeFirstResponder(Some(&title)));
    let (_, page) = area(window);
    assert!(
        shown(in_page(&title, &page), &page),
        "focus scrolls back up"
    );
    window.setContentSize(NSSize::new(1280., 900.));
    let (scroll, page) = area(window);
    assert!(page.frame().size.height <= scroll.frame().size.height + 0.5);
    assert_eq!(page.visibleRect().origin.y, 0.);
    println!("AppKit task panel scrolls in a short window and reveals focus");
}

pub fn run(folder: std::path::PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    schedule_driver(true, move || {
        let ok = std::panic::catch_unwind(|| {
            let window = super::mac::test_window();
            press(&window, "apps");
            send_key(&window, "\u{f701}", 125, Mod::Function);
            enter(&window);
            press(&window, "task-new");
            let editor = control(&window, "task-title")
                .downcast::<NSTextField>()
                .expect("task title")
                .currentEditor()
                .expect("active task title")
                .downcast::<NSTextView>()
                .expect("field editor");
            // SAFETY: The empty field editor belongs to this main-thread window.
            unsafe {
                editor
                    .insertText_replacementRange(&NSString::from_str("Scroll"), NSRange::new(0, 0));
            }
            press(&window, "task-create");
            let list = control(&window, "task-list");
            assert!(window.makeFirstResponder(Some(&list)));
            send_key(&window, "\u{f701}", 125, Mod::Function);
            enter(&window);
            check(&window, Some(&folder), false);
        })
        .is_ok();
        std::process::exit(i32::from(!ok));
    });
    peel::run("Peel checks", 1280, 900, bruhs_peel::sidebar())
}
