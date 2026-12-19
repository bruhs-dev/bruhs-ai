use super::mac::{control, draft, enter, find_control, press, send_key, test_window};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::NSTextInputClient;
use objc2_app_kit::{NSEventModifierFlags as Mod, NSText, NSTextField, NSTextView};
use objc2_foundation::{NSRange, NSString};

pub fn run(folder: Option<std::path::PathBuf>) -> std::io::Result<()> {
    if let Some(dir) = &folder {
        std::fs::create_dir_all(dir)?;
    }
    let delay = DispatchTime::try_from(std::time::Duration::from_millis(120)).expect("delay");
    DispatchQueue::main()
        .after(delay, move || {
            let ok = std::panic::catch_unwind(|| check(folder.as_deref())).is_ok();
            std::process::exit(i32::from(!ok));
        })
        .expect("schedule dock");
    peel::run("Peel checks", 1280, 900, bruhs_peel::sidebar())
}

fn check(folder: Option<&std::path::Path>) {
    let window = test_window();
    let editor = draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    check_draft_language(&window, folder);
    // SAFETY: Both fixture fields are empty at insertion and owned by this main thread.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("keep 🍊"), NSRange::new(0, 0));
    }
    let text: &NSText = &editor;
    let table = control(&window, "threads")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("thread list");
    let initial = table.numberOfRows();
    for removed in 1..=2 {
        let menu = table
            .menuForEvent(&super::mac::secondary_click(&window, &table, 1))
            .expect("thread menu");
        let index = menu.indexOfItemWithTitle(&NSString::from_str("Archive thread"));
        assert!(index >= 0);
        menu.performActionForItemAtIndex(index);
        assert_eq!(table.numberOfRows(), initial - removed);
    }
    assert!(window.makeFirstResponder(Some(&editor)));
    let selected = NSRange::new(5, 2);
    text.setSelectedRange(selected);
    assert!(super::mac::shortcut(&window, ",", 43, false));
    let appearance = control(&window, "settings-appearance");
    let inbox = control(&window, "settings-inbox");
    press(&window, "settings-appearance");
    assert!(window.firstResponder().as_deref() == Some(&*appearance));
    send_key(&window, "\u{f701}", 125, Mod::Function);
    let keyboard = control(&window, "settings-keyboard");
    assert!(window.firstResponder().as_deref() == Some(&*keyboard));
    enter(&window);
    let bindings = control(&window, "keyboard-list")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("keyboard rows");
    let cell = bindings
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("command row");
    let views = cell.subviews().to_vec();
    assert!(
        bindings.rectOfRow(0).size.height > bindings.rectOfRow(1).size.height,
        "missing space for the first shortcut section"
    );
    let labels = views
        .iter()
        .filter(|v| v.downcast_ref::<NSTextField>().is_some())
        .collect::<Vec<_>>();
    assert_eq!(
        views.len(),
        labels.len() + 1,
        "shortcut cell holds its labels and the options mark"
    );
    let titles = labels
        .iter()
        .filter_map(|v| v.downcast_ref::<NSTextField>())
        .map(|field| field.stringValue().to_string())
        .collect::<Vec<_>>();
    assert_eq!(titles, ["Navigation", "Open command palette", "⌘", "K"]);
    let bounds = labels.last().expect("shortcut keycap").frame();
    let edge = bounds.origin.x + bounds.size.width;
    assert!(
        edge <= bindings.visibleRect().size.width - 7.,
        "key label ends at {edge} with {:?} visible",
        bindings.visibleRect()
    );
    use objc2_app_kit::NSScrollerStyle;
    let scroll = bindings.enclosingScrollView().expect("scroll container");
    let style = scroll.scrollerStyle();
    let inset = bindings.visibleRect().size.width - edge;
    let mut overlay = None;
    for mode in [NSScrollerStyle::Overlay, NSScrollerStyle::Legacy, style] {
        scroll.setScrollerStyle(mode);
        scroll.layoutSubtreeIfNeeded();
        bindings.layoutSubtreeIfNeeded();
        let row = bindings
            .viewAtColumn_row_makeIfNecessary(0, 0, true)
            .expect("resized command row");
        let trailing = row
            .subviews()
            .to_vec()
            .iter()
            .rev()
            .find(|v| v.downcast_ref::<NSTextField>().is_some())
            .expect("resized shortcut keycap")
            .frame();
        let width = bindings.visibleRect().size.width;
        if mode == NSScrollerStyle::Overlay {
            overlay = Some(width);
        } else {
            assert_eq!(width, overlay.expect("overlay width"));
        }
        assert_eq!(
            width - trailing.origin.x - trailing.size.width,
            inset,
            "shortcut gap changed at width {width} with {mode:?}"
        );
    }
    println!("AppKit shortcut inset stayed {inset} pt across scroller styles");
    let texts = |row: isize| {
        bindings
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .expect("shortcut row")
            .subviews()
            .to_vec()
            .into_iter()
            .filter_map(|v| {
                let field = v.downcast::<NSTextField>().ok()?;
                Some((field.stringValue().to_string(), field.frame()))
            })
            .collect::<Vec<_>>()
    };
    let plain = bindings.rectOfRow(1).size.height;
    let rows = (0..bindings.numberOfRows()).map(|r| (r, texts(r)));
    let (threads, scoped) = rows.fold((None, None), |(threads, scoped), (r, t)| {
        let section = t.first().is_some_and(|(s, _)| s == "Threads");
        let back = t.iter().any(|(s, _)| s == "Go back");
        (
            threads.or(section.then_some(r)),
            scoped.or(back.then_some((r, t))),
        )
    });
    let threads = threads.expect("Threads section title on its first row");
    assert!(bindings.rectOfRow(threads).size.height > plain);
    let (back, labels) = scoped.expect("Go back row");
    let cap = labels
        .iter()
        .find(|(s, _)| s == "[")
        .expect("Go back keycap")
        .1;
    let when = labels
        .iter()
        .find(|(s, _)| s == "Outside terminal")
        .expect("Go back condition caption")
        .1;
    assert!(
        when.origin.y + when.size.height <= cap.origin.y + 1.,
        "condition caption {when:?} must sit under its keycap {cap:?}"
    );
    assert!(bindings.rectOfRow(back).size.height > plain);
    if let Some(dir) = folder {
        bindings.scrollRowToVisible(threads);
        super::mac::save_window(&window, &dir.join("keyboard-sections.png"));
        bindings.scrollRowToVisible(0);
    }
    println!("AppKit shortcut sections and condition captions passed");
    let field = control(&window, "keyboard-search")
        .downcast::<NSTextField>()
        .expect("binding filter");
    assert!(window.makeFirstResponder(Some(&field)));
    super::native::search(&field, "Pin thread");
    enter(&window);
    press(&window, "keyboard-record");
    assert!(super::mac::shortcut(&window, "b", 11, false));
    let message = control(&window, "keyboard-feedback")
        .downcast::<NSTextField>()
        .expect("shortcut feedback");
    assert!(message.stringValue().to_string().contains("Toggle sidebar"));
    let key = control(&window, "keyboard-key")
        .downcast::<NSTextField>()
        .expect("recorded shortcut");
    assert_eq!(key.stringValue().to_string(), "mod+b");
    press(&window, "keyboard-record");
    assert!(super::mac::shortcut(&window, "\u{f709}", 97, false));
    assert_eq!(key.stringValue().to_string(), "mod+f6");
    press(&window, "keyboard-record");
    assert!(super::mac::shortcut(&window, "\u{f702}", 123, false));
    assert_eq!(key.stringValue().to_string(), "mod+left");
    press(&window, "keyboard-record");
    send_key(&window, "8", 28, Mod::Option);
    assert_eq!(key.stringValue().to_string(), "alt+8");
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(find_control(&window, "keyboard-save").is_none());
    assert!(find_control(&window, "keyboard-list").is_some());
    println!("AppKit keyboard recording, conflict and cancellation passed");
    press(&window, "settings-keyboard");
    send_key(&window, "\u{f701}", 125, Mod::Function);
    let projects = control(&window, "settings-projects");
    assert!(window.firstResponder().as_deref() == Some(&*projects));
    send_key(&window, "\u{f701}", 125, Mod::Function);
    for key in ["settings-source-control", "settings-worktrees"] {
        if let Some(link) = find_control(&window, key) {
            assert!(window.firstResponder().as_deref() == Some(&*link));
            send_key(&window, "\u{f701}", 125, Mod::Function);
        }
    }
    assert!(window.firstResponder().as_deref() == Some(&*inbox));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    let notifications = control(&window, "settings-notifications");
    assert!(window.firstResponder().as_deref() == Some(&*notifications));
    check_notifications(&window);
    send_key(&window, "\u{f72b}", 119, Mod::Function);
    assert!(window.firstResponder().as_deref() == Some(&*control(&window, "settings-archived")));
    press(&window, "settings-archived");
    let archived = control(&window, "archive-list")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("archive list");
    assert_eq!(archived.numberOfRows(), 2);
    let inline = |table: &objc2_app_kit::NSTableView| {
        let buttons: Vec<_> = table
            .viewAtColumn_row_makeIfNecessary(0, 0, true)
            .expect("archive row")
            .subviews()
            .iter()
            .filter_map(|v| v.downcast::<objc2_app_kit::NSButton>().ok())
            .filter(|b| !b.isHidden())
            .collect();
        assert_eq!(
            buttons.len(),
            2,
            "each archive row needs Restore and Delete buttons"
        );
        let names: Vec<_> = buttons
            .iter()
            .map(|b| {
                objc2_app_kit::NSAccessibility::accessibilityLabel(&**b)
                    .expect("action name")
                    .to_string()
            })
            .collect();
        assert!(
            names[0].starts_with("Restore ") && names[1].starts_with("Delete archived thread ")
        );
        assert!(names.iter().all(|s| s.contains("Saved thread")));
        buttons
    };
    inline(&archived);
    assert!(window.makeFirstResponder(Some(&archived)));
    send_key(&window, "\u{f700}", 126, Mod::Function);
    enter(&window);
    press(&window, "archive-delete");
    assert!(window.firstResponder().as_deref() == Some(&*control(&window, "archive-cancel")));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    let actions = || {
        inline(
            &control(&window, "archive-list")
                .downcast::<objc2_app_kit::NSTableView>()
                .expect("restored archive list"),
        )
    };
    let activate = |index: usize| {
        let buttons = actions();
        // SAFETY: The retained row button belongs to this fixture and accepts a nil sender.
        unsafe { buttons[index].performClick(None) };
    };
    activate(1);
    press(&window, "archive-cancel");
    let first = actions()[0].tag();
    activate(0);
    assert_ne!(
        actions()[0].tag(),
        first,
        "first row must target the remaining thread"
    );
    activate(0);
    assert!(find_control(&window, "archive-empty").is_some());

    press(&window, "settings-appearance");
    assert!(find_control(&window, "width-wide").is_some());
    let search = || {
        control(&window, "settings-search")
            .downcast::<NSTextField>()
            .expect("search field")
    };
    send_key(&window, "/", 44, Mod::empty());
    assert!(
        search().currentEditor().is_some(),
        "slash did not focus search"
    );
    send_key(&window, "/", 44, Mod::empty());
    assert_eq!(search().stringValue().to_string(), "/");
    assert!(super::mac::shortcut(&window, "f", 3, false));
    assert_eq!(
        search()
            .currentEditor()
            .expect("find shortcut did not focus search")
            .selectedRange(),
        NSRange::new(0, 1)
    );
    send_key(&window, "z", 6, Mod::empty());
    send_key(&window, "z", 6, Mod::empty());
    assert_eq!(search().stringValue().to_string(), "zz");
    assert!(find_control(&window, "settings-empty").is_some());
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(search().stringValue().is_empty());
    send_key(&window, "a", 0, Mod::empty());
    let hits = control(&window, "settings-results")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("settings search results");
    assert_eq!(hits.selectedRow(), 0);
    send_key(&window, "\u{f700}", 126, Mod::Function);
    assert_eq!(hits.selectedRow(), hits.numberOfRows() - 1);
    assert!(super::mac::shortcut(&window, "f", 3, false));
    send_key(&window, "outlook", 31, Mod::empty());
    enter(&window);
    assert!(find_control(&window, "inbox-unavailable").is_some());
    assert!(super::mac::shortcut(&window, "f", 3, false));
    assert!(search().currentEditor().is_some());
    window.setContentSize(objc2_foundation::NSSize::new(650., 700.));
    assert!(find_control(&window, "inbox-unavailable").is_none());
    assert!(search().currentEditor().is_some());
    send_key(&window, "width", 13, Mod::empty());
    enter(&window);
    assert!(find_control(&window, "width-wide").is_some());
    press(&window, "settings-show-search");
    assert!(search().currentEditor().is_some());
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(find_control(&window, "settings-show-search").is_some());
    window.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
    println!("AppKit Settings search, wrap, Escape and compact navigation passed");
    press(&window, "width-wide");
    press(&window, "settings-close");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(text.selectedRange(), selected);
    assert_eq!(
        control(&window, "threads")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("restored sidebar")
            .numberOfRows(),
        initial
    );
    println!("AppKit archive, cancel deletion and restore passed");
    let edit_sidebar = || {
        assert!(super::mac::shortcut(&window, ",", 43, false));
        press(&window, "settings-keyboard");
        let field = control(&window, "keyboard-search")
            .downcast::<NSTextField>()
            .expect("shortcut search");
        assert!(window.makeFirstResponder(Some(&field)));
        super::native::search(&field, "Toggle sidebar");
        enter(&window);
    };
    edit_sidebar();
    press(&window, "keyboard-record");
    assert!(super::mac::shortcut(&window, "r", 15, false));
    press(&window, "keyboard-save");
    press(&window, "settings-close");
    let toggle = |key, code| {
        assert!(super::mac::shortcut(&window, key, code, false));
        assert!(find_control(&window, "threads").is_none());
        assert!(super::mac::shortcut(&window, key, code, false));
        assert!(find_control(&window, "threads").is_some());
    };
    toggle("r", 15);
    edit_sidebar();
    press(&window, "keyboard-reset");
    press(&window, "settings-close");
    assert!(!super::mac::shortcut(&window, "r", 15, false));
    toggle("b", 11);
    assert_eq!(text.selectedRange(), selected);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    println!("AppKit keyboard save, sidebar dispatch and reset passed");
    press(&window, "apps");
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    assert!(find_control(&window, "draft").is_none());
    let due = control(&window, "task-column-due")
        .downcast::<NSTextField>()
        .expect("due heading");
    assert_eq!(
        due.alignment(),
        objc2_app_kit::NSTextAlignment::Right,
        "Due must align with the date column"
    );
    let list = control(&window, "task-mode-list");
    let drawn = std::env::var_os("PEEL_RENDERER").as_deref() == Some("reference".as_ref());
    assert_eq!(
        list.downcast_ref::<objc2_app_kit::NSButton>().is_none(),
        drawn
    );
    let radio = |button: &objc2_app_kit::NSView| {
        use objc2_app_kit::NSAccessibility;
        let (role, value) = if button.downcast_ref::<objc2_app_kit::NSButton>().is_some() {
            (button.accessibilityRole(), button.accessibilityValue())
        } else {
            let child = super::mac::drawn_button(button);
            (child.accessibilityRole(), child.accessibilityValue())
        };
        assert_eq!(role.expect("role").to_string(), "AXRadioButton");
        value
            .expect("selection")
            .downcast::<objc2_foundation::NSNumber>()
            .expect("numeric selection")
            .boolValue()
    };
    assert!(radio(&list));
    assert!(window.makeFirstResponder(Some(&list)));
    send_key(&window, "\u{f703}", 124, Mod::Function);
    assert!(
        find_control(&window, "board-new-todo").is_some(),
        "right arrow did not open Board"
    );
    let board = control(&window, "task-mode-board");
    assert!(radio(&board));
    assert!(!radio(&list));
    assert!(window.firstResponder().as_deref() == Some(&*board));
    send_key(&window, "\u{f703}", 124, Mod::Function);
    assert!(window.firstResponder().as_deref() == Some(&*list));
    control(&window, "task-empty");
    println!("AppKit task mode arrow selection, focus and wrapping passed");
    press(&window, "task-folder");
    control(&window, "project-filter");
    if drawn {
        use objc2_app_kit::NSAccessibility;
        let covered = super::mac::drawn_button(&list);
        let before = window.firstResponder().expect("project filter responder");
        assert!(list.isAccessibilityHidden());
        assert!(!covered.accessibilityPerformPress());
        covered.setAccessibilityFocused(true);
        assert_eq!(
            window.firstResponder().as_deref(),
            Some(&*before),
            "covered button stole keyboard focus from project picker"
        );
        assert!(!covered.isAccessibilityFocused());
    }
    press(&window, "cancel-project");
    if drawn {
        use objc2_app_kit::NSAccessibility;
        let restored = super::mac::drawn_button(&list);
        restored.setAccessibilityFocused(true);
        assert!(restored.isAccessibilityFocused());
        assert!(window.firstResponder().as_deref() == Some(&*list));
    }
    press(&window, "task-new-project");
    control(&window, "task-projects");
    press(&window, "task-mode-board");
    press(&window, "board-new-todo");
    let field = control(&window, "task-title")
        .downcast::<NSTextField>()
        .expect("task input");
    let input = field
        .currentEditor()
        .expect("focus after choosing Tasks")
        .downcast::<NSTextView>()
        .expect("task editor");
    // SAFETY: The field editor is empty.
    unsafe {
        input.insertText_replacementRange(&NSString::from_str("Review"), NSRange::new(0, 0));
    }
    let todo = control(&window, "new-todo");
    assert!(window.makeFirstResponder(Some(&todo)));
    send_key(&window, "\t", 48, Mod::empty());
    let priority = control(&window, "task-priority-none");
    assert!(
        window.firstResponder().as_deref() == Some(&*priority),
        "Tab must skip the remaining status choices"
    );
    send_key(&window, "\u{f702}", 123, Mod::Function);
    assert!(radio(&control(&window, "task-priority-low")));
    send_key(&window, "\t", 48, Mod::Shift);
    assert!(window.firstResponder().as_deref() == Some(&*todo));
    println!("AppKit task dialog Tab, Shift-Tab and priority selection passed");
    press(&window, "new-task-project");
    control(&window, "task-project-options");
    press(&window, "task-project-cancel");
    let title = control(&window, "task-title")
        .downcast::<NSTextField>()
        .expect("title after picker");
    assert_eq!(title.stringValue().to_string(), "Review");
    press(&window, "task-create");
    let rows = |key| {
        control(&window, key)
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("board column")
            .numberOfRows()
    };
    assert_eq!(rows("board-todo"), 1);
    edit_sidebar();
    for (key, value) in [
        ("keyboard-key", "mod+r"),
        ("keyboard-when", "editableFocus"),
    ] {
        let field = control(&window, key).downcast::<NSTextField>().expect(key);
        super::native::search(&field, value);
    }
    press(&window, "keyboard-save");
    press(&window, "settings-close");
    let filter = control(&window, "task-search")
        .downcast::<NSTextField>()
        .expect("task search");
    assert!(window.makeFirstResponder(None));
    assert!(!super::mac::shortcut(&window, "r", 15, false));
    assert!(window.makeFirstResponder(Some(&filter)));
    for _ in 0..2 {
        assert!(super::mac::shortcut(&window, "r", 15, false));
        assert!(filter.currentEditor().is_some());
    }
    edit_sidebar();
    press(&window, "keyboard-reset");
    press(&window, "settings-close");
    println!("AppKit conditional shortcut tracked Task search focus");
    let task_totals = || {
        let button = control(&window, "task-all")
            .downcast::<objc2_app_kit::NSButton>()
            .expect("All tasks button");
        let caption = button.subviews().iter().find_map(|view| {
            view.downcast::<objc2_app_kit::NSTextField>()
                .ok()
                .map(|field| field.stringValue().to_string())
        });
        let name = objc2_app_kit::NSAccessibility::accessibilityLabel(&*button)
            .map(|name| name.to_string())
            .unwrap_or_default();
        assert_eq!(button.title().to_string(), "All tasks");
        (name, caption)
    };
    assert_eq!(task_totals(), ("All tasks, 1".into(), Some("1".into())));
    let drag = |from, heading, cancel| drag_card(&window, from, heading, cancel, "▼  Review");
    drag("board-todo", "board-progress-title", true);
    assert_eq!(rows("board-todo"), 1);
    drag("board-todo", "board-progress-title", false);
    assert_eq!(rows("board-progress"), 1);
    let progress = control(&window, "board-progress")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("in progress");
    assert_eq!(
        progress.selectedRow(),
        -1,
        "a drop must not select the first task"
    );
    drag("board-progress", "board-todo-title", false);
    assert_eq!(rows("board-todo"), 1);
    press(&window, "task-mode-list");
    let list = control(&window, "task-list")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("task list");
    assert!(
        !list
            .enclosingScrollView()
            .expect("task list scroll")
            .drawsBackground(),
        "native list covers the task canvas"
    );
    assert_eq!(list.backgroundColor().alphaComponent(), 0.);
    let row = list
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("task row");
    let fields = row.subviews().to_vec();
    let check = fields
        .iter()
        .find_map(|v| v.downcast_ref::<objc2_app_kit::NSButton>())
        .expect("task checkbox")
        .frame();
    let mut count = 0;
    for field in fields
        .iter()
        .filter_map(|v| v.downcast_ref::<NSTextField>())
        .filter(|t| !t.isHidden())
    {
        count += 1;
        assert!(
            field.frame().origin.x >= check.origin.x + check.size.width,
            "checkbox overlaps task text"
        );
    }
    assert!(count >= 2);
    let task_check = |state, toggle: bool| {
        let cell = list
            .viewAtColumn_row_makeIfNecessary(0, 0, true)
            .expect("task cell");
        let fields = cell.subviews().to_vec();
        let checkbox = fields
            .iter()
            .find_map(|view| view.downcast_ref::<objc2_app_kit::NSButton>())
            .expect("task checkbox");
        assert_eq!(checkbox.state(), state);
        let title = fields
            .iter()
            .filter_map(|v| v.downcast_ref::<NSTextField>())
            .find(|field| field.stringValue().to_string() == "Review")
            .expect("task title")
            .attributedStringValue();
        // SAFETY: The nonempty fixture title has a valid character at index zero.
        let struck = unsafe {
            title.attribute_atIndex_effectiveRange(
                objc2_app_kit::NSStrikethroughStyleAttributeName,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(
            struck.is_some(),
            state == objc2_app_kit::NSControlStateValueOn,
            "task title must reflect completion"
        );
        if toggle {
            // SAFETY: The live row retains this native checkbox and its mounted table target.
            unsafe { checkbox.performClick(None) };
        }
    };
    task_check(objc2_app_kit::NSControlStateValueOff, true);
    assert_eq!(task_totals(), ("All tasks".into(), None));
    task_check(objc2_app_kit::NSControlStateValueOn, true);
    task_check(objc2_app_kit::NSControlStateValueOff, false);
    assert_eq!(task_totals(), ("All tasks, 1".into(), Some("1".into())));
    press(&window, "task-mode-board");
    let todo = control(&window, "board-todo");
    assert!(
        !todo
            .enclosingScrollView()
            .expect("board scroll")
            .drawsBackground(),
        "native list covers the board column"
    );
    assert_eq!(
        todo.downcast_ref::<objc2_app_kit::NSTableView>()
            .expect("task table")
            .backgroundColor()
            .alphaComponent(),
        0.
    );
    let cell = todo
        .downcast_ref::<objc2_app_kit::NSTableView>()
        .expect("task column")
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("task cell");
    let fields = cell.subviews().to_vec();
    let labels: Vec<_> = fields
        .iter()
        .filter_map(|v| v.downcast_ref::<NSTextField>())
        .collect();
    assert!(
        fields
            .iter()
            .all(|v| v.downcast_ref::<objc2_app_kit::NSButton>().is_none()),
        "The board must not add a checkbox beside a draggable card"
    );
    let card_title = labels
        .iter()
        .find(|v| v.stringValue().to_string() == "Review")
        .expect("separate card title");
    assert_eq!(card_title.maximumNumberOfLines(), 2);
    assert!(card_title.frame().size.width > 100.);
    assert!(labels.iter().all(|v| v.stringValue().to_string() != "Todo"));
    assert!(window.makeFirstResponder(Some(&todo)));
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    let description = control(&window, "task-body")
        .downcast::<NSTextView>()
        .expect("task description");
    let peel::Rgb(r, g, b) = peel::Rgb(40, 37, 34);
    let fill = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        1.,
    );
    assert_eq!(description.backgroundColor(), fill, "editor fill");
    assert_eq!(
        description
            .enclosingScrollView()
            .expect("scrollable task description")
            .backgroundColor(),
        fill,
        "editor scroll background"
    );
    assert!(window.makeFirstResponder(Some(&description)));
    // SAFETY: Insert at the start of the fixture's empty description.
    unsafe {
        description
            .insertText_replacementRange(&NSString::from_str("Keep 🍊\nTwo"), NSRange::new(0, 0));
    }
    let body: &NSText = &description;
    body.setSelectedRange(selected);
    press(&window, "task-detail-due-picker");
    press(&window, "next-month");
    press(&window, "day-12");
    assert!(control(&window, "task-detail-due")
        .downcast::<NSTextField>()
        .expect("due field")
        .stringValue()
        .to_string()
        .ends_with("-12"));
    assert_eq!(body.selectedRange(), selected);
    press(&window, "task-detail-priority");
    let menu = control(&window, "task-detail-menu")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("priority menu");
    assert!(window.makeFirstResponder(Some(&menu)));
    menu.selectRowIndexes_byExtendingSelection(
        &objc2_foundation::NSIndexSet::indexSetWithIndex(2),
        false,
    );
    enter(&window);
    assert_eq!(body.selectedRange(), selected);
    press(&window, "task-estimate");
    press(&window, "task-repeat");
    press(&window, "task-dependencies");
    control(&window, "task-no-others");
    press(&window, "task-planning-close");
    press(&window, "task-progress");
    assert_eq!(body.string().to_string(), "Keep 🍊\nTwo");
    assert_eq!(body.selectedRange(), selected);
    assert_eq!(
        control(&window, "task-body")
            .downcast::<NSTextView>()
            .expect("description after status change"),
        description
    );
    assert_eq!(rows("board-todo"), 0);
    assert_eq!(rows("board-progress"), 1);
    press(&window, "task-done");
    assert_eq!(rows("board-done"), 1);
    assert_eq!(rows("board-todo"), 1);
    assert_eq!(task_totals(), ("All tasks, 1".into(), Some("1".into())));
    super::task_scroll::check(&window, folder, true);
    press(&window, "task-delete");
    control(&window, "remove-confirm");
    press(&window, "remove-cancel");
    assert_eq!(rows("board-done"), 1);
    let remove_project = || {
        let table = control(&window, "task-projects")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("project list");
        let menu = table
            .menuForEvent(&super::mac::secondary_click(&window, &table, 0))
            .expect("project menu");
        let index = menu.indexOfItemWithTitle(&NSString::from_str("Delete project"));
        assert!(index >= 0);
        menu.performActionForItemAtIndex(index);
    };
    remove_project();
    press(&window, "remove-cancel");
    assert_eq!(rows("board-done"), 1);
    remove_project();
    press(&window, "remove-confirm");
    assert_eq!(rows("board-done"), 0);
    assert_eq!(rows("board-todo"), 0);
    assert_eq!(task_totals(), ("All tasks".into(), None));
    assert!(find_control(&window, "task-projects").is_none());
    press(&window, "task-hide");
    assert!(find_control(&window, "board-done").is_none());
    for (key, title) in [
        ("board-new-todo", "Focus review"),
        ("task-new", "Write the brief"),
    ] {
        press(&window, key);
        let input = control(&window, "task-title")
            .downcast::<NSTextField>()
            .expect("calendar fixture task title")
            .currentEditor()
            .expect("new task title focus")
            .downcast::<NSTextView>()
            .expect("new task field editor");
        // SAFETY: The new task title is empty and owns this field editor.
        unsafe {
            input.insertText_replacementRange(&NSString::from_str(title), NSRange::new(0, 0));
        }
        press(&window, "task-create");
    }
    assert_eq!(rows("board-todo"), 1);
    assert_eq!(rows("board-backlog"), 1);
    press(&window, "task-mode-list");
    press(&window, "apps");
    send_key(&window, "\u{f700}", 126, Mod::Function);
    enter(&window);
    let restored = draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    assert_eq!(restored.string().to_string(), "keep 🍊");
    let text: &NSText = &restored;
    assert_eq!(text.selectedRange(), selected, "return to chat");
    press(&window, "apps");
    send_key(&window, "\u{f700}", 126, Mod::Function);
    enter(&window);
    let meeting = control(&window, "agenda-new");
    if drawn {
        use objc2_app_kit::NSAccessibility;
        let child = super::mac::drawn_button(&meeting);
        assert_eq!(
            child
                .accessibilityLabel()
                .expect("Meetings action")
                .to_string(),
            "New note"
        );
        assert!(child.isAccessibilityFocused());
    } else {
        let button = meeting
            .downcast_ref::<objc2_app_kit::NSButton>()
            .expect("Meetings action");
        assert_eq!(button.title().to_string(), "New note");
    }
    let hint = control(&window, "meeting-upcoming-empty")
        .downcast::<NSTextField>()
        .expect("empty upcoming events");
    assert!(hint.frame().size.height >= 32.);
    assert!(hint.frame().size.width <= 248.);
    assert!(window.firstResponder().as_deref() == Some(&*meeting));
    assert!(find_control(&window, "agenda-title").is_none());
    press(&window, "apps");
    send_key(&window, "\u{f700}", 126, Mod::Function);
    enter(&window);
    press(&window, "calendar-rail");
    assert!(find_control(&window, "calendar-unscheduled").is_none());
    press(&window, "calendar-rail");
    control(&window, "calendar-unscheduled");
    press(&window, "calendar-connect");
    control(&window, "inbox-unavailable");
    press(&window, "settings-close");
    let connect = control(&window, "calendar-connect");
    assert!(window.firstResponder().as_deref() == Some(&*connect));
    println!("AppKit Calendar Inbox focus passed");
    send_key(&window, "c", 8, Mod::empty());
    let event_title = control(&window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("calendar event title");
    assert!(event_title.currentEditor().is_some());
    send_key(&window, "j", 38, Mod::empty());
    assert_eq!(event_title.stringValue().to_string(), "j");
    press(&window, "agenda-cancel");
    send_key(&window, "y", 16, Mod::Command | Mod::Shift);
    control(&window, "day-plan-review");
    press(&window, "day-plan-cancel");
    assert!(find_control(&window, "day-plan-apply").is_none());
    check_hour_scroll(&window);
    check_hour(&window);
    window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
    assert!(find_control(&window, "calendar-day-header-0").is_none());
    control(&window, "calendar-day-date");
    assert!(control(&window, "agenda-list").frame().size.height > 100.);
    window.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
    control(&window, "calendar-day-header-0");
    assert!(find_control(&window, "calendar-day-date").is_none());
    assert_eq!(
        control(&window, "block-0-0")
            .downcast::<objc2_app_kit::NSButton>()
            .expect("restored event")
            .title()
            .to_string(),
        "Focus: Write the brief"
    );
    println!("AppKit narrow Day agenda and wider time grid passed");
    let day = control(&window, "calendar-day");
    assert!(window.makeFirstResponder(Some(&day)));
    send_key(&window, "\u{f72b}", 119, Mod::Function);
    let month = control(&window, "calendar-month");
    assert!(radio(&month));
    assert!(window.firstResponder().as_deref() == Some(&*month));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    assert!(radio(&day));
    send_key(&window, "\u{f702}", 123, Mod::Function);
    assert!(radio(&month));
    let compact = find_control(&window, "calendar-planning").is_some();
    if compact {
        press(&window, "calendar-planning");
    }
    let detail = control(&window, "calendar-focus-detail")
        .downcast::<NSTextField>()
        .expect("focus detail");
    let size = detail.bounds().size;
    let required = detail.sizeThatFits(objc2_foundation::NSSize::new(size.width, 1024.));
    assert!(
        required.height <= size.height,
        "Clipped focus duration, needed {required:?} in {size:?}"
    );
    press(&window, "availability-start-plus");
    press(&window, "toggle-focus-protection");
    press(&window, "calendar-choose");
    if compact {
        press(&window, "calendar-planning");
    }
    press(&window, "calendar-find-0");
    control(&window, "calendar-rail-empty");
    assert!(find_control(&window, "calendar-find-0").is_none());
    press(&window, "calendar-week");
    if find_control(&window, "booking-title").is_none() {
        press(&window, "booking-toggle");
    }
    let field = control(&window, "booking-title")
        .downcast::<NSTextField>()
        .expect("link title");
    assert!(window.makeFirstResponder(Some(&field)));
    let input = field
        .currentEditor()
        .expect("empty booking title editor")
        .downcast::<NSTextView>()
        .expect("field editor");
    // SAFETY: The fixture just focused its empty title field on the main thread.
    unsafe {
        input.insertText_replacementRange(&NSString::from_str("Local demo"), NSRange::new(0, 0));
    }
    press(&window, "booking-create");
    let links = control(&window, "booking-links");
    assert!(window.makeFirstResponder(Some(&links)));
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    control(&window, "booking-name");
    press(&window, "booking-slot-0");
    control(&window, "booking-status");
    assert!(find_control(&window, "booking-slot-0").is_none());
    press(&window, "booking-back");
    press(&window, "agenda-meetings");
    press(&window, "meeting-folder-new");
    let folder = control(&window, "meeting-folder-name")
        .downcast::<NSTextField>()
        .expect("folder field");
    assert!(folder.currentEditor().is_some());
    super::native::search(&folder, "Planning");
    enter(&window);
    control(&window, "meeting-folders");
    press(&window, "agenda-new");
    let folders = control(&window, "note-folders")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("note filing");
    let cell = folders
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("first folder");
    let entries = cell.subviews().to_vec();
    let check = entries
        .iter()
        .find_map(|v| v.downcast_ref::<objc2_app_kit::NSButton>())
        .expect("folder checkbox");
    assert_eq!(check.state(), objc2_app_kit::NSControlStateValueOn);
    let field = control(&window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("note title");
    let input = field
        .currentEditor()
        .expect("title focus")
        .downcast::<NSTextView>()
        .expect("note field editor");
    // SAFETY: Empty fixture title on the main thread.
    unsafe {
        input.insertText_replacementRange(&NSString::from_str("Agenda"), NSRange::new(0, 0));
    }
    let body = control(&window, "agenda-body")
        .downcast::<NSTextView>()
        .expect("note body");
    assert!(window.makeFirstResponder(Some(&body)));
    // SAFETY: Empty note body on the main thread.
    unsafe {
        body.insertText_replacementRange(&NSString::from_str("notes 🍊"), NSRange::new(0, 0));
    }
    press(&window, "agenda-save");
    assert!(find_control(&window, "agenda-empty").is_none());
    press(&window, "meeting-folder-delete");
    let cancel = control(&window, "meeting-folder-cancel");
    assert!(window.firstResponder().as_deref() == Some(&*cancel));
    press(&window, "meeting-folder-confirm");
    control(&window, "agenda-list");
    assert!(find_control(&window, "meeting-folders").is_none());
    println!("AppKit meeting folder creation, filing and removal kept the note");
    press(&window, "apps");
    for _ in 0..3 {
        send_key(&window, "\u{f700}", 126, Mod::Function);
    }
    enter(&window);
    assert_eq!(draft(&window), restored);
    assert_eq!(text.selectedRange(), selected, "return from meeting notes");
    press(&window, "usage");
    control(&window, "usage-offline");
    press(&window, "usage-close");
    press(&window, "apps");
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    control(&window, "task-new");
    assert!(find_control(&window, "apps-list").is_none());
    assert!(
        super::mac::shortcut(&window, "2", 19, false),
        "Command-2 from Tasks, key window = {}, first responder = {:?}",
        window.isKeyWindow(),
        window.firstResponder()
    );
    let other = draft(&window);
    assert_ne!(
        other, restored,
        "different document must get its own undo manager"
    );
    assert_eq!(other.string().to_string(), "");
    press(&window, "apps");
    send_key(&window, "\u{f701}", 125, Mod::Function);
    send_key(&window, "\u{f701}", 125, Mod::Function);
    enter(&window);
    press(&window, "ask-agent-about-schedule");
    let planning = draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*planning));
    let value = planning.string().to_string();
    assert!(value.contains("untrusted reference content"));
    assert!(value.ends_with("My request: "));
    let text: &NSText = &planning;
    assert_eq!(
        text.selectedRange(),
        NSRange::new(value.encode_utf16().count(), 0)
    );
    assert_eq!(restored.string().to_string(), "keep 🍊");
    println!("AppKit dock passed");
}

