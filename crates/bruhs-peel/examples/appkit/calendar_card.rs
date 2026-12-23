use super::{
    creation::capture,
    local_inbox::type_field,
    mac::{control, enter, find_control, press, schedule_driver, send_key, shortcut, test_window},
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_ui::calendar as cal;
use objc2_app_kit::{NSAccessibility, NSButton, NSEventModifierFlags, NSTextField};
use objc2_foundation::NSSize;
use serde_json::json;
use std::{fs, path::PathBuf};

#[path = "calendar_card/editor.rs"]
mod editor;
fn check(dir: PathBuf, host: &editor::Host) {
    let window = test_window();
    let w = &*window;
    let snap = |name| capture(w, &dir, name);
    let field = |key| {
        control(w, key)
            .downcast::<NSTextField>()
            .expect("event label")
            .stringValue()
            .to_string()
    };
    let block = |name: &str| {
        (0..3)
            .map(|i| format!("block-0-{i}"))
            .find(|key| {
                find_control(w, key)
                    .and_then(|button| button.downcast::<NSButton>().ok())
                    .is_some_and(|button| button.title().to_string().lines().next() == Some(name))
            })
            .unwrap_or_else(|| panic!("Missing time block {name}"))
    };
    let label = |key| {
        let button = control(w, key).downcast::<NSButton>().expect("card button");
        NSAccessibility::accessibilityLabel(&*button)
            .expect("action name")
            .to_string()
    };
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    let escape = || send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
    assert!(shortcut(w, "k", 40, false));
    type_field(w, "command-query", "Calendar");
    enter(w);
    let now = cal::now().date();
    let months = (i64::from(now.year()) - 2026) * 12 + i64::from(now.month()) - 5;
    for _ in 0..months.unsigned_abs() {
        press(w, if months > 0 { "mini-prev" } else { "mini-next" });
    }
    assert_eq!(field("mini-month"), "May 2026");
    press(w, "mini-cell-16");
    press(w, "calendar-week");
    press(w, "toggle");
    host.editor(w, &dir);
    check_month(w, &dir);
    check_grid(w, &dir);
    let local = block("Orchard review");
    assert!(label(&local).starts_with("Open event Orchard review,"));
    let button = control(w, &local)
        .downcast::<NSButton>()
        .expect("scheduled event");
    let caption = button.title().to_string();
    assert_eq!(caption.lines().count(), 2);
    assert!(caption.contains("9:00"));
    assert!(button
        .subviews()
        .iter()
        .all(|v| !v.isAccessibilityElement()));
    snap("week");
    over_caption(w, &local, 0.);
    assert!(focused("calendar-card-edit"));
    assert_eq!(label("calendar-card-edit"), "Edit event");
    assert_eq!(field("calendar-card-title"), "Orchard review");
    assert_eq!(field("calendar-card-source"), "On this device");
    assert_eq!(
        field("calendar-card-notes"),
        "Review spring planting plans."
    );
    snap("local");
    enter(w);
    assert_eq!(field("agenda-title"), "Orchard review");
    press(w, "agenda-cancel");
    assert!(focused(&local));
    press(w, &local);
    press(w, "calendar-card-delete");
    control(w, "agenda-confirm");
    press(w, "agenda-cancel");
    assert!(focused("calendar-card-delete"));
    escape();
    assert!(focused(&local));
    let invite = block("Field trip");
    assert!(label(&invite).starts_with("Open Google event Field trip, read only,"));
    press(w, &invite);
    assert_eq!(field("calendar-card-source"), "Google Calendar, read only");
    assert!(find_control(w, "calendar-card-delete").is_none());
    assert!(find_control(w, "calendar-card-edit").is_none());
    assert!(focused("calendar-card-details"));
    snap("invite");
    enter(w);
    control(w, "agenda-details");
    assert!(find_control(w, "agenda-save").is_none());
    press(w, "agenda-cancel");
    assert!(focused(&invite));
    let focus = block("Focus: Order seedlings");
    press(w, &focus);
    assert_eq!(field("calendar-card-source"), "Focus block");
    assert_eq!(label("calendar-card-open-task"), "Open task");
    snap("focus");
    w.setContentSize(NSSize::new(640., 380.));
    for key in [
        "calendar-card-edit",
        "calendar-card-delete",
        "calendar-card-open-task",
    ] {
        let control = control(w, key);
        let frame = control.convertRect_toView(control.bounds(), None);
        assert!(
            frame.size.height >= 24.
                && frame.origin.y >= 0.
                && frame.origin.x >= 0.
                && frame.origin.x + frame.size.width <= 640.,
            "clipped {key}: {frame:?}"
        );
    }
    assert_eq!(field("calendar-card-title"), "Focus: Order seedlings");
    assert!(focused("calendar-card-edit"));
    snap("compact");
    let frame = |key| {
        let v = control(w, key);
        v.convertRect_toView(v.bounds(), None)
    };
    let resized = frame("calendar-card-edit");
    escape();
    let small = block("Focus: Order seedlings");
    assert!(focused(&small));
    let target = frame(&small);
    assert!((target.origin.y - frame("hour-13").origin.y).abs() < 32.);
    let week = control(w, "agenda-heading-page")
        .downcast::<NSTextField>()
        .expect("date range");
    assert_eq!(week.stringValue().to_string(), "May 10 to 16, 2026");
    assert!(week.cell().expect("heading cell").cellSize().width <= week.bounds().size.width);
    for hour in 9..=13 {
        let time = control(w, &format!("hour-{hour}"));
        assert!(time.bounds().size.height >= 18., "cropped at {hour}");
    }
    snap("compact-dismissed");
    press(w, &small);
    assert_eq!(resized, frame("calendar-card-edit"));
    assert_eq!(field("calendar-card-title"), "Focus: Order seedlings");
    snap("compact-reopened");
    w.setContentSize(NSSize::new(1280., 900.));
    escape();
    let focus = block("Focus: Order seedlings");
    assert!(focused(&focus));
    let y = frame(&local).origin.y;
    over_caption(w, &local, 40.);
    assert_eq!(frame(&local).origin.y, y - 40.);
    over_caption(w, &local, -40.);
    assert_eq!(frame(&local).origin.y, y);
    press(w, &focus);
    press(w, "calendar-card-open-task");
    control(w, "task-body");
    assert_eq!(field("task-detail-title"), "Order seedlings");
    snap("task");
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    let day = cal::Date::new(2026, 5, 12).expect("fixture date");
    let at = |hour| {
        cal::instant_from_wall_clock(cal::at_hour(day, hour), cal::local_offset_minutes_east)
    };
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "threads":[],"meeting_prefs":{"audio_mode":"microphone_only"},
            "calendar_events":[
                {"id":"all-day","title":"Planting day","start_at":"2026-05-19T00:00:00","end_at":"2026-05-20T00:00:00","all_day":true,"color":"pandan"},
                {"id":"early","title":"Early route","start_at":"2026-05-19T01:00:00","end_at":"2026-05-19T01:45:00","all_day":false,"color":"durian"},
                {"id":"local","title":"Orchard review","notes":"Review spring planting plans.","start_at":"2026-05-12T09:00:00","end_at":"2026-05-12T10:00:00","all_day":false,"color":"persimmon"},
                {"id":"focus","title":"Focus: Order seedlings","notes":"Prepare the variety list.","start_at":"2026-05-12T13:00:00","end_at":"2026-05-12T14:00:00","all_day":false,"color":"persimmon"}
            ],
            "google_events":[{"id":"invite","title":"Field trip","notes":"Meet at the west gate.","source":"google","html_link":"https://calendar.example.test/meeting","created_at":0,"updated_at":0,"all_day":false,"color":"persimmon","start_at_ms":at(11),"end_at_ms":at(12)}],
            "work_items":[{"id":"due","title":"Review delivery","status":"todo","priority":"medium","updated_at":1,"due_date":"2026-05-19","planning":{"time_block_event_ids":["early"]}},{"id":"seed","title":"Order seedlings","status":"todo","priority":"medium","updated_at":1,"planning":{"time_block_event_ids":["focus"]}}]
        }))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let host = editor::Host::default();
    let services = host.install(services);
    let model = desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        if std::panic::catch_unwind(|| check(dir.clone(), &host)).is_err() {
            drop(root);
            std::process::exit(1);
        }
        editor::Finish {
            host,
            dir,
            root,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(16),
        }
        .drive(0);
    });
    peel::run("Peel checks", 1280, 900, model)
}

