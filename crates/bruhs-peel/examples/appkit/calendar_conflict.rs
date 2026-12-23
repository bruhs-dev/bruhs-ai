use super::{
    creation::capture,
    local_inbox::type_field,
    mac::{control, enter, find_control, press, schedule_driver, send_key, shortcut, test_window},
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_ui::calendar as cal;
use objc2_app_kit::{NSAccessibility, NSButton, NSEventModifierFlags};
use objc2_foundation::{NSPoint, NSSize};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn check(dir: &Path, case: &str) {
    let window = test_window();
    let w = &*window;
    let label = |key| {
        let button = control(w, key)
            .downcast::<NSButton>()
            .expect("calendar action");
        NSAccessibility::accessibilityLabel(&*button)
            .expect("accessible action")
            .to_string()
    };
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    let press_key = |key| {
        let v = control(w, key);
        assert!(w.makeFirstResponder(Some(&v)));
        send_key(w, " ", 49, NSEventModifierFlags::empty());
    };
    assert!(shortcut(w, "k", 40, false));
    type_field(w, "command-query", "Calendar");
    enter(w);
    let day = cal::now().date();
    let months = (i64::from(day.year()) - 2026) * 12 + i64::from(day.month()) - 5;
    for _ in 0..months.unsigned_abs() {
        press(w, if months > 0 { "mini-prev" } else { "mini-next" });
    }
    press(w, "mini-cell-16");
    press(w, "calendar-month");
    press(w, "toggle");
    w.setContentSize(NSSize::new(1440., 1084.));
    assert_eq!(
        label("calendar-record-16-0"),
        "Open Google event Field trip, read only"
    );
    let root = w.contentView().expect("calendar");
    root.layoutSubtreeIfNeeded();
    let keys = [
        ("calendar-conflict-local-0", "Keep local"),
        ("calendar-conflict-remote-0", "Accept remote"),
        ("calendar-conflict-both-0", "Keep both"),
    ];
    for (key, choice) in keys {
        let name = label(key);
        assert!(
            name.starts_with(&format!("{choice} for Field trip"))
                && name.contains("Revised field trip"),
            "{name}"
        );
        let v = control(w, key);
        let frame = v.convertRect_toView(v.bounds(), None);
        let point = NSPoint::new(
            frame.origin.x + frame.size.width * 0.5,
            frame.origin.y + frame.size.height * 0.5,
        );
        assert!(
            root.hitTest(point)
                .expect("review action hit")
                .isDescendantOf(&v),
            "{key} obstructed at {point:?}"
        );
    }
    if case == "local" {
        capture(w, dir, "pending");
        press(w, keys[0].0);
    } else if case == "remote" {
        let first = control(w, "agenda-new");
        assert!(w.makeFirstResponder(Some(&first)));
        for key in [keys[0].0, keys[1].0] {
            send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
            assert!(focused(key), "missed {key}");
        }
        send_key(w, " ", 49, NSEventModifierFlags::empty());
    } else {
        assert_eq!(case, "both");
        w.setContentSize(NSSize::new(470., 640.));
        let first = control(w, "agenda-new");
        assert!(w.makeFirstResponder(Some(&first)));
        send_key(w, "\u{f700}", 126, NSEventModifierFlags::Function);
        assert!(focused("calendar-rail"));
        send_key(w, " ", 49, NSEventModifierFlags::empty());
        assert!(focused("calendar-drawer-close"));
        send_key(w, "\u{f701}", 125, NSEventModifierFlags::Function);
        assert!(focused(keys[0].0));
        for key in [keys[1].0, keys[2].0] {
            send_key(w, "\t", 48, NSEventModifierFlags::empty());
            assert!(focused(key), "missed {key}");
        }
        capture(w, dir, "drawer");
        send_key(w, " ", 49, NSEventModifierFlags::empty());
    }
    assert!(find_control(w, keys[0].0).is_none());
    assert!(focused("ask-agent-about-schedule"));
    if case == "both" {
        send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
        assert!(focused("calendar-rail"));
        w.setContentSize(NSSize::new(1440., 1084.));
        assert_eq!(
            label("calendar-record-16-0"),
            "Open event Field trip (local copy)"
        );
        assert_eq!(
            label("calendar-record-16-1"),
            "Open Google event Revised field trip, read only"
        );
        press_key("calendar-record-16-0");
        control(w, "calendar-card-edit");
        send_key(w, "\u{1b}", 53, NSEventModifierFlags::empty());
        assert!(focused("calendar-record-16-0"));
    } else {
        let title = if case == "remote" {
            "Revised field trip"
        } else {
            "Field trip"
        };
        assert_eq!(
            label("calendar-record-16-0"),
            format!("Open Google event {title}, read only")
        );
    }
    capture(w, dir, case);
}

pub(super) fn run(dir: PathBuf, case: String) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    let day = cal::Date::new(2026, 5, 12).expect("fixture date");
    let at = |hour| {
        cal::instant_from_wall_clock(cal::at_hour(day, hour), cal::local_offset_minutes_east)
    };
    let event = |hour, title: &str, stamp: i64| -> bruhs_models::CalendarEvent {
        serde_json::from_value(json!({
            "id":"invite","title":title,"notes":"Meet at the west gate.","calendar_id":"primary","source":"google",
            "google_event_id":"field","start_at_ms":at(hour),"end_at_ms":at(hour+1),"all_day":false,"created_at":0,"updated_at":stamp
        })).expect("fixture invitation")
    };
    let local = event(11, "Field trip", 110);
    let remote = event(15, "Revised field trip", 120);
    let mut prefs = bruhs_models::SchedulingPreferences::default();
    prefs
        .conflicts
        .push(bruhs_models::SchedulingConflict::detected(
            &local, &remote, 120,
        ));
    prefs.updated_at_ms = 120;
    fs::write(
        &path,
        serde_json::to_vec(
            &json!({"threads":[],"google_events":[local],"scheduling_preferences":prefs}),
        )?,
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
        let result = std::panic::catch_unwind(|| check(&dir, &case));
        drop(root);
        if result.is_ok() {
            println!("AppKit Calendar conflicts passed {case}");
        }
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 900, model)
}