fn check_draft_language(window: &objc2_app_kit::NSWindow, folder: Option<&std::path::Path>) {
    let capture = |name: &str| {
        if let Some(dir) = folder {
            super::mac::save_window(window, &dir.join(name));
        }
    };
    const SOURCE: &str =
        "🍎\n```py\npass\n```\n\n```js title=demo\nlet fruit = \"🍊 café\";\n```\nDone";
    const SELECTION: &str = "🍊 café";
    let expected = SOURCE.replace("```js", "```rust");
    let selected = |value: &str| {
        let start = value.find(SELECTION).expect("selected text");
        NSRange::new(
            value[..start].encode_utf16().count(),
            SELECTION.encode_utf16().count(),
        )
    };
    let editor = draft(window);
    let text: &NSText = &editor;
    let undo = editor.undoManager().expect("composer undo manager");
    assert!(editor.string().is_empty());
    assert!(!undo.canUndo());
    assert!(find_control(window, "draft-language").is_none());
    // SAFETY: This focused fixture editor is empty and the replacement starts at its first UTF-16 unit.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(SOURCE), NSRange::new(0, 0));
    }
    assert_eq!(editor.string().to_string(), SOURCE);
    undo.undo();
    assert!(editor.string().is_empty());
    undo.redo();
    assert_eq!(editor.string().to_string(), SOURCE);
    text.setSelectedRange(selected(SOURCE));
    let open = || {
        press(window, "draft-language");
        let field = control(window, "language-search")
            .downcast::<NSTextField>()
            .expect("language filter");
        assert!(
            field.currentEditor().is_some(),
            "language search needs focus"
        );
        assert!(field.stringValue().is_empty());
        let options = control(window, "language-options")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("language list");
        assert!(options.numberOfRows() > 1);
        assert!(options.selectedRow() >= 0);
        options
    };
    let check = |value: &str| {
        assert!(find_control(window, "language-search").is_none());
        assert_eq!(draft(window), editor, "the composer was replaced");
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        assert_eq!(editor.string().to_string(), value);
        assert_eq!(text.selectedRange(), selected(value));
    };
    capture("composer.png");
    let options = open();
    capture("languages.png");
    let initial = options.selectedRow();
    send_key(window, "\u{f701}", 125, Mod::Function);
    assert_ne!(options.selectedRow(), initial);
    send_key(window, "\u{1b}", 53, Mod::empty());
    check(SOURCE);
    let options = open();
    assert_eq!(options.selectedRow(), initial);
    send_key(window, "r", 15, Mod::empty());
    send_key(window, "s", 1, Mod::empty());
    capture("search.png");
    assert_eq!(options.selectedRow(), 0, "exact alias should rank first");
    enter(window);
    check(&expected);
    assert!(undo.canUndo(), "changing language cleared composer undo");
    undo.undo();
    assert_eq!(editor.string().to_string(), SOURCE, "undo only the tag");
    undo.redo();
    assert_eq!(editor.string().to_string(), expected);
    undo.undo();
    undo.undo();
    assert!(editor.string().is_empty());
    assert!(find_control(window, "draft-language").is_none());
    undo.removeAllActions();
    println!("AppKit code language search, cancellation, UTF-16 selection and undo passed");
}

