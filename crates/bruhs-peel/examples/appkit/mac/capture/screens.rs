use super::super::*;
use bruhs_models::connections::{ConnectionAttempt, ServiceConnection, ServiceProvider};
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    ids::ThreadId,
    local_tools::{DeviceCommand, DeviceInventory, GrantRequest, LocalToolsSnapshot},
    workbench_handoff::{WorkItemHandoff, WorkItemHandoffRequest},
};
use bruhs_peel::{
    chat::{
        desktop_with_files,
        devices::{Host, Remote},
        About, DesktopServices, FileStore, WorkbenchHost,
    },
    AccountHost, VaultHost, VaultProblem, VaultReply, VaultRequest,
};
use objc2_foundation::NSSize;
use std::{path::PathBuf, sync::Arc};

const DOWN: (&str, u16) = ("\u{f701}", 125);

pub(super) fn requested() -> Option<NSSize> {
    let mut args = std::env::args().skip_while(|arg| arg != "--screens");
    args.next()?;
    let mut number = || {
        args.next()
            .expect("screen size")
            .parse()
            .expect("whole points")
    };
    Some(NSSize::new(number(), number()))
}

struct Devices;

impl Host for Devices {
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        Ok(LocalToolsSnapshot::default())
    }
    fn set_grant(&self, _: GrantRequest, _: Option<&str>) -> Result<(), String> {
        unreachable!("the screens change no access")
    }
    fn inventory(&self, _: &str) -> Result<DeviceInventory, String> {
        unreachable!("the screens scan no devices")
    }
    fn power(&self, _: DeviceCommand) -> Result<(), String> {
        unreachable!("the screens change no devices")
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        Err("Simulators are unavailable in this fixture.".into())
    }
    fn remote(&self, _: Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!("the screens change no simulators")
    }
}

struct Loading;

impl VaultHost for Loading {
    fn vault(&self, _: &VaultRequest) -> Result<VaultReply, VaultProblem> {
        loop {
            std::thread::park();
        }
    }
}

struct Accounts;

impl AccountHost for Accounts {
    fn list(&self) -> Result<Vec<ServiceConnection>, String> {
        unreachable!("the screens keep Connected accounts closed")
    }
    fn sign_in(&self, _: ServiceProvider, _: Option<&str>) -> Result<String, String> {
        unreachable!("the screens sign in to nothing")
    }
    fn attempt(&self, _: &str) -> Result<ConnectionAttempt, String> {
        unreachable!("the screens sign in to nothing")
    }
    fn cancel(&self, _: &str) {}
    fn disconnect(&self, _: ServiceProvider, _: &str) -> Result<(), String> {
        unreachable!("the screens disconnect nothing")
    }
}

struct Workbench;

impl WorkbenchHost for Workbench {
    fn app_url(&self) -> Option<url::Url> {
        url::Url::parse("http://127.0.0.1:9/api/workbench/ui").ok()
    }
    fn prepare(&self, _: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        unreachable!("the screens prepare no agent work")
    }
    fn latest_run(&self, _: &str) -> Result<Option<(ThreadId, String)>, String> {
        Ok(None)
    }
    fn open(&self, _: &ThreadId) -> Result<(), String> {
        unreachable!("the screens open no agent work")
    }
}

pub(super) fn run(
    directory: PathBuf,
    size: NSSize,
    records: &std::path::Path,
) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop.json");
    std::fs::copy(records, &path)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path)
        .with_voice_devices(crate::voice::Microphones)
        .with_runtimes(crate::runtimes::Fixture::default())
        .with_code(crate::code::Fixture)
        .with_workbench(Workbench)
        .with_devices(Devices)
        .with_automations(crate::automations::scheduled_host(root.path().into()))
        .with_environments(crate::environments::Synthetic::default())
        .with_phone_host(|_| Box::<crate::sharing::Fixture>::default())
        .with_vault(Loading)
        .with_accounts(Accounts)
        .with_plugins(crate::plugins::Fake(Arc::default()))
        .with_maintenance(crate::maintenance::Fixture::default())
        .with_about(About {
            version: "fixture",
            load: || Ok(Vec::new()),
            open: Arc::new(|_| unreachable!("the screens open no links")),
        });
    let model = desktop_with_files(
        Some(root.path()),
        None,
        "codex/fixture".into(),
        |_| unreachable!("the screens list no models"),
        None,
        crate::chat::with_tools(services),
        |_| unreachable!("the screens start no turns"),
    )?;
    schedule_driver(true, move || {
        step(|| start(&test_window(), size));
        page(root, directory, 0, 0);
    });
    peel::run("Peel checks", 1280, 900, model)
}

