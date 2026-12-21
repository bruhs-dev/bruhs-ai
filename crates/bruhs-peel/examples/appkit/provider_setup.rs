use super::{
    creation::capture,
    mac::{control, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::{agent::AgentProvider, agent_extensions::AcpInstance};
use bruhs_peel::{
    chat::{
        desktop_with_files, CustomRuntime, DesktopServices, FileStore, RuntimeCheck, RuntimeHost,
        RuntimeInventory, RuntimeState,
    },
    terminal::{Shell, Status},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton};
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
    guides: AtomicUsize,
    tabs: AtomicUsize,
    custom: std::sync::Mutex<Option<AcpInstance>>,
}

#[derive(Default)]
pub(super) struct Fixture(Arc<Calls>);

impl RuntimeHost for Fixture {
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
                capture(w, &self.dir, "custom-command");
                press(w, "acp-next");
            }
            12 => {
                super::local_inbox::type_field(w, "acp-name", "Pear Agent");
                capture(w, &self.dir, "custom-details");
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
                "Provider setup stalled at {step}"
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