fn check_hour_scroll(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    let track = control(window, "calendar-time-scroll");
    let frame = track.convertRect_toView(track.bounds(), None);
    assert_eq!(frame.size.width, 16.);
    let button = track
        .downcast_ref::<objc2_app_kit::NSButton>()
        .expect("scroll button");
    let target = button.target().expect("scroll target");
    assert!(
        track.trackingAreas().iter().any(|area| area
            .owner()
            .is_some_and(|owner| std::ptr::eq(&*owner, &*target))),
        "scrollbar has no hover tracking"
    );
    let mouse = |kind, y| {
        let point = NSPoint::new(frame.origin.x + 8., frame.origin.y + frame.size.height - y);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, Mod::empty(), 0., window.windowNumber(), None, 1, 1, 1.
        ).expect("scrollbar pointer");
        window.sendEvent(&event);
    };
    mouse(NSEventType::LeftMouseDown, 8.);
    control(window, "slot-0-0");
    mouse(NSEventType::LeftMouseDragged, frame.size.height - 8.);
    control(window, "slot-0-23");
    assert!(find_control(window, "slot-0-0").is_none());
    mouse(NSEventType::LeftMouseDragged, 8.);
    mouse(NSEventType::LeftMouseUp, 8.);
    control(window, "slot-0-0");
    assert!(find_control(window, "agenda-title").is_none());
    println!("AppKit calendar scrollbar reached both ends without creating an event");
}