const PAGES: [&str; 11] = [
    "appearance",
    "notifications",
    "keyboard",
    "voice",
    "providers",
    "projects",
    "source-control",
    "worktrees",
    "browser",
    "environments",
    "vault",
];

fn step<T>(run: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|_| std::process::exit(1))
}

fn later(run: impl FnOnce() + Send + 'static) {
    let delay = dispatch2::DispatchTime::try_from(std::time::Duration::from_millis(30));
    dispatch2::DispatchQueue::main()
        .after(delay.expect("delay"), run)
        .expect("schedule the next screen");
}

fn waiting(key: &str, attempts: usize) -> bool {
    let waiting = find_control(&test_window(), key).is_some();
    if waiting && attempts == 200 {
        eprintln!("{key} never finished");
        std::process::exit(1);
    }
    waiting
}

fn down(window: &NSWindow) {
    send_key(window, DOWN.0, DOWN.1, NSEventModifierFlags::Function);
}

fn start(window: &NSWindow, size: NSSize) {
    window.setContentSize(size);
    assert_eq!(
        window.contentView().expect("content").frame().size,
        size,
        "the display has no room for this window"
    );
    focus_workspace(window);
    assert!(shortcut(window, ",", 43, false));
}

fn page(root: bruhs_os::temp::TempDir, directory: PathBuf, index: usize, attempts: usize) {
    let Some(name) = PAGES.get(index) else {
        step(|| tasks(&test_window(), &directory));
        return task(root, directory, 0);
    };
    if attempts == 0 {
        step(|| press(&test_window(), &format!("settings-{name}")));
    }
    let loading = match *name {
        "browser" => "browser-read-error",
        "environments" => "environment-loading",
        _ => "",
    };
    if !loading.is_empty() && waiting(loading, attempts) {
        return later(move || page(root, directory, index, attempts + 1));
    }
    step(|| {
        let window = test_window();
        focus_workspace(&window);
        save_window(&window, &directory.join(format!("settings-{name}.png")));
    });
    page(root, directory, index + 1, 0);
}

fn tasks(window: &NSWindow, directory: &std::path::Path) {
    let save = |name: &str| save_window(window, &directory.join(format!("{name}.png")));
    press(window, "settings-close");

    press(window, "apps");
    down(window);
    enter(window);
    control(window, "task-list");
    focus_workspace(window);
    save("tasks-list");
    if find_control(window, "task-mode-board").is_some() {
        press(window, "task-mode-board");
        focus_workspace(window);
        save("tasks-board");
        press(window, "task-mode-list");
    }
    let list = control(window, "task-list")
        .downcast::<NSTableView>()
        .expect("task list");
    assert!(window.makeFirstResponder(Some(&list)));
    if list.selectedRow() != 0 {
        down(window);
    }
    assert_eq!(list.selectedRow(), 0);
    enter(window);
    let title = control(window, "task-detail-title")
        .downcast::<NSTextField>()
        .expect("task title");
    assert_eq!(title.stringValue().to_string(), "Review offline draft");
    focus_workspace(window);
}

fn task(root: bruhs_os::temp::TempDir, directory: PathBuf, attempts: usize) {
    if waiting("task-agent-save-first", attempts) {
        return later(move || task(root, directory, attempts + 1));
    }
    step(|| details(&test_window(), &directory));
    drop(root);
    std::process::exit(0);
}

fn details(window: &NSWindow, directory: &std::path::Path) {
    let save = |name: &str| save_window(window, &directory.join(format!("{name}.png")));
    control(window, "task-agent-review");
    save("tasks-detail");
    if std::env::args_os().any(|arg| arg == "--delete-in-place") {
        press(window, "task-delete");
        control(window, "remove-confirm");
        save("tasks-delete-in-place");
        send_key(window, "\u{1b}", 53, NSEventModifierFlags::empty());
        focus_workspace(window);
    }
    press(window, "task-detail-due-picker");
    control(window, "day-1");
    save("tasks-date");
    send_key(window, "\u{1b}", 53, NSEventModifierFlags::empty());
    press(window, "task-delete");
    control(window, "remove-confirm");
    save("tasks-delete");
    println!("AppKit screens captured");
}
