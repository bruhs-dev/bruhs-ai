use objc2::{msg_send, rc::Retained, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEvent, NSEventModifierFlags, NSEventType, NSMenu,
    NSMenuDidBeginTrackingNotification, NSTableView, NSTextField, NSTextInputClient,
    NSUserInterfaceItemIdentification, NSView, NSWindow,
};
use objc2_foundation::{
    NSArray, NSDate, NSDefaultRunLoopMode, NSNotification, NSNotificationCenter, NSObject,
    NSObjectNSDelayedPerforming, NSPoint, NSRange, NSRunLoop, NSRunLoopCommonModes, NSString,
};
use std::cell::RefCell;

fn pointer(window: &NSWindow, table: &NSTableView, row: isize) -> Retained<NSEvent> {
    let rect = table.rectOfRow(row);
    let point = table.convertPoint_toView(NSPoint::new(40., rect.origin.y + 10.), None);
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::MouseMoved,
        point,
        NSEventModifierFlags::empty(),
        0.,
        window.windowNumber(),
        None,
        0,
        0,
        0.,
    )
    .expect("pointer event")
}

pub(super) fn hover(window: &NSWindow, table: &NSTableView, row: isize) {
    let moved = pointer(window, table, row);
    // SAFETY: The list handles mouseMoved: on the main thread for this window's event.
    unsafe {
        let _: () = msg_send![table, mouseMoved: &*moved];
    }
}

pub(super) fn leave(window: &NSWindow, table: &NSTableView) {
    let at = pointer(window, table, 0).locationInWindow();
    // SAFETY: A null tracking area user-data pointer is valid for an
    // exit event, and the list handles mouseExited: on the main thread.
    unsafe {
        let left = NSEvent::enterExitEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_trackingNumber_userData(
            NSEventType::MouseExited,
            at,
            NSEventModifierFlags::empty(),
            0.,
            window.windowNumber(),
            None,
            0,
            0,
            std::ptr::null_mut(),
        )
        .expect("exit event");
        let _: () = msg_send![table, mouseExited: &*left];
    }
}

fn visible_button(view: &NSView, key: &str) -> Option<Retained<NSButton>> {
    if view.isHidden() {
        return None;
    }
    let subviews = view.subviews();
    (0..subviews.count()).find_map(|i| {
        let child = subviews.objectAtIndex(i);
        if child.isHidden() {
            return None;
        }
        if child.identifier().is_some_and(|id| id.to_string() == key) {
            return child.downcast::<NSButton>().ok();
        }
        visible_button(&child, key)
    })
}

fn button(table: &NSTableView, row: isize, key: &str) -> Option<Retained<NSButton>> {
    let cell = table.viewAtColumn_row_makeIfNecessary(0, row, false)?;
    visible_button(&cell, key)
}

fn menu_button(table: &NSTableView, row: isize) -> Option<Retained<NSButton>> {
    button(table, row, "peel-row-menu")
}

pub fn menu_open(table: &NSTableView, row: isize) -> bool {
    menu_button(table, row).is_some_and(|button| lit(&button))
}

pub fn revealed(table: &NSTableView, row: isize) -> bool {
    ["peel-row-menu", "snooze", "settle"]
        .into_iter()
        .any(|key| button(table, row, key).is_some())
}

fn lit(button: &NSButton) -> bool {
    button
        .layer()
        .is_some_and(|layer| layer.backgroundColor().is_some())
}

fn label(button: &NSButton) -> String {
    button
        .accessibilityLabel()
        .map(|label| label.to_string())
        .unwrap_or_default()
}

pub fn row_titled(table: &NSTableView, title: &str) -> isize {
    (0..table.numberOfRows())
        .find(|&row| {
            table
                .viewAtColumn_row_makeIfNecessary(0, row, true)
                .is_some_and(|cell| {
                    let subviews = cell.subviews();
                    (0..subviews.count()).any(|i| {
                        subviews
                            .objectAtIndex(i)
                            .downcast::<NSTextField>()
                            .is_ok_and(|field| field.stringValue().to_string() == title)
                    })
                })
        })
        .unwrap_or_else(|| panic!("no row titled {title}"))
}