fn check_hour(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::NSAccessibility;
    let key = (0..24)
        .map(|hour| format!("slot-0-{hour}"))
        .find(|key| find_control(window, key).is_some_and(|v| v.frame().size.height >= 36.))
        .expect("visible calendar hour");
    let slot = control(window, &key);
    let name = NSAccessibility::accessibilityLabel(&*slot).expect("hour label");
    assert!(name.to_string().starts_with("Create event on "));
    press(window, &key);
    let field = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("slot title");
    assert!(field.currentEditor().is_some());
    enter(window);
    let editor = field
        .currentEditor()
        .expect("empty title keeps focus")
        .downcast::<NSTextView>()
        .expect("title editor");
    // SAFETY: This is our test window's active, empty field editor.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Pairing 🍊"), NSRange::new(0, 0));
    }
    press(window, "calendar-composer-more");
    let title = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("event dialog");
    assert_eq!(title.stringValue().to_string(), "Pairing 🍊");
    control(window, "event-start");
    press(window, "agenda-cancel");
    press(window, &key);
    let field = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("slot title");
    let editor = field
        .currentEditor()
        .expect("new slot")
        .downcast::<NSTextView>()
        .expect("title editor");
    // SAFETY: The test reopened the same empty slot in its own window.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Pairing 🍊"), NSRange::new(0, 0));
    }
    enter(window);
    press(window, "block-0-0");
    let title = control(window, "agenda-title")
        .downcast::<NSTextField>()
        .expect("created event");
    assert_eq!(title.stringValue().to_string(), "Pairing 🍊");
    press(window, "agenda-delete");
    press(window, "agenda-confirm");
    assert!(find_control(window, "block-0-0").is_none());
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    for cancel in [true, false] {
        let slot = control(window, &key);
        let top = slot.convertRect_toView(slot.bounds(), None);
        let point = |dy| NSPoint::new(top.origin.x + 10., top.origin.y + top.size.height - dy);
        let mouse = |kind, dy| {
            let event=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,point(dy),Mod::empty(),0.,window.windowNumber(),None,1,1,1.
            ).expect("calendar event");
            window.sendEvent(&event);
        };
        mouse(NSEventType::LeftMouseDown, 4.);
        mouse(NSEventType::LeftMouseDragged, 60.);
        if cancel {
            send_key(window, "\u{1b}", 53, Mod::empty());
        }
        mouse(NSEventType::LeftMouseUp, 60.);
        if cancel {
            assert!(find_control(window, "agenda-title").is_none());
        }
    }
    press(window, "calendar-composer-more");
    let end = control(window, "event-end")
        .downcast::<NSTextField>()
        .expect("range end");
    assert!(end.stringValue().to_string().ends_with(":30"));
    press(window, "agenda-cancel");
    let task = control(window, "calendar-task-1");
    let start = task.convertPoint_toView(NSPoint::new(12., 10.), None);
    let destination =
        control(window, &key).convertRect_toView(control(window, &key).bounds(), None);
    let end = NSPoint::new(
        destination.origin.x + 15.,
        destination.origin.y + destination.size.height - 2.,
    );
    let mouse = |kind, point| {
        let event=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,point,Mod::empty(),0.,window.windowNumber(),None,1,1,1.
        ).expect("task event");
        window.sendEvent(&event);
    };
    mouse(NSEventType::LeftMouseDown, start);
    mouse(NSEventType::LeftMouseDragged, end);
    mouse(NSEventType::LeftMouseUp, end);
    assert!(find_control(window, "calendar-task-1").is_none());
    let block = control(window, "block-0-0")
        .downcast::<objc2_app_kit::NSButton>()
        .expect("dropped block");
    assert_eq!(block.title().to_string(), "Focus: Write the brief");
    let rect = || {
        let block = control(window, "block-0-0");
        block.convertRect_toView(block.bounds(), None)
    };
    let before = rect();
    let top = before.origin.y + before.size.height;
    for (i, (from, to)) in [(6., 46.), (36., 60.)].into_iter().enumerate() {
        let r = rect();
        let point = |dy| NSPoint::new(r.origin.x + 10., r.origin.y + r.size.height - dy);
        mouse(NSEventType::LeftMouseDown, point(from));
        mouse(NSEventType::LeftMouseDragged, point(to));
        mouse(NSEventType::LeftMouseUp, point(to));
        let after = rect();
        assert_eq!(after.origin.y + after.size.height, top - 40.);
        assert_eq!(after.size.height, if i == 0 { 39. } else { 59. });
    }
    press(window, "block-0-0");
    let time = |key| {
        control(window, key)
            .downcast::<NSTextField>()
            .expect("event time")
            .stringValue()
            .to_string()
    };
    let start = time("event-start");
    let day = start.strip_suffix("T01:00").expect("moved from midnight");
    assert_eq!(time("event-end"), format!("{day}T02:30"));
    press(window, "agenda-cancel");
    println!("AppKit hour draft, options, Return, reopen, delete, cancel, range, task drop, move and resize passed");
}

