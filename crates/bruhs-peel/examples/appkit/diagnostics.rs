use super::{
    creation::capture,
    local_inbox::type_field,
    mac::{control, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::telemetry::{ExportSettings, SetEndpoint, Signal};
use bruhs_peel::chat::{
    desktop_with_files, DesktopServices, FileStore, Process, ReceiverHost, Resources,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSTextField};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TRACE: &str = "settings-export-traces";
const CHECK: &str = "diagnostic-export-0-Check";
const URL: &str = "https://fixture.invalid/v1/traces";

#[derive(Default)]
struct Calls {
    settings: ExportSettings,
    events: Vec<&'static str>,
}
struct Fixture(Arc<Mutex<Calls>>);
impl ReceiverHost for Fixture {
    fn settings(&self, change: Option<&SetEndpoint>) -> Result<ExportSettings, &'static str> {
        let mut data = self.0.lock().expect("receiver store");
        let metrics = &mut data.settings.signals[1];
        metrics.environment = Some(Signal::Metrics.variable().into());
        metrics.url = "https://fixture.invalid/v1/metrics".into();
        if let Some(change) = change {
            assert_eq!(change.signal, Signal::Traces);
            assert!(change.url.is_empty() || change.url == URL);
            data.events.push(if change.url.is_empty() {
                "clear"
            } else {
                "save"
            });
            data.settings.signals[0].url.clone_from(&change.url);
        }
        Ok(data.settings.clone())
    }
    fn check(&self, change: &SetEndpoint) -> Result<(), &'static str> {
        let mut data = self.0.lock().expect("receiver store");
        assert_eq!(change.signal, Signal::Traces);
        assert_eq!(change.url, URL);
        assert_eq!(data.settings.signals[0].url, URL);
        data.events.push("check");
        drop(data);
        Ok(())
    }
}
struct Scene {
    _root: bruhs_os::temp::TempDir,
    calls: Arc<Mutex<Calls>>,
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let key = [
            "draft",
            "settings-diagnostics",
            TRACE,
            TRACE,
            TRACE,
            CHECK,
            TRACE,
            TRACE,
            TRACE,
        ][step];
        if find_control(w, key).is_none() {
            return Some(step);
        }
        let reveal = |key| {
            let v = control(w, key);
            v.scrollRectToVisible(v.bounds());
        };
        let status = || {
            control(w, "export-traces-status")
                .downcast::<NSTextField>()
                .expect("diagnostic field")
                .stringValue()
                .to_string()
        };
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => press(w, key),
            2 => {
                let current = control(w, "diagnostic-current")
                    .downcast::<NSTextField>()
                    .expect("diagnostic field")
                    .stringValue()
                    .to_string();
                if current.contains("Measuring") {
                    return Some(step);
                }
                assert!(current.contains("3.5"), "{current}");
                assert!(!control(w, "settings-export-metrics")
                    .downcast::<NSTextField>()
                    .expect("diagnostic field")
                    .isEnabled());
                assert_eq!(
                    control(w, TRACE)
                        .accessibilityLabel()
                        .expect("receiver accessibility label")
                        .to_string(),
                    "Traces receiver URL"
                );
                capture(w, &self.dir, "resources");
                reveal("settings-export-logs");
            }
            3 => {
                capture(w, &self.dir, "receivers");
                type_field(w, TRACE, "file:///fixture");
            }
            4 => {
                assert!(find_control(w, CHECK).is_none());
                type_field(w, TRACE, URL);
            }
            5 => {
                assert_eq!(
                    control(w, CHECK)
                        .accessibilityLabel()
                        .expect("receiver accessibility label")
                        .to_string(),
                    "Check Traces receiver"
                );
                press(w, CHECK);
            }
            6 => {
                if status() != "Receiver answered" {
                    return Some(step);
                }
                assert_eq!(
                    self.calls.lock().expect("receiver store").events,
                    ["save", "check"]
                );
                capture(w, &self.dir, "checked");
                w.setContentSize(objc2_foundation::NSSize::new(620., 570.));
            }
            7 => {
                reveal("settings-export-logs");
                type_field(w, TRACE, "");
                assert!(w.makeFirstResponder(None));
            }
            8 => {
                if status() != "Off" {
                    return Some(step);
                }
                assert_eq!(
                    self.calls.lock().expect("receiver store").events,
                    ["save", "check", "clear"]
                );
                assert!(find_control(w, CHECK).is_none());
                capture(w, &self.dir, "cleared-compact");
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
                "Diagnostics stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(95)).expect("driver interval"),
                    move || self.drive(next),
                )
                .expect("schedule driver");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Diagnostics passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let calls = Arc::new(Mutex::new(Calls::default()));
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_receivers(Fixture(calls.clone()))
        .with_diagnostics(|| Resources {
            at: Instant::now(),
            rates_ready: true,
            total: [3.5, 83886080., 300., 140.],
            processes: vec![Process {
                pid: 42,
                depth: 0,
                name: "Bruhs".into(),
                values: [3.5, 83886080., 300., 140.],
            }],
        });
    let model = desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "codex/fixture".into(),
        |_: &Path| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            _root: root,
            calls,
            dir,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 900, model)
}