objc2::define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the picker
    // only handles notifications and delayed selectors on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "PeelProbeMenuPicker"]
    #[ivars = Retained<NSString>]
    struct Picker;

    impl Picker {
        #[unsafe(method(menuBegan:))]
        fn began(&self, note: &NSNotification) {
            let Some(menu) = note.object() else { return };
            // SAFETY: The run loop constant is a process-lifetime string.
            let modes = NSArray::from_slice(&[unsafe { NSRunLoopCommonModes }]);
            // SAFETY: pick: takes the menu this notification names, and the
            // run loop retains both the picker and the menu until it runs.
            unsafe {
                self.performSelector_withObject_afterDelay_inModes(
                    sel!(pick:),
                    Some(&menu),
                    0.,
                    &modes,
                );
            }
        }

        #[unsafe(method(pick:))]
        fn pick(&self, menu: &NSMenu) {
            let index = menu.indexOfItemWithTitle(self.ivars());
            if index >= 0 {
                menu.performActionForItemAtIndex(index);
            }
            menu.cancelTracking();
        }
    }
);

objc2::define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the recorder
    // only handles notifications and delayed selectors on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "PeelProbeMenuRecorder"]
    #[ivars = RefCell<Option<Vec<String>>>]
    struct Recorder;

    impl Recorder {
        #[unsafe(method(menuBegan:))]
        fn began(&self, note: &NSNotification) {
            let Some(menu) = note.object().and_then(|o| o.downcast::<NSMenu>().ok()) else {
                return;
            };
            let titles = (0..menu.numberOfItems())
                .filter_map(|i| menu.itemAtIndex(i))
                .map(|item| {
                    if item.isSeparatorItem() {
                        "-".to_owned()
                    } else {
                        item.title().to_string()
                    }
                })
                .collect();
            self.ivars().replace(Some(titles));
            // SAFETY: The run loop constant is a process-lifetime string.
            let modes = NSArray::from_slice(&[unsafe { NSRunLoopCommonModes }]);
            // SAFETY: close: takes the menu this notification names, and the
            // run loop retains both the recorder and the menu until it runs.
            unsafe {
                self.performSelector_withObject_afterDelay_inModes(
                    sel!(close:),
                    Some(&menu),
                    0.,
                    &modes,
                );
            }
        }

        #[unsafe(method(close:))]
        fn close(&self, menu: &NSMenu) {
            menu.cancelTracking();
        }
    }
);

fn menu_after(window: &NSWindow, key: &str) -> Vec<String> {
    let mtm = MainThreadMarker::new().expect("AppKit main thread");
    let recorder: Retained<Recorder> = {
        let recorder = Recorder::alloc(mtm).set_ivars(RefCell::new(None));
        // SAFETY: Recorder inherits NSObject's designated initializer.
        unsafe { msg_send![super(recorder), init] }
    };
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: The recorder implements menuBegan:, stays alive until the
    // menu closes and is removed before it is released.
    unsafe {
        center.addObserver_selector_name_object(
            &recorder,
            sel!(menuBegan:),
            Some(NSMenuDidBeginTrackingNotification),
            None,
        );
    }
    super::mac::press(window, key);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while recorder.ivars().borrow().is_none() && std::time::Instant::now() < deadline {
        // SAFETY: The default mode constant is a process-lifetime string.
        let mode = unsafe { NSDefaultRunLoopMode };
        NSRunLoop::currentRunLoop()
            .runMode_beforeDate(mode, &NSDate::dateWithTimeIntervalSinceNow(0.05));
    }
    // SAFETY: As above, the observer is removed before release.
    unsafe { center.removeObserver(&recorder) };
    let titles = recorder.ivars().borrow_mut().take();
    titles.unwrap_or_else(|| panic!("{key} opened no menu"))
}

fn escape(window: &NSWindow) {
    super::mac::send_key(window, "\u{1b}", 53, NSEventModifierFlags::empty());
}

fn pick_from_menu(button: &NSButton, title: &str) {
    let mtm = MainThreadMarker::new().expect("AppKit main thread");
    let picker: Retained<Picker> = {
        let picker = Picker::alloc(mtm).set_ivars(NSString::from_str(title));
        // SAFETY: Picker inherits NSObject's designated initializer.
        unsafe { msg_send![super(picker), init] }
    };
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: The picker implements menuBegan:, stays alive for the whole
    // click and is removed before it is released.
    unsafe {
        center.addObserver_selector_name_object(
            &picker,
            sel!(menuBegan:),
            Some(NSMenuDidBeginTrackingNotification),
            None,
        );
        button.performClick(None);
        center.removeObserver(&picker);
    }
}