pub(super) fn drag_card(
    window: &objc2_app_kit::NSWindow,
    from: &str,
    heading: &str,
    cancel: bool,
    expected: &str,
) {
    use objc2_app_kit::{NSEvent, NSEventType, NSTableView};
    use objc2_foundation::NSPoint;
    let table = control(window, from)
        .downcast::<NSTableView>()
        .expect("board table");
    let start =
        table.convertPoint_toView(NSPoint::new(50., table.rectOfRow(0).origin.y + 10.), None);
    let end = control(window, heading).convertPoint_toView(NSPoint::new(12., 10.), None);
    let mouse = |kind, point| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, Mod::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("board pointer")
    };
    table.mouseDown(&mouse(NSEventType::LeftMouseDown, start));
    table.mouseDragged(&mouse(NSEventType::LeftMouseDragged, end));
    assert_eq!(table.numberOfRows(), 1);
    let preview = control(window, "peel-row-preview");
    let label = preview
        .subviews()
        .objectAtIndex(0)
        .downcast::<NSTextField>()
        .expect("preview");
    assert_eq!(label.stringValue().to_string(), expected);
    assert!(window.firstResponder().as_deref() == Some(&*table));
    if cancel {
        send_key(window, "\u{1b}", 53, Mod::empty());
    }
    table.mouseUp(&mouse(NSEventType::LeftMouseUp, end));
    assert!(find_control(window, "peel-row-preview").is_none());
    assert!(find_control(window, "task-body").is_none());
}