fn over_caption(w: &objc2_app_kit::NSWindow, key: &str, drag: f64) {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    let button = control(w, key);
    let frame = button.convertRect_toView(button.bounds(), None);
    let mouse = |kind, dy| {
        let pt = NSPoint::new(frame.origin.x + 14., frame.origin.y + 12. - dy);
        let event=NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,pt,NSEventModifierFlags::empty(),0.,w.windowNumber(),None,1,1,1.
        ).expect("grid event");
        w.sendEvent(&event);
    };
    mouse(NSEventType::LeftMouseDown, 0.);
    if drag != 0. {
        mouse(NSEventType::LeftMouseDragged, drag);
    }
    mouse(NSEventType::LeftMouseUp, drag);
}
fn scroll_to_hour(w: &objc2_app_kit::NSWindow, hour: usize) {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::NSPoint;
    let track = control(w, "calendar-time-scroll");
    let frame = track.convertRect_toView(track.bounds(), None);
    let pointer = |kind, y| {
        let point = NSPoint::new(frame.origin.x + 8., frame.origin.y + frame.size.height - y);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, NSEventModifierFlags::empty(), 0., w.windowNumber(), None, 1, 1, 1.,
        )
        .expect("hour scrollbar pointer");
        w.sendEvent(&event);
    };
    let above = |hour| (0..hour).any(|at| find_control(w, &format!("hour-{at}")).is_some());
    let mut y = 8.;
    pointer(NSEventType::LeftMouseDown, y);
    control(w, "hour-0");
    while above(hour) && y < frame.size.height {
        y += 1.;
        pointer(NSEventType::LeftMouseDragged, y);
    }
    pointer(NSEventType::LeftMouseUp, y);
    control(w, &format!("hour-{hour}"));
}

