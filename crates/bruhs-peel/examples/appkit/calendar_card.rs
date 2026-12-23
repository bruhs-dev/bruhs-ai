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

fn check(dir: PathBuf) {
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
                    .is_some_and(|button| button.title().to_string() == name)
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
    let local = block("Orchard review");
    press(w, &local);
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
    snap("compact");
    w.setContentSize(NSSize::new(1280., 900.));
    press(w, "calendar-card-open-task");
    control(w, "task-body");
    assert_eq!(field("task-detail-title"), "Order seedlings");
    snap("task");
    println!("AppKit Calendar event previews passed");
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
            "threads":[],
            "calendar_events":[
                {"id":"local","title":"Orchard review","notes":"Review spring planting plans.","start_at":"2026-05-12T09:00:00","end_at":"2026-05-12T10:00:00","all_day":false,"color":"persimmon"},
                {"id":"focus","title":"Focus: Order seedlings","notes":"Prepare the variety list.","start_at":"2026-05-12T13:00:00","end_at":"2026-05-12T14:00:00","all_day":false,"color":"persimmon"}
            ],
            "google_events":[{"id":"invite","title":"Field trip","notes":"Meet at the west gate.","source":"google","created_at":0,"updated_at":0,"all_day":false,"color":"persimmon","start_at_ms":at(11),"end_at_ms":at(12)}],
            "work_items":[{"id":"seed","title":"Order seedlings","status":"todo","priority":"medium","updated_at":1,"planning":{"time_block_event_ids":["focus"]}}]
        }))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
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
        let result = std::panic::catch_unwind(move || check(dir));
        drop(root);
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 900, model)
}
