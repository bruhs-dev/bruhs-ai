use super::super::*;
use objc2_foundation::NSSize;

const DOWN: (&str, u16) = ("\u{f701}", 125);

pub(super) fn requested() -> Option<NSSize> {
    let mut args = std::env::args().skip_while(|arg| arg != "--screens");
    args.next()?;
    let mut number = || {
        args.next()
            .expect("screen size")
            .parse()
            .expect("whole points")
    };
    Some(NSSize::new(number(), number()))
}

fn down(window: &NSWindow) {
    send_key(window, DOWN.0, DOWN.1, NSEventModifierFlags::Function);
}

pub(super) fn capture(window: &NSWindow, directory: &std::path::Path, size: NSSize) {
    window.setContentSize(size);
    assert_eq!(
        window.contentView().expect("content").frame().size,
        size,
        "the display has no room for this window"
    );
    focus_workspace(window);
    let save = |name: &str| save_window(window, &directory.join(format!("{name}.png")));
    assert!(shortcut(window, ",", 43, false));
    for page in [
        "appearance",
        "notifications",
        "keyboard",
        "voice",
        "providers",
        "projects",
        "source-control",
        "worktrees",
        "browser",
        "environments",
        "vault",
    ] {
        press(window, &format!("settings-{page}"));
        focus_workspace(window);
        save(&format!("settings-{page}"));
    }
    press(window, "settings-close");

    press(window, "apps");
    down(window);
    enter(window);
    control(window, "task-list");
    focus_workspace(window);
    save("tasks-list");
    if find_control(window, "task-mode-board").is_some() {
        press(window, "task-mode-board");
        focus_workspace(window);
        save("tasks-board");
        press(window, "task-mode-list");
    }
    let list = control(window, "task-list")
        .downcast::<NSTableView>()
        .expect("task list");
    assert!(window.makeFirstResponder(Some(&list)));
    if list.selectedRow() != 0 {
        down(window);
    }
    assert_eq!(list.selectedRow(), 0);
    enter(window);
    let title = control(window, "task-detail-title")
        .downcast::<NSTextField>()
        .expect("task title");
    assert_eq!(title.stringValue().to_string(), "Review offline draft");
    focus_workspace(window);
    save("tasks-detail");
    press(window, "task-detail-due-picker");
    control(window, "day-1");
    save("tasks-date");
    send_key(window, "\u{1b}", 53, NSEventModifierFlags::empty());
    press(window, "task-delete");
    control(window, "remove-confirm");
    save("tasks-delete");
    println!("AppKit screens captured");
}