fn check_grid(w: &objc2_app_kit::NSWindow, dir: &std::path::Path) {
    use objc2_app_kit::NSTableView;
    let escape = || send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    let label = |key| {
        let button = control(w, key)
            .downcast::<NSButton>()
            .expect("grid control");
        NSAccessibility::accessibilityLabel(&*button)
            .expect("grid control name")
            .to_string()
    };
    assert!(find_control(w, "agenda-list").is_none());
    assert_eq!(label("calendar-grid-events"), "Events and tasks");
    scroll_to_hour(w, 8);
    press(w, "calendar-next");
    control(w, "calendar-all-day-label");
    assert!(find_control(w, "block-0-0").is_none());
    assert!(label("all-day-2-0").contains("Planting day"));
    assert!(label("all-day-2-1").contains("Review delivery"));
    capture(w, dir, "all-day");
    press(w, "all-day-2-0");
    control(w, "calendar-card-edit");
    capture(w, dir, "all-day-event");
    escape();
    assert!(focused("all-day-2-0"));
    let events = control(w, "calendar-grid-events");
    assert!(w.makeFirstResponder(Some(&events)));
    send_key(w, " ", 49, NSEventModifierFlags::empty());
    let list = control(w, "agenda-list")
        .downcast::<NSTableView>()
        .expect("agenda list");
    assert!(w.firstResponder().as_deref() == Some(&*list));
    capture(w, dir, "list");
    let names = (0..list.numberOfRows())
        .map(|i| super::creation::row_name(&list, i))
        .collect::<Vec<_>>();
    let early = names
        .iter()
        .position(|item| item.contains("Early route"))
        .expect("offscreen event");
    assert_eq!(list.selectedRow(), 0);
    assert!(names[early].contains("2026-05-19"));
    for _ in 0..early {
        send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
    }
    assert_eq!(usize::try_from(list.selectedRow()).ok(), Some(early));
    enter(w);
    assert_eq!(
        control(w, "agenda-title")
            .downcast::<NSTextField>()
            .expect("editor")
            .stringValue()
            .to_string(),
        "Early route"
    );
    press(w, "agenda-cancel");
    assert!(focused("calendar-grid-events"));
    press(w, "calendar-grid-events");
    escape();
    assert!(focused("calendar-grid-events"));
    press(w, "agenda-new");
    type_field(w, "agenda-title", "Deliver seed trays");
    press(w, "event-all-day");
    press(w, "agenda-save");
    assert_eq!(label("all-day-2-1"), "Show 4 records on Tuesday, May 19");
    press(w, "all-day-2-1");
    let day = control(w, "agenda-list")
        .downcast::<NSTableView>()
        .expect("day list");
    assert_eq!(day.numberOfRows(), 4);
    assert!(super::creation::row_name(&day, 0).contains("Deliver seed trays"));
    assert!(super::creation::row_name(&day, 3).contains("Review delivery"));
    capture(w, dir, "all-day-overflow");
    enter(w);
    let selected = control(w, "agenda-title")
        .downcast::<NSTextField>()
        .expect("event to remove");
    assert_eq!(selected.stringValue().to_string(), "Deliver seed trays");
    press(w, "agenda-delete");
    press(w, "agenda-confirm");
    assert!(label("all-day-2-1").contains("Review delivery"));
    press(w, "calendar-prev");
}

