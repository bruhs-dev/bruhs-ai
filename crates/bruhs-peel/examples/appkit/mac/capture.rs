use super::panel::check_dragged_chat;
use super::*;

#[cfg(feature = "test-support")]
mod screens;

pub fn run(mut args: impl Iterator<Item = std::ffi::OsString>) -> std::io::Result<()> {
    let directory = std::path::PathBuf::from(args.next().expect("capture directory"));
    let height = args
        .next()
        .expect("expected viewport height")
        .to_str()
        .expect("UTF-8 height")
        .parse()
        .expect("valid height");
    let snapshot = std::path::PathBuf::from(args.next().expect("desktop workspace"));
    #[cfg(feature = "test-support")]
    if let Some(size) = screens::requested() {
        return screens::run(directory, size, &snapshot);
    }
    schedule_driver(true, move || {
        let result = std::panic::catch_unwind(|| capture(&directory));
        std::process::exit(i32::from(result.is_err()));
    });
    #[cfg(feature = "test-support")]
    let model = bruhs_peel::open_snapshot_with_runtimes(
        &snapshot,
        crate::voice::Microphones,
        crate::runtimes::Fixture::default(),
        crate::workbench::Fixture,
        crate::code::Fixture,
    )?;
    #[cfg(not(feature = "test-support"))]
    let model = bruhs_peel::open_snapshot_with_voice(&snapshot, crate::voice::Microphones)?;
    peel::run("Peel checks", 1280, height, model)
}

