use super::{
    creation::capture,
    local_inbox::type_field,
    mac::{control, enter, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::{Calendar, GoogleCalendarSyncState};
use bruhs_peel::chat::{
    desktop_with_files, DesktopServices, FileStore, InboxData, InboxRequest, InboxService,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton, NSTableView, NSTextField};
use objc2_foundation::{NSIndexSet, NSSize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

struct Scene {
    dir: PathBuf,
    deadline: Instant,
    changes: Arc<Mutex<Vec<bool>>>,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "calendar-connect",
            "inbox-overview",
            "calendar-accounts",
            "calendar-accounts",
            "calendar-accounts",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let snap = |key| capture(w, &self.dir, key);
        let table = || {
            control(w, "calendar-accounts")
                .downcast::<NSTableView>()
                .expect("Calendar list")
        };
        let choose = |name: &str| {
            assert!(shortcut(w, "k", 40, false));
            type_field(w, "command-query", name);
            enter(w);
        };
        let checkbox = |index| {
            table()
                .viewAtColumn_row_makeIfNecessary(0, index, true)
                .expect("calendar row")
                .subviews()
                .iter()
                .find_map(|v| v.downcast::<NSButton>().ok())
                .expect("calendar checkbox")
        };
        let month = || {
            control(w, "mini-month")
                .downcast::<NSTextField>()
                .expect("mini month")
                .stringValue()
                .to_string()
        };
        match step {
            0 => {
                choose("Calendar");
            }
            1 => {
                let date = bruhs_ui::calendar::now().date();
                let months = (i64::from(date.year()) - 2026) * 12 + i64::from(date.month()) - 5;
                for _ in 0..months.unsigned_abs() {
                    press(w, if months > 0 { "mini-prev" } else { "mini-next" });
                }
                assert_eq!(month(), "May 2026");
                press(w, "mini-cell-16");
                press(w, "toggle");
                assert!(find_control(w, "calendar-unscheduled").is_some());
                snap("empty");
                w.setContentSize(NSSize::new(580., 510.));
                press(w, "calendar-rail");
                let link = control(w, "calendar-connect")
                    .downcast::<NSButton>()
                    .expect("connect");
                assert_eq!(
                    link.accessibilityLabel()
                        .expect("accessible connection")
                        .to_string(),
                    "Connect Google Calendar in Settings"
                );
                assert!(w.makeFirstResponder(Some(&link)));
                snap("compact-empty");
                press(w, "calendar-connect");
            }
            2 => {
                press(w, "settings-close");
            }
            3 => {
                let calendars = table();
                assert_eq!(calendars.numberOfRows(), 2);
                assert!(
                    w.firstResponder().as_deref() == Some(&*calendars),
                    "Settings lost the calling calendar list"
                );
                let second = checkbox(1);
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*second)
                        .expect("accessible calendar")
                        .to_string(),
                    "Show Field trips"
                );
                assert_eq!(second.state(), objc2_app_kit::NSControlStateValueOff);
                snap("drawer");
                press(w, "calendar-drawer-close");
                let button = control(w, "calendar-rail");
                assert!(w.firstResponder().as_deref() == Some(&*button));
                w.setContentSize(NSSize::new(1280., 900.));
                assert_eq!(month(), "May 2026");
                snap("sources");
                press(w, "toggle");
                snap("sidebar");
                press(w, "toggle");
                let calendars = table();
                assert!(w.makeFirstResponder(Some(&calendars)));
                calendars.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(1),
                    false,
                );
                enter(w);
            }
            4 => {
                if self.changes.lock().expect("changes").is_empty() {
                    return Some(step);
                }
                assert_eq!(*self.changes.lock().expect("changes"), [true]);
                assert_eq!(checkbox(1).state(), objc2_app_kit::NSControlStateValueOn);
                let calendars = table();
                assert!(w.firstResponder().as_deref() == Some(&*calendars));
                assert_eq!(
                    calendars.selectedRow(),
                    1,
                    "Update moved the selected calendar"
                );
                let row = calendars.rectOfRow(1);
                let visible = calendars.visibleRect();
                assert!(
                    row.origin.y + row.size.height <= visible.origin.y + visible.size.height,
                    "Clipped source {row:?}, {visible:?}"
                );
                snap("enabled");
                w.setContentSize(NSSize::new(640., 510.));
                press(w, "calendar-rail");
                let calendars = table();
                assert!(w.makeFirstResponder(Some(&calendars)));
                calendars.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(1),
                    false,
                );
                enter(w);
            }
            5 => {
                if self.changes.lock().expect("changes").len() < 2 {
                    return Some(step);
                }
                assert_eq!(*self.changes.lock().expect("changes"), [true, false]);
                press(w, "mini-next");
                assert_eq!(month(), "June 2026");
                press(w, "mini-cell-14");
                press(w, "calendar-drawer-close");
                w.setContentSize(NSSize::new(1280., 900.));
                assert_eq!(month(), "June 2026");
                snap("picked");
                assert!(find_control(w, "agenda-meetings").is_none());
                choose("Meetings");
                assert!(find_control(w, "agenda-search").is_some());
                choose("Threads");
                assert!(find_control(w, "draft").is_some());
                choose("Calendar");
                assert!(find_control(w, "calendar-accounts").is_some());
                println!("AppKit command palette reached Meetings, Threads and Calendar with the sidebar hidden");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Calendar sources stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(120)).expect("step interval"),
                    move || self.drive(next),
                )
                .expect("schedule calendars");
            return;
        }
        if result.is_ok() {
            println!("AppKit Calendar sources passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let changes = Arc::new(Mutex::new(Vec::new()));
    let seen = changes.clone();
    let service = InboxService::new(move |request| {
        let updates = seen.clone();
        async move {
            let mut google = Vec::new();
            let mut calendars = Vec::new();
            match request {
                InboxRequest::ListCalendars => return InboxData::default(),
                InboxRequest::List => {}
                InboxRequest::Show { id, enabled } => {
                    assert_eq!(id, "Field trips");
                    updates.lock().expect("changes").push(enabled);
                }
                _ => panic!("Unexpected calendar request"),
            }
            for (name, color, primary) in [
                ("Orchard", "persimmon", true),
                ("Field trips", "blueberry", false),
            ] {
                let mut calendar = Calendar::new_google(name, name, primary);
                calendar.id = name.into();
                calendar.account = Some("green".into());
                calendar.color = Some(color.to_owned());
                calendar.sync_enabled =
                    primary || updates.lock().expect("changes").last() == Some(&true);
                calendars.push(calendar);
            }
            google.push(
                GoogleCalendarSyncState::connected(Some("green@example.test".into()))
                    .with_account("green"),
            );
            InboxData {
                google: Some((google, calendars)),
                ..Default::default()
            }
        }
    });
    let services =
        DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false)).with_inbox(service);
    let model = desktop_with_files(
        None,
        Some(&dir),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            dir,
            changes,
            deadline: Instant::now() + Duration::from_secs(18),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 900, model)
}