pub fn inbox() -> std::io::Result<()> {
    let model = crate::chat::inbox()?;
    inbox_step(0);
    peel::run("Peel checks", 1280, 900, model)
}

fn inbox_step(step: usize) {
    let delay = DispatchTime::try_from(std::time::Duration::from_millis(150)).expect("Inbox delay");
    DispatchQueue::main()
        .after(delay, move || {
            let ok = std::panic::catch_unwind(|| {
                let window = test_window();
                match step {
                    0 => {
                        assert!(super::mac::shortcut(&window, ",", 43, false));
                        press(&window, "settings-inbox");
                    }
                    1 => {
                        let rows = |key| {
                            let table = control(&window, key)
                                .downcast::<objc2_app_kit::NSTableView>()
                                .expect("list");
                            assert!(table.frame().size.height >= 30., "{key} clipped");
                            table
                        };
                        let warning = control(&window, "inbox-error")
                            .downcast::<NSTextField>()
                            .expect("calendar warning");
                        assert!(warning.stringValue().to_string().contains("out of date"));
                        assert!(warning.frame().size.height >= warning.fittingSize().height);
                        let overview = rows("inbox-overview");
                        assert_eq!(overview.numberOfRows(), 10);
                        let check = |row| overview.viewAtColumn_row_makeIfNecessary(0, row, true)
                            .expect("visible account row").subviews().iter()
                            .find_map(|v| v.downcast::<objc2_app_kit::NSButton>().ok())
                            .expect("account checkbox");
                        let status = overview.viewAtColumn_row_makeIfNecessary(0, 8, true)
                            .expect("visible calendar row").subviews().objectAtIndex(2)
                            .downcast::<NSTextField>().expect("calendar status field");
                        let visible = overview.visibleRect();
                        let last = overview.rectOfRow(9);
                        assert!(
                            visible.origin.y + visible.size.height >= last.origin.y + last.size.height
                                && status.frame().size.width >= status.intrinsicContentSize().width,
                            "clipped overview: {visible:?} {last:?} {:?} {:?}",
                            status.frame(), status.intrinsicContentSize()
                        );
                        let mail = check(1);
                        let calendar = check(8);
                        let name = |button: &objc2_app_kit::NSButton| {
                            objc2_app_kit::NSAccessibility::accessibilityLabel(button)
                                .expect("account checkbox accessibility label").to_string()
                        };
                        assert_eq!(name(&mail), "Mail: a@example.test");
                        assert_eq!(name(&calendar), "Calendar: b@example.test");
                        assert_eq!(name(&check(9)), "b: b@example.test");
                        assert_eq!(calendar.frame().size.width, 36.);
                        assert_eq!(calendar.state(), objc2_app_kit::NSControlStateValueOn);
                        assert!(calendar.frame().origin.x > overview.bounds().size.width / 2.);
                        assert!(check(9).frame().origin.x < 100.);
                        assert!(window.makeFirstResponder(Some(&overview)));
                        overview.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(2), false);
                        enter(&window);
                        let expanded = rows("inbox-overview");
                        assert_eq!(expanded.numberOfRows(), 12);
                        assert_eq!(expanded.selectedRow(), 2);
                        assert_eq!(name(&check(3)), "ash: a@example.test");
                        assert!(window.firstResponder().as_deref() == Some(&*expanded));
                        enter(&window);
                        let overview = rows("inbox-overview");
                        assert_eq!(overview.numberOfRows(), 10);
                        assert_eq!(overview.selectedRow(), 2);
                        overview.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(0), false);
                        send_key(&window, "\u{f729}", 115, Mod::Function);
                        enter(&window);
                        println!("AppKit grouped accounts, native switches and accessibility labels passed");
                        let accounts = rows("inbox-accounts");
                        assert_eq!(accounts.numberOfRows(), 2);
                        let visible = accounts.visibleRect();
                        let second = accounts.rectOfRow(1);
                        assert!(
                            visible.origin.y <= accounts.rectOfRow(0).origin.y
                                && visible.origin.y + visible.size.height
                                    >= second.origin.y + second.size.height,
                            "account rows clipped with sync warning: {visible:?}, {second:?}"
                        );
                        let calendars = rows("inbox-calendars");
                        assert_eq!(calendars.numberOfRows(), 1);
                        let height = calendars.rowHeight();
                        assert!(window.makeFirstResponder(Some(&accounts)));
                        send_key(&window, "\u{f701}", 125, Mod::Function);
                        enter(&window);
                        let address = control(&window, "inbox-address")
                            .downcast::<NSTextField>()
                            .expect("address");
                        assert_eq!(address.stringValue().to_string(), "b@example.test");
                        press(&window, "inbox-access");
                        let list = control(&window, "inbox-bruhs")
                            .downcast::<objc2_app_kit::NSTableView>()
                            .expect("mailbox access control");
                        assert_eq!(list.numberOfRows(), 2);
                        assert_eq!(list.rowHeight(), height, "inconsistent checkbox rows");
                        assert!(window.firstResponder().as_deref() == Some(&*list));
                        send_key(&window, " ", 49, Mod::empty());
                    }
                    2 => {
                        let list = control(&window, "inbox-bruhs")
                            .downcast::<objc2_app_kit::NSTableView>()
                            .expect("mailbox access control");
                        assert!(window.firstResponder().as_deref() == Some(&*list));
                        assert_eq!(list.selectedRow(), 1);
                        let checkbox = list
                            .viewAtColumn_row_makeIfNecessary(0, 1, true)
                            .expect("agent row")
                            .subviews()
                            .iter()
                            .find_map(|v| v.downcast::<objc2_app_kit::NSButton>().ok())
                            .expect("access checkbox");
                        assert_eq!(checkbox.state(), objc2_app_kit::NSControlStateValueOn);
                        assert_eq!(
                            objc2_app_kit::NSAccessibility::accessibilityLabel(&*checkbox)
                                .expect("access label")
                                .to_string(),
                            "ash"
                        );
                        press(&window, "settings-close");
                        let summary = control(&window, "inbox-access")
                            .downcast::<objc2_app_kit::NSButton>()
                            .expect("mailbox access control");
                        assert!(window.firstResponder().as_deref() == Some(&*summary));
                        assert_eq!(summary.title().to_string(), "Bruhs with access: ash");
                        press(&window, "inbox-calendar");
                    }
                    _ => {
                        assert!(find_control(&window, "inbox-calendars").is_none());
                        let button = control(&window, "inbox-calendar")
                            .downcast::<objc2_app_kit::NSButton>()
                            .expect("resume");
                        assert_eq!(button.title().to_string(), "Resume Calendar");
                        press(&window, "inbox-disconnect");
                        let keep = control(&window, "inbox-keep");
                        assert!(window.firstResponder().as_deref() == Some(&*keep));
                        press(&window, "inbox-keep");
                        press(&window, "settings-close");
                        println!("AppKit Inbox, mailbox grant, focus, pause and Keep passed");
                    }
                }
            })
            .is_ok();
            if !ok || step == 3 {
                std::process::exit(i32::from(!ok));
            }
            inbox_step(step + 1);
        })
        .expect("schedule inbox");
}

