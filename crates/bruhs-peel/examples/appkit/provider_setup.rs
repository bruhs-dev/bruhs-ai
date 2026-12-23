use super::{
    creation::capture,
    local_inbox::type_field,
    mac::{control, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::{agent::AgentProvider, agent_extensions::AcpInstance};
use bruhs_peel::{
    chat::{
        desktop_with_files, CustomRuntime, DesktopServices, FileStore, RegistryAgent,
        RegistryCatalog, RuntimeCheck, RuntimeHost, RuntimeInventory, RuntimeState,
    },
    terminal::{Shell, Status},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags as Mod, NSTableView, NSTextField, NSWindow,
};
use objc2_foundation::{NSObjectProtocol, NSString};
const MARKER: &str = "local-synthetic-only";

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Calls {
    attempts: AtomicUsize,
    prepares: AtomicUsize,
    guides: AtomicUsize,
    tabs: AtomicUsize,
    custom: std::sync::Mutex<Option<AcpInstance>>,
}

#[derive(Default)]
pub(super) struct Fixture(Arc<Calls>);

struct Release(Arc<Calls>);

impl RegistryAgent for Release {
    fn name(&self) -> &str {
        "Pear Agent"
    }
    fn description(&self) -> &str {
        "A synthetic provider for the Orchard project."
    }
    fn origin(&self) -> bruhs_models::agent_extensions::RegistryOrigin {
        use bruhs_models::agent_extensions::{RegistryDefaults, RegistryOrigin};
        RegistryOrigin {
            agent_id: "orchard.pear".into(),
            version: "1.3.8".into(),
            distribution: "Binary".into(),
            executable_override: None,
            auth_method_id: None,
            defaults: Some(RegistryDefaults {
                args: vec!["--example".into()],
                environment: std::collections::BTreeMap::from([("COLOUR".into(), "purple".into())]),
            }),
        }
    }
    fn search_rank(&self, q: &str) -> Option<u8> {
        self.name()
            .to_ascii_lowercase()
            .contains(&q.to_ascii_lowercase())
            .then_some(0)
    }
    fn prepare(&self, stop: &std::sync::atomic::AtomicBool) -> io::Result<String> {
        assert!(!stop.load(SeqCst));
        self.0.prepares.fetch_add(1, SeqCst);
        Ok("/fixtures/managed-pear".into())
    }
}

impl RuntimeHost for Fixture {
    fn offers_registry(&self) -> bool {
        true
    }
    fn registry(&self, _: bool) -> io::Result<RegistryCatalog> {
        Ok(RegistryCatalog {
            cached: true,
            added: HashSet::new(),
            agents: vec![Arc::new(Release(self.0.clone()))],
        })
    }

    fn inventory(&self) -> RuntimeInventory {
        let stored = self.0.custom.lock().expect("provider data");
        RuntimeInventory {
            builtin: self.check(),
            custom: Some(Ok(stored
                .iter()
                .cloned()
                .map(|instance| CustomRuntime {
                    instance,
                    status: Some(RuntimeState::Ready),
                })
                .collect())),
        }
    }

    fn edit_instance(
        &self,
        before: Option<&AcpInstance>,
        next: Option<&AcpInstance>,
    ) -> io::Result<()> {
        let mut stored = self.0.custom.lock().expect("provider data");
        assert_eq!(stored.as_ref(), before);
        if let Some(item) = next {
            assert_eq!(item.id, "pear-agent");
            assert_eq!(item.command, "/fixtures/pear-agent");
        }
        *stored = next.cloned();
        drop(stored);
        Ok(())
    }

    fn supports_device_values(&self) -> bool {
        true
    }

    fn edit_instance_with_values(
        &self,
        before: Option<&AcpInstance>,
        next: Option<&AcpInstance>,
        values: std::collections::BTreeMap<bruhs_models::Uuid, peel::SecretText>,
    ) -> io::Result<()> {
        if let Some(instance) = next {
            let bruhs_models::agent_extensions::AcpVariable::Device { revision } =
                &instance.environment["ORCHARD_TOKEN"]
            else {
                panic!("missing device setting")
            };
            assert_eq!(values.len(), 1);
            assert!(values[revision].expose() == MARKER);
            assert!(!format!("{instance:?}").contains(MARKER));
            assert_eq!(instance.modes["plan"], "inspect");
            assert_eq!(instance.model_config_id.as_deref(), Some("agent-model"));
        } else {
            assert!(values.is_empty());
        }
        self.edit_instance(before, next)
    }

    fn offers_setup(&self) -> bool {
        true
    }
    fn disabled(&self) -> io::Result<HashSet<AgentProvider>> {
        Ok(HashSet::new())
    }
    fn set_enabled(&self, _: AgentProvider, _: bool) -> io::Result<()> {
        unreachable!()
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        [
            AgentProvider::Claude,
            AgentProvider::Codex,
            AgentProvider::Cursor,
        ]
        .into_iter()
        .map(|provider| RuntimeCheck {
            provider,
            state: match provider {
                AgentProvider::Codex if self.0.attempts.load(SeqCst) < 2 => RuntimeState::SignedOut,
                AgentProvider::Cursor => RuntimeState::NotInstalled,
                _ => RuntimeState::Ready,
            },
            version: None,
            models: None,
        })
        .collect()
    }
    fn sign_in(&self, provider: AgentProvider) -> bool {
        assert_eq!(provider, AgentProvider::Codex);
        self.0.attempts.fetch_add(1, SeqCst) == 1
    }
    fn open_guide(&self, provider: AgentProvider) -> bool {
        assert_eq!(provider, AgentProvider::Cursor);
        self.0.guides.fetch_add(1, SeqCst);
        true
    }
    fn setup_command(&self, provider: AgentProvider, login: bool) -> Option<String> {
        assert_eq!((provider, login), (AgentProvider::Cursor, false));
        Some("fixture install cursor".into())
    }
}

struct Prompt;
impl Shell for Prompt {
    fn poll(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<Status, String>> {
        std::task::Poll::Pending
    }
    fn input(&mut self, _: peel::DocumentKey) -> Result<(), String> {
        unreachable!()
    }
    fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
        Ok(())
    }
    fn screen(&self) -> peel::TextSnapshot {
        let mut text = peel::TextBuffer::default();
        text.push("$ fixture install cursor");
        text.snapshot()
    }
    fn title(&self) -> String {
        "Setup".into()
    }
}

struct Scene {
    _root: bruhs_os::temp::TempDir,
    calls: Arc<Calls>,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn pair(&self, w: &NSWindow, name: &str) {
        capture(w, &self.dir, name);
        w.setContentSize(objc2_foundation::NSSize::new(610., 570.));
        capture(w, &self.dir, &format!("narrow-{name}"));
        w.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
    }

    fn variable(&self, w: &NSWindow) {
        let arrival = Instant::now();
        press(w, "acp-add-variable");
        assert_eq!(
            control(w, "acp-editor-close")
                .accessibilityLabel()
                .expect("spoken close action")
                .to_string(),
            "Close provider dialog"
        );
        assert_eq!(
            control(w, "acp-command")
                .downcast::<NSTextField>()
                .expect("provider command remains visible")
                .stringValue()
                .to_string(),
            "/fixtures/pear-agent"
        );
        super::creation::type_field(w, "acp-variable-name", "Variable name", "ORCHARD_TOKEN");
        let field = control(w, "acp-variable-secret")
            .downcast::<NSTextField>()
            .expect("sensitive variable");
        assert!(field.isKindOfClass(objc2::class!(NSSecureTextField)));
        assert!(field.stringValue().is_empty());
        type_field(w, "acp-variable-secret", MARKER);
        let exposed = NSAccessibility::accessibilityValue(&*field).is_some_and(|value| {
            let object: &objc2::runtime::AnyObject = &value;
            object
                .downcast_ref::<NSString>()
                .is_some_and(|s| s.to_string().contains(MARKER))
        });
        assert!(!exposed, "Unexpected credential in accessibility");
        println!(
            "AppKit ACP open and type masked variable {:?}",
            arrival.elapsed()
        );
        self.pair(w, "variable");
        assert!(w.makeFirstResponder(Some(&field)));
        super::mac::enter(w);
        assert!(find_control(w, "acp-variable-secret").is_none());
        let list = control(w, "acp-variables")
            .downcast::<NSTableView>()
            .expect("custom provider variables");
        capture(w, &self.dir, "custom-staged");
        let cell = list
            .viewAtColumn_row_makeIfNecessary(0, 0, true)
            .expect("staged variable");
        let views = cell.subviews().to_vec();
        let mut named = false;
        for view in views.iter().chain(std::iter::once(&cell)) {
            let label = view.accessibilityLabel().map(|label| label.to_string());
            let value = view.accessibilityValue().and_then(|value| {
                let object: &objc2::runtime::AnyObject = &value;
                object.downcast_ref::<NSString>().map(|s| s.to_string())
            });
            for text in [label, value].into_iter().flatten() {
                assert!(!text.contains(MARKER));
                named |= text.contains("ORCHARD_TOKEN");
            }
        }
        assert!(
            named,
            "The variable row must expose its name to accessibility"
        );
    }
    fn reopen(&self, w: &NSWindow) {
        let list = control(w, "acp-variables")
            .downcast::<NSTableView>()
            .expect("restored variables");
        assert!(w.makeFirstResponder(Some(&list)));
        super::mac::send_key(w, "\u{f701}", 125, Mod::empty());
        super::mac::enter(w);
        let field = control(w, "acp-variable-secret")
            .downcast::<NSTextField>()
            .expect("masked saved value");
        assert!(field.isKindOfClass(objc2::class!(NSSecureTextField)));
        assert!(field.stringValue().is_empty());
        capture(w, &self.dir, "variable-saved");
        assert!(w.makeFirstResponder(Some(&field)));
        super::mac::send_key(w, "\u{1b}", 53, Mod::empty());
        assert!(find_control(w, "acp-variable-secret").is_none());
        assert!(w.firstResponder().as_deref() == Some(&*control(w, "acp-variables")));
    }

    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "settings-providers",
            "provider-select-codex",
            "provider-sign-in",
            "provider-terminal",
            "provider-state",
            "provider-guide",
            "provider-install",
            "terminal",
            "settings-providers",
            "acp-add-provider",
            "acp-command",
            "acp-name",
            "acp-providers",
            "acp-command",
            "acp-name",
            "acp-confirm-remove",
            "acp-add-provider",
            "acp-registry-results",
            "acp-registry-confirm",
            "acp-registry-executable",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let enabled = |key| {
            control(w, key)
                .downcast::<NSButton>()
                .expect("setup button")
                .isEnabled()
        };
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 | 2 => press(w, ready[step]),
            3 => {
                if !enabled(ready[step]) {
                    return Some(step);
                }
                let button = control(w, ready[step]);
                assert_eq!(
                    button
                        .accessibilityLabel()
                        .expect("spoken setup action")
                        .to_string(),
                    "Sign in Codex"
                );
                capture(w, &self.dir, "signed-out");
                press(w, ready[step]);
            }
            4 => {
                assert_eq!(self.calls.attempts.load(SeqCst), 1);
                assert!(find_control(w, "provider-error").is_some());
                capture(w, &self.dir, "retry");
                press(w, "provider-sign-in");
            }
            5 => {
                if find_control(w, "provider-sign-in").is_some() {
                    return Some(step);
                }
                assert_eq!(self.calls.attempts.load(SeqCst), 2);
                assert!(find_control(w, "provider-error").is_none());
                capture(w, &self.dir, "ready");
                w.setContentSize(objc2_foundation::NSSize::new(610., 570.));
                press(w, "provider-picker");
                press(w, "provider-select-cursor");
            }
            6 => {
                capture(w, &self.dir, "missing");
                press(w, ready[step]);
            }
            7 => {
                if !enabled(ready[step]) {
                    return Some(step);
                }
                assert_eq!(self.calls.guides.load(SeqCst), 1);
                w.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
                press(w, ready[step]);
            }
            8 => {
                assert_eq!(self.calls.tabs.load(SeqCst), 1);
                capture(w, &self.dir, "prefilled");
                assert!(shortcut(w, ",", 43, false));
            }
            9 => press(w, ready[step]),
            10 => {
                if !enabled(ready[step]) {
                    return Some(step);
                }
                press(w, ready[step]);
            }
            11 => {
                super::local_inbox::type_field(w, "acp-command", "/fixtures/pear-agent");
                press(w, "acp-source-kiro");
                assert!(find_control(w, "acp-args").is_none());
                capture(w, &self.dir, "kiro");
                press(w, "acp-source-command");
                let field = control(w, "acp-command")
                    .downcast::<objc2_app_kit::NSTextField>()
                    .expect("restored command");
                assert_eq!(field.stringValue().to_string(), "/fixtures/pear-agent");
                self.pair(w, "custom-command");
                self.variable(w);
                press(w, "acp-next");
            }
            12 => {
                super::local_inbox::type_field(w, "acp-name", "Pear Agent");
                self.pair(w, "custom-details");
                press(w, "acp-modes");
                assert!(control(w, "acp-default")
                    .downcast::<NSTextField>()
                    .expect("Default mode selector")
                    .currentEditor()
                    .is_some());
                super::mac::send_key(w, "\t", 48, Mod::empty());
                super::creation::type_field(w, "acp-plan", "Plan", "inspect");
                super::mac::send_key(w, "\u{19}", 48, Mod::Shift);
                assert!(control(w, "acp-default")
                    .downcast::<NSTextField>()
                    .expect("Default mode selector")
                    .currentEditor()
                    .is_some());
                self.pair(w, "modes");
                type_field(w, "acp-model-option", "agent-model");
                capture(w, &self.dir, "custom-options");
                press(w, "acp-modes");
                press(w, "acp-save");
            }
            13 => {
                let list = control(w, "acp-providers")
                    .downcast::<objc2_app_kit::NSTableView>()
                    .expect("custom providers");
                let cell = list
                    .viewAtColumn_row_makeIfNecessary(0, 0, true)
                    .expect("custom row");
                let visible = cell.subviews().to_vec();
                let found = visible.iter().chain(std::iter::once(&cell)).any(|v| {
                    v.accessibilityLabel()
                        .is_some_and(|label| label.to_string().contains("Pear Agent"))
                });
                capture(w, &self.dir, "custom-list");
                assert!(
                    found,
                    "custom provider should identify the editable row or its switch"
                );
                assert!(w.makeFirstResponder(Some(&list)));
                super::mac::send_key(
                    w,
                    "\u{f701}",
                    125,
                    objc2_app_kit::NSEventModifierFlags::empty(),
                );
                capture(w, &self.dir, "custom-list");
                super::mac::enter(w);
            }
            14 => {
                w.setContentSize(objc2_foundation::NSSize::new(610., 570.));
                self.reopen(w);
                press(w, "acp-next");
            }
            15 => {
                capture(w, &self.dir, "custom-compact");
                press(w, "acp-remove");
            }
            16 => {
                capture(w, &self.dir, "custom-remove");
                press(w, "acp-confirm-remove");
            }
            17 => {
                if find_control(w, "acp-providers").is_some() {
                    return Some(step);
                }
                assert!(self.calls.custom.lock().expect("provider data").is_none());
                assert_eq!(self.calls.attempts.load(SeqCst), 2);
                assert_eq!(self.calls.tabs.load(SeqCst), 1);
                if !enabled(ready[step]) {
                    return Some(step);
                }
                w.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
                press(w, ready[step]);
                type_field(w, "acp-command", "/fixtures/before");
                press(w, "acp-source-registry");
            }
            18 => {
                assert!(control(w, "acp-registry-query")
                    .downcast::<NSTextField>()
                    .expect("registry text field")
                    .currentEditor()
                    .is_some());
                let started = Instant::now();
                super::creation::type_field(w, "acp-registry-query", "Search ACP Registry", "pear");
                println!("AppKit ACP filter registry {:?}", started.elapsed());
                self.pair(w, "registry-search");
                let field = control(w, "acp-registry-query");
                assert!(w.makeFirstResponder(Some(&field)));
                super::mac::send_key(w, "\u{f701}", 125, Mod::empty());
                super::mac::enter(w);
            }
            19 => {
                assert_eq!(self.calls.prepares.load(SeqCst), 0);
                assert_eq!(
                    control(w, ready[step])
                        .accessibilityLabel()
                        .expect("registry accessibility label")
                        .to_string(),
                    "Prepare release"
                );
                self.pair(w, "registry-review");
                press(w, ready[step]);
            }
            20 => {
                assert_eq!(self.calls.prepares.load(SeqCst), 1);
                assert!(control(w, ready[step])
                    .downcast::<NSTextField>()
                    .expect("registry text field")
                    .currentEditor()
                    .is_some());
                super::creation::type_field(
                    w,
                    ready[step],
                    "Executable override",
                    "/fixtures/override",
                );
                type_field(w, "acp-registry-auth-method", "token");
                self.pair(w, "registry-managed");
                press(w, "acp-back-registry");
                press(w, "acp-registry-back");
                assert_eq!(
                    control(w, "acp-command")
                        .downcast::<NSTextField>()
                        .expect("registry text field")
                        .stringValue()
                        .to_string(),
                    "/fixtures/before"
                );
                press(w, "acp-cancel");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "acp-add-provider")));
                assert!(self
                    .calls
                    .custom
                    .lock()
                    .expect("synthetic provider")
                    .is_none());
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(mut self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Provider setup stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            if next != step {
                self.deadline = Instant::now() + Duration::from_secs(14);
            }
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
            println!("AppKit Provider setup passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let calls = Arc::new(Calls::default());
    let tabs = calls.clone();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_runtimes(Fixture(calls.clone()))
        .with_terminal(move |loc| {
            assert_eq!(loc.prefill.as_deref(), Some("fixture install cursor"));
            assert!(loc.script.is_none());
            tabs.tabs.fetch_add(1, SeqCst);
            Box::new(Prompt)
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