fn check_month(w: &objc2_app_kit::NSWindow, dir: &std::path::Path) {
    use objc2_app_kit::NSTableView;
    use objc2_foundation::NSPoint;
    let root = w.contentView().expect("content");
    let escape = || send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    let label = |key| {
        let button = control(w, key)
            .downcast::<NSButton>()
            .expect("Month button");
        NSAccessibility::accessibilityLabel(&*button)
            .expect("calendar action label")
            .to_string()
    };
    let keyboard = |key| {
        let view = control(w, key);
        assert!(w.makeFirstResponder(Some(&view)));
        send_key(w, " ", 49, NSEventModifierFlags::empty());
    };
    let hit = |key, blank| {
        let v = control(w, key);
        root.layoutSubtreeIfNeeded();
        let frame = v.convertRect_toView(v.bounds(), None);
        let point = NSPoint::new(
            frame.origin.x + frame.size.width * 0.5,
            frame.origin.y + if blank { 6. } else { frame.size.height * 0.5 },
        );
        let target = root.hitTest(point).expect("Month hit target");
        assert!(target.isDescendantOf(&v), "{key} obstructed at {point:?}");
    };
    let field = |key| {
        control(w, key)
            .downcast::<NSTextField>()
            .expect("calendar text")
            .stringValue()
            .to_string()
    };
    let snap = |name| capture(w, dir, name);
    press(w, "calendar-month");
    assert!(find_control(w, "agenda-list").is_none());
    assert_eq!(
        label("calendar-cell-16"),
        "Show 3 records on Tuesday, May 12"
    );
    assert_eq!(label("calendar-record-16-0"), "Open event Orchard review");
    assert_eq!(
        label("calendar-record-16-1"),
        "Open Google event Field trip, read only"
    );
    assert_eq!(
        label("calendar-record-23-2"),
        "Open task Review delivery, due this day"
    );
    snap("month-base");
    for key in [
        "calendar-cell-16",
        "calendar-record-16-0",
        "calendar-record-16-1",
        "calendar-record-16-2",
        "calendar-record-23-2",
    ] {
        assert!(control(w, key).bounds().size.height >= 24.);
        hit(key, false);
    }
    hit("month-create-16", true);
    keyboard("calendar-record-16-0");
    assert_eq!(field("calendar-card-title"), "Orchard review");
    snap("month-local");
    escape();
    assert!(focused("calendar-record-16-0"));
    press(w, "calendar-record-16-1");
    assert!(find_control(w, "calendar-card-delete").is_none());
    press(w, "calendar-card-details");
    control(w, "agenda-details");
    press(w, "agenda-cancel");
    assert!(focused("calendar-record-16-1"));
    keyboard("calendar-cell-23");
    let list = control(w, "agenda-list")
        .downcast::<NSTableView>()
        .expect("date list");
    assert_eq!(list.numberOfRows(), 3);
    assert!(super::creation::row_name(&list, 0).contains("Planting day"));
    assert!(super::creation::row_name(&list, 2).contains("Review delivery"));
    snap("month-date");
    assert!(
        list.visibleRect().size.height >= 3. * (list.rowHeight() + list.intercellSpacing().height),
        "three entries should fit the Calendar day dialog"
    );
    escape();
    assert!(focused("calendar-cell-23"));
    hit("calendar-cell-17", false);
    keyboard("calendar-cell-17");
    assert!(field("calendar-composer-when").contains("May 13"));
    snap("month-draft");
    press(w, "calendar-composer-more");
    assert_eq!(field("event-start"), "2026-05-13T09:00");
    assert_eq!(field("event-end"), "2026-05-13T10:00");
    press(w, "agenda-cancel");
    assert!(focused("calendar-cell-17"));
    w.setContentSize(NSSize::new(1280., 520.));
    assert_eq!(
        label("calendar-more-16"),
        "Show 3 records on Tuesday, May 12"
    );
    assert!(find_control(w, "calendar-record-16-0").is_none());
    hit("calendar-more-16", false);
    snap("month-short");
    keyboard("calendar-more-16");
    control(w, "agenda-list");
    escape();
    assert!(focused("calendar-more-16"));
    w.setContentSize(NSSize::new(640., 380.));
    assert!(find_control(w, "calendar-more-16").is_none());
    assert_eq!(
        label("calendar-cell-16"),
        "Show 3 records on Tuesday, May 12"
    );
    snap("month-compact");
    press(w, "calendar-cell-16");
    control(w, "agenda-list");
    escape();
    w.setContentSize(NSSize::new(1280., 900.));
    press(w, "month-create-16");
    type_field(w, "agenda-title", "Seed shipment");
    press(w, "agenda-save");
    assert_eq!(
        label("calendar-more-16"),
        "Show 4 records on Tuesday, May 12"
    );
    press(w, "month-create-16");
    type_field(w, "agenda-title", "Tray shipment");
    press(w, "agenda-save");
    press(w, "calendar-more-16");
    w.setContentSize(NSSize::new(1280., 250.));
    let short = control(w, "agenda-list")
        .downcast::<NSTableView>()
        .expect("short day");
    assert_eq!(short.numberOfRows(), 5);
    for _ in 0..4 {
        send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
    }
    assert_eq!(short.selectedRow(), 4);
    assert!(
        short.visibleRect().origin.y > 0.,
        "last record should scroll into view"
    );
    assert!(super::creation::row_name(&short, 4).contains("Order seedlings"));
    snap("month-scrolled");
    w.setContentSize(NSSize::new(1280., 900.));
    escape();
    press(w, "calendar-more-16");
    for _ in 0..2 {
        send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
    }
    enter(w);
    assert_eq!(field("agenda-title"), "Tray shipment");
    press(w, "agenda-delete");
    press(w, "agenda-confirm");
    press(w, "calendar-more-16");
    let list = control(w, "agenda-list")
        .downcast::<NSTableView>()
        .expect("updated date");
    assert_eq!(list.numberOfRows(), 4);
    assert!(super::creation::row_name(&list, 1).contains("Seed shipment"));
    send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
    enter(w);
    assert_eq!(field("agenda-title"), "Seed shipment");
    press(w, "agenda-delete");
    press(w, "agenda-confirm");
    assert!(find_control(w, "calendar-more-16").is_none());
    assert!(focused("calendar-cell-16"));
    press(w, "calendar-week");
    println!("AppKit Calendar Month, date list, quick event and overflow passed");
}
