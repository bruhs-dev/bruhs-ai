#[path = "semantics.rs"]
pub mod semantics;

use super::{
    creation::{capture, type_field},
    mac::{control, enter, find_control, press, schedule_driver, send_key, test_window},
};
use bruhs_models::{
    agent_extensions::{
        QuotaWindow, UsageCreditChoice, UsageDashboardReport, UsageDashboardRequest,
        UsageLimitAccount, UsageLimitSnapshot, UsageManagementPage, UsageModelHistory, UsageTotal,
        THIS_COMPUTER,
    },
    EpochMs, Uuid,
};
use bruhs_peel::chat::{
    desktop_with_files, DesktopServices, FileStore, HubEdit, LimitHost, UsageKey, UsageSources,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSSecureTextField, NSTableView, NSTextView};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

fn now() -> i64 {
    EpochMs::now().as_millis() / 1000
}
#[derive(Default)]
struct Journal {
    dirty: bool,
    listener: Option<std::task::Waker>,
    linked: usize,
    before: Option<(String, usize)>,
}
type Revisions = Arc<Mutex<Journal>>;
struct Fixture {
    events: Revisions,
    id: Uuid,
    calls: Arc<Mutex<Vec<String>>>,
}
impl LimitHost for Fixture {
    fn watch(&self) -> Option<bruhs_peel::chat::UsageFeed> {
        let events = self.events.clone();
        Some(Box::new(move || {
            let events = events.clone();

            Box::pin(std::future::poll_fn(move |cx| {
                let mut state = events.lock().expect("usage journal");
                if std::mem::take(&mut state.dirty) {
                    return std::task::Poll::Ready(true);
                }

                state.listener = Some(cx.waker().clone());
                std::task::Poll::Pending
            }))
        }))
    }
    fn prices(&self, _: Option<&[String]>) -> bruhs_peel::chat::PriceBook {
        let calls = self.calls.clone();
        bruhs_peel::chat::PriceBook {
            names: vec!["This computer".into(), "Lab".into()],
            selected: [0, 1].into_iter().collect(),
            warning: None,
            read: Arc::new(|_| Ok(Default::default())),
            write: Arc::new(move |a| {
                let result = a.changes(a.rows.as_ref().expect("price baseline"));
                let changes = result.as_ref().expect("staged changes");
                assert_eq!(changes.len(), 1);
                assert_eq!(changes[0].model, "Orchard");
                assert_eq!(changes[0].edit.alias.as_deref(), Some("Orchard 2"));
                calls
                    .lock()
                    .expect("activity")
                    .push(format!("save {}", a.index));
                (None, result)
            }),
        }
    }
    fn sources(&self) -> Result<UsageSources, String> {
        let calls = self.calls.clone();
        Ok(UsageSources {
            hubs: vec![("Orchard".into(), "https://orchard.invalid".into())],
            sources: vec![("fixture".into(), "Test vault".into())],
            valid_url: |v| v == "https://new.invalid",
            valid_reference: |v| v == "op://vault/item/key",
            apply: Arc::new(move |edit| {
                let event = match edit {
                    HubEdit::Remove(0) => "remove",
                    HubEdit::Save {
                        url,
                        key: UsageKey::Device(token),
                        ..
                    } if url == "https://new.invalid" && token.expose() == "fixture-value" => {
                        "device"
                    }
                    _ => return Err("Unexpected source".into()),
                };
                calls.lock().expect("activity").push(event.into());
                Ok(())
            }),
        })
    }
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
fn history(request: UsageDashboardRequest, local: bool, changed: bool) -> UsageDashboardReport {
    let mut data = UsageDashboardReport {
        last_24h_ending_at: request.period.last_24h_ending_at,
        has_source: true,
        ..Default::default()
    };
    let (host, provider) = if local {
        (THIS_COMPUTER, "codex")
    } else {
        data.environments.push("Lab".into());
        ("Lab", "claude")
    };
    if request
        .environments
        .is_some_and(|names| !names.iter().any(|n| n == host))
    {
        return data;
    }
    if !local {
        data.notices.push("Lab has no price for Orchard.".into());
    }
    let end = request.period.last_24h_ending_at.unwrap_or_else(now);
    let today = bruhs_ui::calendar::wall_clock_from_instant(end * 1000, |_| 0)
        .expect("fixture date")
        .date();
    let offsets = if local {
        [0, 1, 2, 5, 6, 8, 9, 12, 13, 17, 20, 21].as_slice()
    } else {
        [1, 4, 8, 16].as_slice()
    };
    let mut detail = UsageModelHistory::default();
    for &delta in offsets {
        let input = if changed && delta == 0 {
            9000
        } else if local {
            500 + (delta * 83) % 460
        } else {
            200 + (delta * 217) % 520
        };
        let sample = UsageTotal {
            turns: 1,
            input,
            output: 80,
            cache_read: input * 2,
            cache_write: 12,
            estimated_usd: local.then_some(0.35),
            unpriced_turns: u64::from(!local),
            ..Default::default()
        };
        let day = today
            .checked_sub_days(delta)
            .expect("fixture day")
            .to_string();
        let hour = (end - 1).div_euclid(3600) * 3600 - i64::try_from(delta).expect("hour") * 3600;
        detail.by_day.insert(day.clone(), sample.clone());
        detail.by_hour.insert(hour, sample.clone());
        data.report
            .breakdown
            .by_day_provider
            .entry(day)
            .or_default()
            .insert(provider.into(), sample.clone());
        data.report
            .breakdown
            .by_hour_provider
            .entry(hour)
            .or_default()
            .insert(provider.into(), sample);
    }
    detail.total = bruhs_models::logic::usage_dashboard::rollup(detail.by_day.values());
    if local {
        use bruhs_models::agent_extensions::UsageSpeed;
        let b = &mut data.report.breakdown;
        b.cost_by_type.input = 2.10;
        b.cost_by_type.output = 1.40;
        b.cost_by_type.cache_read = 0.50;
        b.cost_by_type.cache_write = 0.20;
        b.cost_by_speed.insert(UsageSpeed::Standard, 2.8);
        b.cost_by_speed.insert(UsageSpeed::Fast, 1.4);
        b.fast_pricing.tier_priced_turns = 3;
        b.fast_pricing.standard_fallback_turns = 1;
        b.fast_pricing.premium_usd = 0.48;
        b.cli_costs.entry(provider.into()).or_default().add(5.72);
        detail.cost_by_type = b.cost_by_type.clone();
        detail.cost_by_speed = b.cost_by_speed.clone();
        detail.fast_pricing = b.fast_pricing.clone();
    } else {
        data.report.breakdown.fast_pricing.unpriced_turns = 2;
    }
    data.report.by_day.clone_from(&detail.by_day);
    data.report.by_hour.clone_from(&detail.by_hour);
    data.report
        .by_model
        .insert("Orchard".into(), detail.total.clone());
    data.report
        .breakdown
        .model_details
        .entry(provider.into())
        .or_default()
        .insert("Orchard".into(), detail);
    data
}
struct Scene {
    events: Revisions,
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
            "usage-account-0",
            "usage-limit-email",
            "usage-limit-review",
            "usage-limit-cancel",
            "usage-limit-review",
            "usage-limit-confirm",
            "usage-account-0",
            "usage-limit-accounts",
            "usage-limit-filter",
            "usage-limit-accounts",
            "usage-body",
            "usage-model-list",
            "usage-model-report",
            "usage-model-list",
            "usage-by-time",
            "usage-body",
            "usage-body",
            "usage-environment-list",
            "usage-environments-done",
            "usage-body",
            "usage-limit-accounts",
            "usage-hubs",
            "usage-hub-url",
            "usage-hub-key",
            "usage-hub-save",
            "usage-hubs",
            "usage-hub-cancel",
            "usage-hubs",
            "usage-hub-remove",
            "usage-hubs",
            "usage-limit-accounts",
            "usage-chart",
            "usage-interval",
            "usage-chart",
            "usage-interval",
            "usage-inspect",
            "usage-ranked-models",
            "usage-model-report",
            "usage-ranked-models",
            "usage-time-report",
            "usage-prices",
            "usage-price-add",
            "usage-price-select",
            "usage-price-add",
            "usage-price-model",
            "price-alias",
            "usage-price-alias",
            "usage-price-stage",
            "usage-price-list",
            "price-status",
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
                press(w, key);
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
                semantics::check_theme_font(w, "usage-limit-prompt", key);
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
                semantics::check_named_button(w, "usage-limit-provider", "usage-refresh");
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
            11 => {
                let body = control(w, key)
                    .downcast::<NSTextView>()
                    .expect("native usage control")
                    .string()
                    .to_string();
                if !body.contains("16 turns") {
                    return Some(step);
                }
                assert!(
                    body.contains("codex: Orchard") && body.contains("claude: Orchard"),
                    "{body}"
                );
                capture(w, &self.dir, "tokens");
                w.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
                return Some(32);
            }
            12 => select(key),
            13 => {
                let detail = control(w, key)
                    .downcast::<NSTextView>()
                    .expect("native usage control")
                    .string()
                    .to_string();
                assert!(
                    detail.contains("Cache read") && detail.contains("1 turns"),
                    "{detail}"
                );
                capture(w, &self.dir, "model");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            14 => send_key(w, "\u{1b}", 53, Mod::empty()),
            15 => press(w, key),
            16 => {
                capture(w, &self.dir, "days");
                press(w, "usage-day");
            }
            17 => {
                let report = control(w, key)
                    .downcast::<NSTextView>()
                    .expect("native usage control")
                    .string()
                    .to_string();
                if !report.contains("16 turns") {
                    return Some(step);
                }
                assert!(report.contains("UTC"));
                capture(w, &self.dir, "hours");
                press(w, "usage-environments");
            }
            18 => {
                capture(w, &self.dir, "environments");
                let table = control(w, key)
                    .downcast::<NSTableView>()
                    .expect("native usage control");
                assert!(w.makeFirstResponder(Some(&table)));
                for _ in 0..2 {
                    if table.selectedRow() == 1 {
                        break;
                    }
                    send_key(w, "\u{f701}", 125, Mod::empty());
                }
                assert_eq!(table.selectedRow(), 1);
                enter(w);
            }
            19 => press(w, key),
            20 => {
                let report = control(w, key)
                    .downcast::<NSTextView>()
                    .expect("native usage control")
                    .string()
                    .to_string();
                if !report.contains("4 turns") {
                    return Some(step);
                }
                assert!(
                    report.starts_with("Lab\n") && !report.contains("16 turns"),
                    "{report}"
                );
                capture(w, &self.dir, "linked");
                send_key(w, "l", 37, Mod::empty());
            }
            21 => press(w, "usage-sources"),
            22 => {
                capture(w, &self.dir, "sources");
                press(w, "usage-hub-add");
            }
            23 => type_field(w, key, "Hub URL", "https://new.invalid"),
            24 => {
                let field = control(w, key)
                    .downcast::<NSSecureTextField>()
                    .expect("native masked hub key");
                assert!(w.makeFirstResponder(Some(&field)));
                type_field(w, key, "Management key", "fixture-value");
            }
            25 => {
                capture(w, &self.dir, "add-hub");
                press(w, key);
            }
            26 => {
                assert_eq!(
                    self.calls
                        .lock()
                        .expect("activity")
                        .last()
                        .expect("saved hub"),
                    "device"
                );
                select(key);
            }
            27 => {
                capture(w, &self.dir, "remove-hub");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            28 => {
                assert_eq!(
                    self.calls
                        .lock()
                        .expect("activity")
                        .last()
                        .expect("saved hub"),
                    "device"
                );
                select(key);
            }
            29 => press(w, key),
            30 => {
                assert_eq!(
                    self.calls
                        .lock()
                        .expect("activity")
                        .last()
                        .expect("removed hub"),
                    "remove"
                );
                press(w, "usage-hub-back");
            }
            31 => {
                press(w, "usage-limit-environment");
                return Some(41);
            }
            41 => press(w, key),
            42 => {
                capture(w, &self.dir, "prices");
                press(w, "usage-price-targets");
            }
            43 => {
                capture(w, &self.dir, "price-destinations");
                press(w, "price-select-done");
            }
            44 => press(w, key),
            45 => {
                type_field(w, key, "Model ID", "Orchard");
            }
            46 => {
                capture(w, &self.dir, "price-rates");
                press(w, key);
            }
            47 => {
                assert!(w.makeFirstResponder(Some(&control(w, key))));
                type_field(w, key, "Count as model ID", "Orchard 2");
            }
            48 => {
                capture(w, &self.dir, "price-alias");
                press(w, key);
            }
            49 => {
                capture(w, &self.dir, "price-staged");
                press(w, "usage-price-save");
            }
            50 => {
                capture(w, &self.dir, "price-saved");
                let writes = self
                    .calls
                    .lock()
                    .expect("activity")
                    .iter()
                    .filter(|v| v.starts_with("save "))
                    .cloned()
                    .collect::<Vec<_>>();
                assert_eq!(writes, ["save 0", "save 1"]);
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            51 => return None,
            32 => {
                capture(w, &self.dir, "history");
                assert!(w.makeFirstResponder(Some(&control(w, key))));
                send_key(w, "\u{f702}", 123, Mod::empty());
            }
            33 => {
                let text = control(w, key)
                    .downcast::<objc2_app_kit::NSTextField>()
                    .expect("chart value")
                    .stringValue()
                    .to_string();
                assert!(text.contains("Codex") && text.contains("tokens"), "{text}");
                let mut events = self.events.lock().expect("usage journal");
                if let Some((previous, linked)) = &events.before {
                    assert_eq!(events.linked, *linked);
                    if text == *previous {
                        return Some(step);
                    }
                    assert!(text.contains("Codex 27,092 tokens"), "{text}");
                    events.before = None;
                    drop(events);
                    capture(w, &self.dir, "journal");
                } else {
                    let Some(listener) = events.listener.take() else {
                        return Some(step);
                    };
                    capture(w, &self.dir, "interval");
                    events.dirty = true;
                    events.before = Some((text, events.linked));
                    drop(events);
                    listener.wake();
                    return Some(step);
                }
                press(w, "usage-cost");
            }
            34 => {
                assert!(w.makeFirstResponder(Some(&control(w, key))));
                send_key(w, "\u{f702}", 123, Mod::empty());
            }
            35 => {
                let text = control(w, key)
                    .downcast::<objc2_app_kit::NSTextField>()
                    .expect("chart value")
                    .stringValue()
                    .to_string();
                assert!(text.contains("Claude Code Unpriced"), "{text}");
                for (key, expected) in [
                    ("usage-fast", "$1.40"),
                    ("usage-premium", "$0.48"),
                    ("usage-cli-codex", "$5.72"),
                ] {
                    let label = control(w, key)
                        .downcast::<objc2_app_kit::NSTextField>()
                        .expect("usage cost line")
                        .stringValue()
                        .to_string();
                    assert!(label.contains(expected), "{label}");
                }
                capture(w, &self.dir, "cost");
                press(w, "usage-tokens");
                return Some(37);
            }
            37 => select(key),
            38 => {
                capture(w, &self.dir, "ranked-detail");
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            39 => {
                let table = control(w, key)
                    .downcast::<NSTableView>()
                    .expect("usage models");
                assert!(table.selectedRow() >= 0);
                press(w, "usage-by-time");
            }
            40 => {
                capture(w, &self.dir, "by-day");
                press(w, "usage-by-model");
                w.setContentSize(objc2_foundation::NSSize::new(410., 570.));
                return Some(36);
            }
            36 => {
                press(w, key);
                return Some(12);
            }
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
    let events = Revisions::default();
    let local = events.clone();
    let remote = events.clone();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_usage_history(move |q| {
            Ok(history(
                q,
                true,
                local.lock().expect("usage journal").before.is_some(),
            ))
        })
        .with_linked_usage(move |q| {
            remote.lock().expect("usage journal").linked += 1;
            history(q, false, false)
        })
        .with_usage_limits(Fixture {
            events: events.clone(),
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
            events,
            _root: root,
            calls,
            dir,
            deadline: Instant::now() + Duration::from_secs(14),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 900, model)
}
