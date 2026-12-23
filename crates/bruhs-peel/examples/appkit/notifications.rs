use super::{
    creation::{capture, replace},
    local_inbox::type_field,
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{NotificationSettings, ReactiveCommand, ReactiveRun, ReactiveSnapshot},
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    AutomationHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSTextField};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const DRAFT: &str = "Plan the greenhouse inspection";
const UPDATES: &str = "settings-agent-notifications-updates";
const QUESTIONS: &str = "settings-agent-notifications-questions";
const QUIET: &str = "settings-agent-notifications-quiet-hours";
const START: &str = "settings-agent-notifications-start";
const END: &str = "settings-agent-notifications-end";
const ZONE: &str = "settings-agent-notifications-zone";
const SAVE: &str = "settings-agent-notifications-save";
const RESTORE: &str = "settings-restore-device";
const CANCEL: &str = "settings-restore-device-cancel";

#[derive(Clone, Default)]
struct Host(Arc<Mutex<Vec<NotificationSettings>>>);
impl AutomationHost for Host {
    fn trusted(&self, _: &str) -> bool {
        false
    }
    fn runs(&self, _: &str) -> Result<Vec<ReactiveRun>, String> {
        unreachable!()
    }
    fn models(&self, _: &str) -> Result<WriterCatalog, String> {
        unreachable!()
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        let settings = self
            .0
            .lock()
            .expect("fixture")
            .last()
            .cloned()
            .unwrap_or_default();
        Ok(ReactiveSnapshot {
            notification_settings: settings,
            ..Default::default()
        })
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        let ReactiveCommand::SetNotificationSettings { settings } = command else {
            panic!("unexpected command")
        };
        assert!(settings.system_notify && settings.system_ask);
        let hours = settings.quiet_hours.as_ref().expect("overnight schedule");
        assert_eq!(hours.start, "21:45");
        assert_eq!(hours.end, "07:00");
        assert_eq!(hours.time_zone, "UTC");
        self.0.lock().expect("fixture").push(settings);
        self.snapshot()
    }
}
struct Scene {
    directory: PathBuf,
    host: Host,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "settings-search",
            UPDATES,
            START,
            START,
            UPDATES,
            CANCEL,
            RESTORE,
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let save = |name| capture(w, &self.directory, name);
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let field = |key| {
            control(w, key)
                .downcast::<NSTextField>()
                .expect("quiet hours field")
        };
        let count = || self.host.0.lock().expect("fixture").len();
        match step {
            0 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                replace(&chat, DRAFT);
                assert!(shortcut(w, ",", 43, false));
            }
            1 => {
                type_field(w, "settings-search", "Quiet hours");
                enter(w);
            }
            2 => {
                save("agent-alerts");
                press(w, UPDATES);
                press(w, QUESTIONS);
                press(w, QUIET);
            }
            3 => {
                assert_eq!(field(END).stringValue().to_string(), "07:00");
                assert_eq!(field(ZONE).stringValue().to_string(), "UTC");
                type_field(w, START, "25:00");
                press(w, SAVE);
            }
            4 => {
                assert_eq!(count(), 0);
                assert!(find_control(w, "settings-agent-notifications-status").is_some());
                save("validation");
                type_field(w, START, "21:45");
                save("quiet-hours");
                press(w, SAVE);
            }
            5 => {
                if count() == 0 || find_control(w, START).is_none() {
                    return Some(step);
                }
                assert_eq!(field(START).stringValue().to_string(), "21:45");
                save("saved");
                press(w, "settings-in-app-notifications");
                press(w, RESTORE);
            }
            6 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, CANCEL)));
                save("reset");
                escape();
            }
            7 => {
                assert_eq!(count(), 1);
                assert!(find_control(w, START).is_some());
                press(w, "settings-close");
            }
            8 => {
                assert_eq!(draft(w).string().to_string(), DRAFT);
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
                "Notifications stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(165)).expect("driver delay"),
                    move || self.drive(next),
                )
                .expect("next check");
            return;
        }
        if result.is_ok() {
            println!("AppKit Notifications passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&directory)?;
    let host = Host::default();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_automations(host.clone());
    let model = desktop_with_files(
        None,
        Some(&directory),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            directory,
            host,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1190, 910, model)
}
