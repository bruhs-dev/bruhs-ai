use super::mac::{control, save_window, schedule_driver, send_key, test_window};
use objc2::{msg_send, rc::Retained};
use objc2_app_kit::*;
use objc2_foundation::{NSPoint, NSString};

pub fn header(table: &NSTableView, name: &str) -> Option<(isize, Retained<NSView>)> {
    (0..table.numberOfRows()).find_map(|row| {
        let cell = table.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        let button = cell
            .accessibilityRole()
            .is_some_and(|role| role.to_string() == "AXButton");
        let label = cell.accessibilityLabel()?.to_string();
        (button && label.starts_with(&format!("{name} ("))).then_some((row, cell))
    })
}

fn expanded(table: &NSTableView, name: &str) -> bool {
    header(table, name)
        .expect("shelf header")
        .1
        .isAccessibilityExpanded()
}

pub fn fold(window: &NSWindow, name: &str) {
    let table = threads(window);
    let (_, cell) = header(&table, name).unwrap_or_else(|| panic!("no {name} header"));
    assert!(cell.accessibilityPerformPress(), "press {name}");
    window.displayIfNeeded();
}

fn threads(window: &NSWindow) -> Retained<NSTableView> {
    control(window, "threads")
        .downcast::<NSTableView>()
        .expect("thread list")
}

fn hover(window: &NSWindow, table: &NSTableView, row: isize) {
    let rect = table.rectOfRow(row);
    let point = table.convertPoint_toView(NSPoint::new(40., rect.origin.y + 24.), None);
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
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
    .expect("pointer event");
    // SAFETY: The list handles mouseMoved: on the main thread for this window's event.
    unsafe {
        let _: () = msg_send![table, mouseMoved: &*event];
    }
}

fn label_ink(cell: &NSView) -> Retained<NSColor> {
    cell.subviews()
        .to_vec()
        .into_iter()
        .find_map(|view| view.downcast::<NSTextField>().ok())
        .and_then(|label| label.textColor())
        .expect("header label ink")
}

fn check(directory: &std::path::Path, threads_listed: isize) {
    let window = test_window();
    let save = |name: &str| save_window(&window, &directory.join(format!("{name}.png")));
    let table = threads(&window);
    assert!(window.makeFirstResponder(None));
    window.displayIfNeeded();
    assert_eq!(table.numberOfRows(), threads_listed + 2);
    let names = ["Snoozed (2)", "Settled (2)"];
    for name in names {
        let (_, cell) = header(&table, &name[..7]).expect("closed header");
        assert_eq!(
            cell.accessibilityLabel().expect("header label").to_string(),
            name
        );
        assert!(!cell.isAccessibilityExpanded());
    }
    let (row, _) = header(&table, "Snoozed").expect("Snoozed header");
    assert_eq!(table.rectOfRow(row).size.height, 44.);
    save("shelves-closed");
    fold(&window, "Snoozed");
    assert_eq!(table.numberOfRows(), threads_listed + 4);
    assert!(expanded(&table, "Snoozed"));
    assert!(!expanded(&table, "Settled"));
    fold(&window, "Settled");
    assert_eq!(table.numberOfRows(), threads_listed + 6);
    assert!(expanded(&table, "Settled"));
    assert!(window.makeFirstResponder(None));
    save("shelves-open");
    let (row, cell) = header(&table, "Settled").expect("Settled header");
    let rest = label_ink(&cell);
    hover(&window, &table, row);
    let (_, cell) = header(&table, "Settled").expect("Settled header");
    assert_ne!(label_ink(&cell), rest, "hover lightens the header label");
    assert!(table.selectedRow() != row, "hover never selects a header");
    assert!(window.makeFirstResponder(Some(&table)));
    let (snoozed, _) = header(&table, "Snoozed").expect("Snoozed header");
    table.selectRowIndexes_byExtendingSelection(
        &objc2_foundation::NSIndexSet::indexSetWithIndex(
            usize::try_from(snoozed - 1).expect("row above the header"),
        ),
        false,
    );
    send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
    assert_eq!(table.selectedRow(), snoozed + 1, "arrows skip headers");
    send_key(&window, "\u{f700}", 126, NSEventModifierFlags::Function);
    assert_eq!(table.selectedRow(), snoozed - 1, "arrows skip headers");
    send_key(&window, "\t", 48, NSEventModifierFlags::empty());
    assert_eq!(table.selectedRow(), snoozed, "Tab reaches the next header");
    send_key(&window, "\r", 36, NSEventModifierFlags::empty());
    assert!(!expanded(&table, "Snoozed"), "Return closes the shelf");
    let (snoozed, _) = header(&table, "Snoozed").expect("Snoozed header");
    assert_eq!(table.selectedRow(), snoozed, "Return keeps the header");
    window.displayIfNeeded();
    save("shelves-focus");
    send_key(&window, " ", 49, NSEventModifierFlags::empty());
    assert!(expanded(&table, "Snoozed"), "Space opens the shelf");
    let table_name = NSString::from_str("Threads");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*table).as_deref(),
        Some(&*table_name)
    );
    println!("AppKit shelf headers fold, hover, take Tab focus, are skipped by arrows and expose expanded buttons");
}

pub fn run(directory: std::path::PathBuf, workspace: &std::path::Path) -> std::io::Result<()> {
    let mut data: serde_json::Value = serde_json::from_slice(&std::fs::read(workspace)?)?;
    let threads = data["threads"].as_array_mut().expect("threads");
    threads.truncate(7);
    let count = threads.len();
    assert_eq!(count, 7, "the shelf probe needs seven threads");
    for thread in &mut threads[count - 2..] {
        thread["settled"] = true.into();
        thread["pinned"] = false.into();
    }
    for thread in &mut threads[count - 4..count - 2] {
        thread["snoozed_until_ms"] = 4_100_000_000_000_i64.into();
    }
    data["sidebar_snoozed_open"] = false.into();
    data["sidebar_settled_open"] = false.into();
    let dir = bruhs_os::temp::tempdir()?;
    let path = dir.path().join("shelves.json");
    std::fs::write(&path, serde_json::to_vec(&data)?)?;
    let model = bruhs_peel::open_snapshot(&path)?;
    drop(dir);
    let listed = isize::try_from(count - 4).expect("thread count");
    schedule_driver(true, move || {
        let result = std::panic::catch_unwind(|| check(&directory, listed));
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 900, model)
}
