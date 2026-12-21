use super::{
    creation::capture,
    mac::{control, enter, find_control, press, schedule_driver, send_key, test_window},
};
use bruhs_models::{
    agent_extensions::{
        QuotaWindow, UsageCreditChoice, UsageLimitAccount, UsageLimitSnapshot, UsageManagementPage,
    },
    EpochMs, Uuid,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, LimitHost};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSTableView, NSTextView};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

fn now() -> i64 {
    EpochMs::now().as_millis() / 1000
}
struct Fixture {
    id: Uuid,
    calls: Arc<Mutex<Vec<String>>>,
}
impl LimitHost for Fixture {
    fn read(
        &self,
        env: Option<&str>,
        provider: Option<&str>,
    ) -> Result<UsageLimitSnapshot, String> {
        self.calls
            .lock()
            .expect("fixture activity")
            .push(format!("{env:?} {provider:?}"));
        let mut accounts = vec![];
        for (name, used) in [("orchard", 80.), ("grove", 20.)] {
            let email = format!("{name}@example.invalid");
            accounts.push(UsageLimitAccount {
                provider: "Codex".into(),
                label: email.clone(),
                email: Some(email),
                workspace: Some("Orchard".into()),
                on_device: true,
                via: vec![],
                zero_spend_cap: false,
                plan: Some("Pro".into()),
                sources: vec![],
                windows: vec![QuotaWindow {
                    window_id: None,
                    provider: "Codex".into(),
                    account: name.into(),
                    name: "Session".into(),
                    used_percent: used,
                    duration_minutes: Some(300),
                    resets_at: Some(now() + 3600),
                    observed_at: now() - 60,
                }],
                credits: 1,
                reset: Some(UsageCreditChoice {
                    handle: self.id,
                    hub: "Test subscription".into(),
                    expires: 0,
                }),
            });
        }
        Ok(UsageLimitSnapshot {
            accounts,
            providers: vec!["Codex".into()],
            environments: vec!["Lab".into()],
            notices: vec![],
            external: [
                "file:///fixture",
                "https://a:b@fixture.invalid",
                "https://fixture.invalid/usage",
            ]
            .into_iter()
            .map(|url| UsageManagementPage {
                label: "External".into(),
                url: url.into(),
                sources: vec![],
            })
            .collect(),
        })
    }
    fn redeem(&self, handle: Uuid) -> Result<String, String> {
        assert_eq!(handle, self.id);
        self.calls
            .lock()
            .expect("fixture activity")
            .push("redeem".into());
        Ok("Reset complete".into())
    }
    fn manage(&self, url: &str) -> bool {
        self.calls
            .lock()
            .expect("fixture activity")
            .push(url.into());
        true
    }
}
struct Scene {
    _root: bruhs_os::temp::TempDir,
    calls: Arc<Mutex<Vec<String>>>,
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let key = [
            "usage",
            "usage-limit-accounts",
            "usage-limit-email",
            "usage-limit-review",
            "usage-limit-cancel",
            "usage-limit-review",
            "usage-limit-confirm",
            "usage-limit-accounts",
            "usage-limit-accounts",
            "usage-limit-filter",
            "usage-limit-accounts",
            "usage-body",
            "usage-limit-accounts",
        ][step];
        if find_control(w, key).is_none() {
            return Some(step);
        }
        let read = || {
            control(w, "usage-limit-detail")
                .downcast::<NSTextView>()
                .expect("usage detail")
                .string()
                .to_string()
        };
        let select = |key| {
            let table = control(w, key)
                .downcast::<NSTableView>()
                .expect("usage rows");
            assert!(w.makeFirstResponder(Some(&table)));
            send_key(w, "\u{f701}", 125, Mod::empty());
            enter(w);
        };
        match step {
            0 => press(w, key),
            1 => {
                capture(w, &self.dir, "accounts");
                select(key);
            }
            2 => {
                assert!(!read().contains('@'));
                capture(w, &self.dir, "private");
                press(w, key);
            }
            3 => {
                assert!(read().contains("@example.invalid"));
                press(w, key);
            }
            4 => {
                capture(w, &self.dir, "review");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            5 => {
                assert_eq!(self.calls.lock().expect("activity").len(), 1);
                press(w, key);
            }
            6 => press(w, key),
            7 => {
                assert_eq!(
                    self.calls.lock().expect("activity").as_slice(),
                    ["None None", "redeem", "None None"]
                );
                assert!(find_control(w, "usage-limit-result").is_some());
                w.setContentSize(objc2_foundation::NSSize::new(410., 570.));
            }
            8 => {
                capture(w, &self.dir, "compact");
                press(w, "usage-limit-provider");
            }
            9 => {
                let table = control(w, key)
                    .downcast::<NSTableView>()
                    .expect("providers");
                assert!(w.makeFirstResponder(Some(&table)));
                for _ in 0..2 {
                    if table.selectedRow() == 1 {
                        break;
                    }
                    send_key(w, "\u{f701}", 125, Mod::empty());
                }
                assert_eq!(table.selectedRow(), 1);
                capture(w, &self.dir, "providers");
                enter(w);
            }
            10 => {
                assert_eq!(
                    self.calls
                        .lock()
                        .expect("activity")
                        .last()
                        .map(String::as_str),
                    Some("None Some(\"Codex\")")
                );
                capture(w, &self.dir, "filtered");
                send_key(w, "t", 17, Mod::empty());
            }
            11 => send_key(w, "l", 37, Mod::empty()),
            12 => return None,
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Usage limits stalled at {step}"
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
            println!("AppKit Usage limits passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_usage_history(|_| Ok(Default::default()))
        .with_usage_limits(Fixture {
            id: Uuid::new_v4(),
            calls: calls.clone(),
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