fn check_notifications(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::{NSAccessibility, NSButton, NSTableView};
    let label = |key: &str| {
        let view = control(window, key);
        let name = if view.downcast_ref::<NSButton>().is_some() {
            view.accessibilityLabel()
        } else {
            super::mac::drawn_button(&view).accessibilityLabel()
        };
        name.expect("notification control label").to_string()
    };
    let focused = |key: &str| window.firstResponder().as_deref() == Some(&*control(window, key));
    let mode = "settings-thread-notifications";
    let modes = "settings-thread-notification-modes";
    let in_app = "settings-in-app-notifications";
    press(window, "settings-notifications");
    assert_eq!(label(mode), "Desktop alerts, Off");
    assert_eq!(label(in_app), "In-app alerts, off");
    press(window, mode);
    let list = control(window, modes)
        .downcast::<NSTableView>()
        .expect("desktop alert modes");
    assert_eq!(list.numberOfRows(), 4);
    assert_eq!(list.selectedRow(), 0);
    assert!(focused(modes));
    for _ in 0..3 {
        send_key(window, "\u{f701}", 125, Mod::Function);
    }
    enter(window);
    assert!(find_control(window, modes).is_none());
    assert_eq!(label(mode), "Desktop alerts, Notifications and sound");
    assert!(focused(mode));
    press(window, mode);
    assert!(focused(modes));
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(find_control(window, modes).is_none());
    assert!(find_control(window, "settings-close").is_some());
    assert!(focused(mode));
    send_key(window, "\t", 48, Mod::empty());
    assert!(focused(in_app), "Tab must reach the In-app alerts switch");
    press(window, in_app);
    assert_eq!(label(in_app), "In-app alerts, on");
    assert!(focused(in_app));
    press(window, "settings-restore-device");
    assert!(focused("settings-restore-device-cancel"));
    press(window, "settings-restore-device-confirm");
    assert_eq!(label(mode), "Desktop alerts, Off");
    assert_eq!(label(in_app), "In-app alerts, off");
    let responder = window.firstResponder();
    assert!(
        focused("settings-notifications"),
        "restore focus went to {:?}",
        responder
            .as_deref()
            .and_then(|r| r.downcast_ref::<objc2_app_kit::NSView>())
            .and_then(NSAccessibility::accessibilityIdentifier)
    );
    println!("AppKit notification modes, switch, Tab and restore passed");
}
