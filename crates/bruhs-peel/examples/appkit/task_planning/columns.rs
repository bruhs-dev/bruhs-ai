use super::*;
use objc2_app_kit::{NSEvent, NSScrollView};
use objc2_core_graphics::{CGEvent, CGScrollEventUnit};
use objc2_foundation::NSPoint;

pub(super) fn check(w: &NSWindow, dir: &std::path::Path) {
    let area = control(w, "task-columns")
        .downcast::<NSScrollView>()
        .expect("board strip");
    let page = area.documentView().expect("board columns");
    let bar = super::super::scrollbars::track(&area, "peel-scroll-x");
    let todo = control(w, "board-todo")
        .downcast::<NSTableView>()
        .expect("todo list");
    let progress = control(w, "board-progress");
    let done = control(w, "board-done");
    let x = || page.visibleRect().origin.x;
    assert_eq!(
        area.accessibilityLabel().expect("board label").to_string(),
        "Task board columns"
    );
    assert_eq!(
        bar.accessibilityLabel().expect("scroll label").to_string(),
        "Task board columns"
    );
    let window = w.contentView().expect("window content").frame().size.width;
    assert_eq!(
        area.frame().size.width,
        window,
        "the board stops short of the window's edges"
    );
    assert_eq!(
        page.frame().size.width,
        828.,
        "the columns take 796 points between two 16-point margins"
    );
    assert!(
        todo.enclosingScrollView()
            .expect("todo")
            .frame()
            .size
            .height
            > 500.
    );
    assert!(!bar.isHidden());
    assert_eq!(x(), 0.);
    let wheel = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, 0, -96, 0)
        .expect("horizontal scroll");
    todo.scrollWheel(&NSEvent::eventWithCGEvent(&wheel).expect("local wheel"));
    assert!(x() > 0., "horizontal wheel over a task list");
    assert!(bar.accessibilityPerformIncrement());
    assert_eq!(x(), page.frame().size.width - page.visibleRect().size.width);
    capture(w, dir, "board-end");
    assert!(bar.accessibilityPerformDecrement());
    page.scrollPoint(NSPoint::new(0., 0.));
    assert!(w.makeFirstResponder(Some(&todo)));
    let right = || send_key(w, "\u{f703}", 124, Mod::Function);
    right();
    assert!(w.firstResponder().as_deref() == Some(&*progress));
    assert!(x() > 0.);
    right();
    assert!(w.firstResponder().as_deref() == Some(&*done));
    let end = x();
    assert!(end > 360.);
    send_key(w, "\u{f702}", 123, Mod::Function);
    assert!(w.firstResponder().as_deref() == Some(&*progress));
    send_key(w, "\u{f702}", 123, Mod::Function);
    assert!(w.firstResponder().as_deref() == Some(&*todo));
    assert!(x() < end);
    page.scrollPoint(NSPoint::new(202., 0.));
    super::super::dock::drag_card(
        w,
        "board-todo",
        "board-progress-title",
        true,
        "▲  Review offline draft",
    );
    assert_eq!(todo.numberOfRows(), 1);
    let drag =
        |from, to| super::super::dock::drag_card(w, from, to, false, "▲  Review offline draft");
    drag("board-todo", "board-progress-title");
    assert_eq!(todo.numberOfRows(), 0);
    capture(w, dir, "board-moved");
    drag("board-progress", "board-todo-title");
    assert_eq!(todo.numberOfRows(), 1);
    assert!(w.makeFirstResponder(Some(&done)));
    w.setContentSize(NSSize::new(390., 400.));
    assert!(x() > 406., "keep focused Done in view after shrinking");
    assert!(done.visibleRect().size.width > 160.);
    capture(w, dir, "board-short");
    choose(w, "board-done", "Review offline draft");
    let due = control(w, "task-detail-due")
        .downcast::<NSTextField>()
        .expect("due in short editor");
    assert_eq!(due.stringValue().to_string(), "2026-12-18");
    super::fit::check(w, dir);
    press(w, "task-detail-close");
    let restored = control(w, "board-done");
    assert!(w.firstResponder().as_deref() == Some(&*restored));
    assert!(restored.visibleRect().size.width > 160.);
    println!("Moved cards both ways and restored Done focus in short Tasks");
    assert!(w.makeFirstResponder(Some(&*control(w, "task-mode-menu"))));
    w.setContentSize(NSSize::new(1280., 1100.));
    assert!(find_control(w, "task-columns").is_none());
    println!("Checked horizontal task columns, accessible scrolling, keyboard reveal and drag cancellation");
}