pub fn capture(directory: &std::path::Path) {
    let window = test_window();
    let save = |action: &str| save_window(&window, &directory.join(format!("{action}.png")));
    focus_workspace(&window);
    save("redraw");
    let field = control(&window, "filter")
        .downcast::<NSTextField>()
        .expect("search field");
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("sidebar table");
    let mut args = std::env::args_os();
    if args.any(|arg| arg == "-AppleShowScrollBars") {
        let style = args.next().expect("scrollbar preference");
        let gutter = table
            .enclosingScrollView()
            .expect("list scroll view")
            .frame()
            .size
            .width
            - table.visibleRect().size.width;
        assert_eq!(gutter, 0., "{style:?} scrollbar gutter {gutter}");
        println!("AppKit {style:?} scrollbar gutter {gutter} pt");
    }
    let search = |query: &str, rows| {
        assert!(window.makeFirstResponder(Some(&field)));
        let editor = field
            .currentEditor()
            .expect("active field editor")
            .downcast::<NSTextView>()
            .expect("text field editor");
        let range = NSRange::new(0, editor.string().length());
        // SAFETY: Replace exactly the field editor's current UTF-16 range.
        unsafe { editor.insertText_replacementRange(&NSString::from_str(query), range) };
        assert!(window.makeFirstResponder(None));
        assert_eq!(field.stringValue().to_string(), query);
        assert_eq!(table.numberOfRows(), rows);
    };
    search("quartz", 1);
    assert_eq!(
        table.selectedRow(),
        -1,
        "search highlighted an unopened thread"
    );
    save("search-hit");
    search("no-native-title-matches-this-query", 0);
    let missing = control(&window, "no-matches")
        .downcast::<NSTextField>()
        .expect("empty search feedback");
    assert_eq!(missing.stringValue().to_string(), "No threads match.");
    assert_eq!(missing.alignment(), NSTextAlignment::Center);
    save("search-miss");
    search("quartz", 1);
    assert!(missing.window().is_none());
    search("", 512);
    assert_eq!(table.selectedRow(), 0);
    assert_eq!(table.visibleRect().origin.y, 0.);
    save("clear-search");
    assert!(shortcut(&window, "{", 33, true));
    assert_eq!(table.selectedRow(), 511);
    assert_eq!(
        table.visibleRect().origin.y,
        0.,
        "previous thread moved the sidebar"
    );
    save("previous-thread-wrap");
    assert!(shortcut(&window, "}", 30, true));
    assert_eq!(table.selectedRow(), 0);
    assert!(shortcut(&window, "b", 11, false));
    save("hide-sidebar");
    assert!(shortcut(&window, "b", 11, false));
    save("show-sidebar");
    assert!(shortcut(&window, ",", 43, false));
    press(&window, "settings-keyboard");
    let bindings = control(&window, "keyboard-list")
        .downcast::<NSTableView>()
        .expect("keyboard commands");
    assert!(bindings.numberOfRows() > 0);
    save("keyboard");
    let tree: Vec<*const objc2::runtime::AnyObject> = bindings
        .accessibilityChildren()
        .expect("bindings accessibility children")
        .to_vec()
        .iter()
        .map(Retained::as_ptr)
        .collect();
    let order: Vec<*const objc2::runtime::AnyObject> = bindings
        .accessibilityChildrenInNavigationOrder()
        .expect("bindings navigation order")
        .to_vec()
        .iter()
        .map(|child| Retained::as_ptr(child).cast())
        .collect();
    for children in [tree, order] {
        let reachable = |object: &objc2::runtime::AnyObject| {
            children.iter().any(|&child| std::ptr::eq(child, object))
        };
        for key in ["keyboard-search", "keyboard-new"] {
            let view = control(&window, key);
            let found = if view.isAccessibilityElement() {
                reachable(AsRef::<objc2::runtime::AnyObject>::as_ref(&*view))
            } else {
                view.accessibilityChildren().is_some_and(|inner| {
                    let inner = inner.to_vec();
                    !inner.is_empty() && inner.iter().all(|child| reachable(child))
                })
            };
            assert!(found, "{key} is reachable from the bindings table");
        }
    }
    let toolbar = control(&window, "keyboard-search");
    let top = |view: &NSView| view.convertRect_toView(view.bounds(), None).origin.y;
    let resting = top(&toolbar);
    bindings.scrollRowToVisible(bindings.numberOfRows() - 1);
    assert!(
        top(&toolbar) > resting + 100.,
        "the shortcut toolbar scrolls with the rows"
    );
    save("keyboard-scrolled");
    bindings.scrollRowToVisible(0);
    assert_eq!(top(&toolbar), resting, "the first row reveals the toolbar");
    for page in [
        "notifications",
        "voice",
        "providers",
        "projects",
        "source-control",
        "worktrees",
        "browser",
        "scheduled-tasks",
        "devices",
        "environments",
        "sharing",
        "vault",
        "plugins",
        "meetings",
    ] {
        let key = format!("settings-{page}");
        if find_control(&window, &key).is_some() {
            press(&window, &key);
            save(&key);
            if page == "voice" {
                crate::voice::check(&window);
            }
        }
    }
    press(&window, "settings-close");
    assert!(bindings.window().is_none());
    assert_eq!(table.selectedRow(), 0);
    if find_control(&window, "panel-toggle").is_some() {
        press(&window, "panel-toggle");
        control(&window, "panel-launcher");
        save("panel-launcher");
        send_key(&window, "t", 17, NSEventModifierFlags::empty());
        control(&window, "panel-no-tasks");
        save("panel-tasks");
        drag_panel(&window, 742., 642.);
        assert_eq!(control(&window, "panel-resize").frame().origin.x, 636.);
        control(&window, "panel-no-tasks");
        save("panel-resized");
        check_dragged_chat(&window);
        press(&window, "panel-close");
    }
    press(&window, "details-toggle");
    let environment = control(&window, "detail-environment")
        .downcast::<NSTextField>()
        .expect("environment");
    assert_eq!(environment.stringValue().to_string(), "Local environment");
    let create = control(&window, "detail-new-side-chat")
        .downcast::<NSButton>()
        .expect("create side chat");
    assert_eq!(create.title().to_string(), "New side chat");
    assert_eq!(create.alignment(), NSTextAlignment::Left);
    save("thread-details");
    send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
    assert!(window.firstResponder().as_deref() == Some(&*control(&window, "details-toggle")));
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("restored sidebar");
    let event = secondary_click(&window, &table, 1);
    let menu = table.menuForEvent(&event).expect("thread menu");
    let rename = menu.indexOfItemWithTitle(&NSString::from_str("Rename"));
    assert!(rename >= 0);
    menu.performActionForItemAtIndex(rename);
    let editor = window
        .firstResponder()
        .expect("focused title editor")
        .downcast::<NSTextView>()
        .expect("rename editor");
    assert_eq!(
        NSTextInputClient::selectedRange(&*editor).length,
        editor.string().length()
    );
    assert!(editor.string().length() > 0);
    save("rename");
    // SAFETY: Standard Escape command on our active field editor.
    unsafe { NSTextInputClient::doCommandBySelector(&*editor, sel!(cancelOperation:)) };
    assert_eq!(table.selectedRow(), 1);
    send_key(&window, "\u{f700}", 126, NSEventModifierFlags::Function);
    assert_eq!(table.selectedRow(), 0);
    let index = menu.indexOfItemWithTitle(&NSString::from_str("Snooze"));
    assert!(index >= 0);
    menu.performActionForItemAtIndex(index);
    let times = control(&window, "snooze-options")
        .downcast::<NSTableView>()
        .expect("wake times");
    assert_eq!(times.numberOfRows(), 5);
    assert_eq!(times.selectedRow(), 0);
    let card = table.convertRect_toView(table.rectOfRow(1), None);
    let choices = times.convertRect_toView(times.rectOfRow(0), None);
    let inset = card.origin.x + card.size.width - choices.origin.x;
    let below = card.origin.y + card.size.height - (choices.origin.y + choices.size.height);
    assert!(
        (20.0..=52.).contains(&inset) && (58.0..=98.).contains(&below),
        "Snooze first option is {inset} points from the card's right edge and {below} below its top"
    );
    save("snooze-options");
    assert!(
        crate::row_actions::menu_open(&table, 1),
        "a picker opened from the row menu keeps its menu button open"
    );
    for _ in 1..times.numberOfRows() {
        send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
    }
    enter(&window);
    control(&window, "snooze-when");
    assert_eq!(table.selectedRow(), 0);
    assert_eq!(table.numberOfRows(), 512);
    assert!(
        !crate::row_actions::revealed(&table, 1),
        "the custom time form releases the row it came from"
    );
    save("snooze-custom");
    press(&window, "snooze-close");
    assert!(!crate::row_actions::revealed(&table, 1));
    table.scrollRowToVisible(511);
    let offset = table.visibleRect().origin.y;
    assert_eq!(
        control(&window, "threads")
            .downcast::<NSTableView>()
            .expect("thread table after dismissal"),
        table
    );
    assert!(offset > 0.);
    let last = table.convertRect_toView(table.rectOfRow(511), None);
    let event = secondary_click(&window, &table, 511);
    let menu = table.menuForEvent(&event).expect("last pinned thread");
    let index = menu.indexOfItemWithTitle(&NSString::from_str("Snooze"));
    assert!(index >= 0);
    menu.performActionForItemAtIndex(index);
    let options = control(&window, "snooze-options")
        .downcast::<NSTableView>()
        .expect("wake times above the row");
    let root = window.contentView().expect("main view");
    root.layoutSubtreeIfNeeded();
    root.displayIfNeeded();
    let bottom = options
        .convertRect_toView(options.rectOfRow(4), None)
        .origin
        .y;
    let top = last.origin.y + last.size.height;
    assert!(
        (0.0..=28.).contains(&(bottom - top)),
        "last option {bottom}, card top {top}"
    );
    send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
    assert_eq!(table.selectedRow(), 0);
    assert_eq!(table.visibleRect().origin.y, offset);
    println!(
        "AppKit Snooze opened below the second row and above the last visible row after scrolling"
    );
    table.scrollRowToVisible(0);
    crate::row_actions::check(&window, &table);
    press(&window, "apps");
    send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
    enter(&window);
    control(&window, "task-new");
    save("tasks");
    press(&window, "task-mode-board");
    control(&window, "board-todo");
    save("tasks-board");
    press(&window, "task-mode-list");
    press(&window, "task-new");
    let title = control(&window, "task-title")
        .downcast::<NSTextField>()
        .expect("title");
    let field = title
        .currentEditor()
        .expect("active task title")
        .downcast::<NSTextView>()
        .expect("field editor");
    let description = control(&window, "task-description")
        .downcast::<NSTextView>()
        .expect("description");
    // SAFETY: Both empty fixture editors are attached to this main-thread window.
    unsafe {
        field.insertText_replacementRange(
            &NSString::from_str("Review offline draft"),
            NSRange::new(0, 0),
        );
        assert!(window.makeFirstResponder(Some(&description)));
        description.insertText_replacementRange(
            &NSString::from_str("Check selection and focus."),
            NSRange::new(0, 0),
        );
    }
    press(&window, "task-priority-high");
    press(&window, "task-create");
    press(&window, "task-mode-board");
    save("task-card");
    let transfer = |from, to, heading| {
        crate::dock::drag_card(&window, from, heading, false, "▲  Review offline draft");
        assert_eq!(
            control(&window, to)
                .downcast::<NSTableView>()
                .expect("target column")
                .numberOfRows(),
            1
        );
    };
    transfer("board-backlog", "board-progress", "board-progress-title");
    save("task-moved");
    press(&window, "apps");
    send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
    enter(&window);
    control(&window, "calendar-find-0");
    save("agenda-find");
    press(&window, "calendar-plan");
    control(&window, "day-plan-review");
    save("agenda-plan");
    press(&window, "day-plan-cancel");
    press(&window, "calendar-month");
    press(&window, "apps");
    send_key(&window, "\u{f700}", 126, NSEventModifierFlags::Function);
    enter(&window);
    transfer("board-progress", "board-backlog", "board-backlog-title");
    press(&window, "task-mode-list");
    let list = control(&window, "task-list");
    assert!(window.makeFirstResponder(Some(&list)));
    send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
    enter(&window);
    assert_eq!(
        control(&window, "task-detail-title")
            .downcast::<NSTextField>()
            .expect("title")
            .stringValue()
            .to_string(),
        "Review offline draft"
    );
    let body = control(&window, "task-body")
        .downcast::<NSTextView>()
        .expect("task details");
    let text: &NSText = &body;
    assert_eq!(text.string().to_string(), "Check selection and focus.");
    save("task-detail");
    press(&window, "task-detail-due-picker");
    control(&window, "day-1");
    save("task-calendar");
    send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
    press(&window, "task-delete");
    control(&window, "remove-confirm");
    save("task-delete");
    press(&window, "remove-confirm");
    control(&window, "task-empty");
    press(&window, "apps");
    send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
    enter(&window);
    control(&window, "calendar-month");
    save("agenda-calendar");
    press(&window, "agenda-meetings");
    control(&window, "agenda-search");
    save("agenda-meetings");
}