pub fn check(window: &NSWindow, table: &NSTableView) {
    assert!(
        menu_button(table, 1).is_none(),
        "actions stay hidden until hover"
    );
    hover(window, table, 1);
    let button = menu_button(table, 1).expect("hover reveals the row's menu button");
    assert_eq!(label(&button), "Thread actions");
    assert!(menu_button(table, 2).is_none());
    hover(window, table, 2);
    assert!(menu_button(table, 1).is_none() && menu_button(table, 2).is_some());
    leave(window, table);
    assert!(
        menu_button(table, 2).is_none(),
        "leaving the list hides the actions"
    );
    println!("AppKit thread rows reveal their actions button on hover");
    let mut child = std::process::Command::new(std::env::current_exe().expect("probe binary"))
        .arg("--row-actions")
        .spawn()
        .expect("quick actions probe");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().expect("quick actions probe status") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().expect("stop quick actions probe");
            panic!("quick actions probe timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    assert!(status.success(), "AppKit quick row actions failed");
}

pub fn run() -> std::io::Result<()> {
    let dir = bruhs_os::temp::tempdir()?;
    let path = dir.path().join("row-actions.json");
    let data = serde_json::json!({
        "current_model": "claude-sonnet-4-6",
        "idle_settle_days": 0,
        "sidebar_settled_open": true,
        "threads": [
            {"id":"a","title":"Audit keyboard navigation for the sidebar","project_name":"","model_id":"claude-sonnet-4-6","updated_at_ms":4102444800000_u64,"branch":"peel/sidebar","messages":[
                {"role":"user","content":"Hi"},
                {"role":"assistant","content":"Hello","model":"claude-sonnet-4-6"}
            ]},
            {"id":"f","title":"Short branch","pinned":true,"project_name":"Orchard","project_path":"/orchard","updated_at_ms":4102444500000_u64,"branch":"main","messages":[]},
            {"id":"g","title":"Long branch","project_name":"Release preparation and verification","project_path":"/test","updated_at_ms":4102444400000_u64,"branch":"feature/longer-project-checkout-names","messages":[]},
            {"id":"c","title":"Blank","project_name":"","updated_at_ms":4102444600000_u64,"messages":[]}
        ],
        "active_thread_id": "a"
    });
    std::fs::write(&path, serde_json::to_vec(&data)?)?;
    let model = bruhs_peel::open_snapshot(&path)?;
    drop(dir);
    super::mac::schedule_driver(true, || {
        let result = std::panic::catch_unwind(quick_actions);
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 640, model)
}

fn check_branch(table: &NSTableView, row: isize, project: &str, branch: &str) {
    let cell = table
        .viewAtColumn_row_makeIfNecessary(0, row, true)
        .expect("inactive card");
    let fields = cell.subviews().to_vec();
    let field = |text: &str| {
        fields.iter().find_map(|view| {
            let label = view.downcast_ref::<NSTextField>()?;
            (!label.isHidden() && label.stringValue().to_string() == text).then_some(label)
        })
    };
    let project = field(project).expect("project title");
    assert!(project.isAccessibilityElement());
    let project = project.frame();
    let label = field(branch).expect("inactive branch missing alongside the project");
    assert!(label.isAccessibilityElement());
    let tail = label.frame();
    if label.cell().expect("branch measurement").cellSize().width > tail.size.width {
        assert_ne!(
            label.alignment(),
            objc2_app_kit::NSTextAlignment::Right,
            "truncated branch text must start next to its glyph"
        );
    }
    assert_eq!(project.origin.y, tail.origin.y);
    assert!(tail.size.width > 12. && project.size.width > 12.);
    assert!(tail.size.width <= cell.bounds().size.width * 0.55 + 4.);
    assert!(tail.origin.x + tail.size.width <= cell.bounds().size.width);
    let mark = fields
        .iter()
        .find_map(|view| {
            let icon = view.downcast_ref::<objc2_app_kit::NSImageView>()?;
            let rect = icon.frame();
            (!icon.isHidden()
                && icon.image().is_some()
                && rect.origin.x >= project.origin.x + project.size.width
                && rect.origin.x + rect.size.width <= tail.origin.x)
                .then_some(rect)
        })
        .expect("branch glyph between project and branch");
    assert_eq!(mark.size.width, 12.);
    assert!((mark.origin.y + 6. - project.origin.y - 10.).abs() <= 2.);
}

fn check_branches(window: &NSWindow, table: &NSTableView) {
    let short = row_titled(table, "Short branch");
    let long = row_titled(table, "Long branch");
    let directory = std::env::args_os()
        .skip_while(|s| s != "--capture-rows")
        .nth(1)
        .map(std::path::PathBuf::from);
    let capture = |name| {
        if let Some(dir) = &directory {
            super::mac::save_view(table, &dir.join(name));
        }
    };
    capture("branch-line.png");
    let inspect = || {
        check_branch(table, short, "Orchard", "main");
        check_branch(
            table,
            long,
            "Release preparation and verification",
            "feature/longer-project-checkout-names",
        );
    };
    inspect();
    hover(window, table, long);
    assert!(revealed(table, long));
    inspect();
    leave(window, table);
    let column = table.tableColumns().objectAtIndex(0);
    let width = column.width();
    column.setWidth(180.);
    table.reloadData();
    assert!(column.width() < width);
    inspect();
    capture("branch-narrow.png");
    column.setWidth(width);
    table.reloadData();
    inspect();
    let click = |index| {
        let point = pointer(window, table, index).locationInWindow();
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("click row")
        };
        table.mouseDown(&event(NSEventType::LeftMouseDown));
        table.mouseUp(&event(NSEventType::LeftMouseUp));
        window.displayIfNeeded();
    };
    let active = row_titled(table, "Audit keyboard navigation for the sidebar");
    let compact = table.rectOfRow(short).size.height;
    click(short);
    assert_eq!(table.rectOfRow(short).size.height, compact + 20.);
    check_branch(table, active, "No project", "peel/sidebar");
    capture("branch-selected.png");
    click(active);
    assert_eq!(table.rectOfRow(short).size.height, compact);
    inspect();
    println!("AppKit inactive branches, pin, hover, narrow layout and thread switching passed");
}

fn quick_actions() {
    let window = super::mac::test_window();
    let table = super::mac::control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("thread list");
    check_branches(&window, &table);
    let asked = row_titled(&table, "Audit keyboard navigation for the sidebar");
    assert!(!revealed(&table, asked), "actions stay hidden until hover");
    hover(&window, &table, asked);
    let snooze = button(&table, asked, "snooze").expect("hover reveals Snooze");
    let settle = button(&table, asked, "settle").expect("hover reveals Settle");
    assert_eq!(
        label(&snooze),
        "Snooze Audit keyboard navigation for the sidebar"
    );
    assert_eq!(
        label(&settle),
        "Settle Audit keyboard navigation for the sidebar"
    );
    let card = table
        .viewAtColumn_row_makeIfNecessary(0, asked, true)
        .expect("conversation card");
    let branch = card
        .subviews()
        .to_vec()
        .into_iter()
        .find_map(|v| {
            let label = v.downcast::<NSTextField>().ok()?;
            (!label.isHidden() && label.stringValue().to_string() == "peel/sidebar")
                .then_some(label)
        })
        .expect("active branch in the model footer");
    assert!(branch.isAccessibilityElement());
    let title = card
        .subviews()
        .objectAtIndex(0)
        .downcast::<NSTextField>()
        .expect("thread title");
    let title_rect = title.convertRect_toView(title.bounds(), None);
    let snooze_rect = snooze.convertRect_toView(snooze.bounds(), None);
    assert!(
        title_rect.origin.x + title_rect.size.width <= snooze_rect.origin.x,
        "hovered title overlaps the quick actions: {title_rect:?}, {snooze_rect:?}"
    );
    assert!(!lit(&snooze) && !lit(&settle));
    assert!(
        menu_button(&table, asked).is_none(),
        "quick actions replace the menu button"
    );
    // SAFETY: The sender is optional and this button belongs to our test window.
    unsafe { snooze.performClick(None) };
    let options = super::mac::control(&window, "snooze-options");
    let snooze = button(&table, asked, "snooze").expect("Snooze stays while its picker is up");
    let settle = button(&table, asked, "settle").expect("Settle stays beside it");
    assert!(lit(&snooze), "the picker's quick action stays lit");
    assert!(!lit(&settle));
    assert!(menu_button(&table, asked).is_none());
    assert!(
        super::mac::find_control(&window, "snooze-back").is_none()
            && super::mac::find_control(&window, "snooze-close").is_none(),
        "a quick picker opens straight on the wake times"
    );
    let pressed = snooze.convertRect_toView(snooze.bounds(), None);
    let list = options.convertRect_toView(options.bounds(), None);
    assert!(
        (list.origin.x - pressed.origin.x).abs() <= 8.
            && (list.origin.y + list.size.height - pressed.origin.y).abs() <= 12.,
        "the picker hangs from the Snooze button: list {list:?}, button {pressed:?}"
    );
    let blank = row_titled(&table, "Blank");
    hover(&window, &table, blank);
    assert!(
        !revealed(&table, blank),
        "rows under the picker's backdrop ignore the pointer"
    );
    escape(&window);
    leave(&window, &table);
    assert!(
        !revealed(&table, asked),
        "closing the picker releases the row"
    );

    let blank = row_titled(&table, "Blank");
    hover(&window, &table, blank);
    assert!(
        button(&table, blank, "snooze").is_none(),
        "a thread without work keeps its menu"
    );
    let menu = menu_button(&table, blank).expect("hover reveals the menu button");
    pick_from_menu(&menu, "Snooze");
    super::mac::control(&window, "snooze-options");
    let menu = menu_button(&table, blank).expect("the menu button stays while Snooze is up");
    assert!(lit(&menu), "the menu button stays open");
    let back = super::mac::control(&window, "snooze-back");
    assert_eq!(
        back.accessibilityLabel().map(|l| l.to_string()).as_deref(),
        Some("Back to thread actions")
    );
    let titles = menu_after(&window, "snooze-back");
    assert_eq!(
        titles,
        [
            "Pin",
            "Settle",
            "Snooze",
            "-",
            "Rename",
            "-",
            "Archive thread",
            "Delete thread"
        ],
        "Back reopens the thread's menu with its groups"
    );
    assert!(super::mac::find_control(&window, "snooze-options").is_none());
    leave(&window, &table);
    assert!(!revealed(&table, blank));

    let editor = super::mac::draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    // SAFETY: The main thread owns this fixture's empty composer.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Unsent 🍊"), NSRange::new(0, 0))
    };
    let event = super::mac::secondary_click(&window, &table, asked);
    let menu = table.menuForEvent(&event).expect("open thread menu");
    let discard = menu.indexOfItemWithTitle(&NSString::from_str("Discard draft"));
    assert_eq!(discard, 5, "Discard draft follows Rename");
    menu.performActionForItemAtIndex(discard);
    assert_eq!(super::mac::draft(&window).string().to_string(), "");
    super::mac::press(&window, "undo-shelf");
    assert_eq!(super::mac::draft(&window).string().to_string(), "Unsent 🍊");

    let blank = row_titled(&table, "Blank");
    let event = super::mac::secondary_click(&window, &table, blank);
    let menu = table.menuForEvent(&event).expect("thread menu");
    let count = table.numberOfRows();
    let delete = menu.indexOfItemWithTitle(&NSString::from_str("Delete thread"));
    assert_eq!(delete, menu.numberOfItems() - 1, "Delete comes last");
    menu.performActionForItemAtIndex(delete);
    let cancel = super::mac::control(&window, "thread-delete-cancel");
    assert!(window.firstResponder().as_deref() == Some(&*cancel));
    hover(&window, &table, asked);
    assert!(
        !revealed(&table, asked),
        "the confirmation's backdrop covers the rows"
    );
    escape(&window);
    assert_eq!(table.numberOfRows(), count, "Escape keeps the thread");
    let menu = table.menuForEvent(&event).expect("thread menu");
    menu.performActionForItemAtIndex(delete);
    super::mac::press(&window, "thread-delete-confirm");
    assert_eq!(table.numberOfRows(), count - 1, "Delete removes the thread");
    leave(&window, &table);

    hover(&window, &table, asked);
    let settle = button(&table, asked, "settle").expect("hover reveals Settle again");
    // SAFETY: As above, for the Settle button.
    unsafe { settle.performClick(None) };
    let asked = row_titled(&table, "Audit keyboard navigation for the sidebar");
    let event = super::mac::secondary_click(&window, &table, asked);
    let menu = table.menuForEvent(&event).expect("settled thread menu");
    assert!(
        menu.indexOfItemWithTitle(&NSString::from_str("Unsettle")) >= 0,
        "Settle moves the thread to Settled"
    );
    leave(&window, &table);
    assert!(!revealed(&table, asked));
    println!(
        "AppKit quick Snooze and Settle act on hovered threads and stay lit while Snooze is open"
    );
    println!(
        "AppKit thread menu groups, Back, Discard draft with Undo and confirmed Delete passed"
    );
}
