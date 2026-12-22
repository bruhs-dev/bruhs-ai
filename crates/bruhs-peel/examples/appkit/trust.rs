use super::mac::{control, draft, find_control, press, save_window, schedule_driver, test_window};
use bruhs_models::workspace_trust::{WorkspaceRiskItem, WorkspaceRiskKind, WorkspaceTrustStatus};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, WorkspaceTrustHost};
use objc2_app_kit::{NSAccessibility, NSButton, NSTextField, NSWindow};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const FAILURE: &str = "Permission denied (os error 13)";
const FOLDER: &str = "/Users/example/Orchard";

#[derive(Default)]
struct Host {
    failed_once: AtomicBool,
    trusted: AtomicBool,
}

impl WorkspaceTrustHost for Host {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        WorkspaceTrustStatus {
            path: path.to_string_lossy().into_owned(),
            trusted: self.trusted.load(Ordering::SeqCst),
            risks: [
                (WorkspaceRiskKind::GitHooks, "pre-commit"),
                (WorkspaceRiskKind::McpConfig, ".mcp.json"),
            ]
            .map(|(kind, label)| WorkspaceRiskItem {
                kind,
                label: label.into(),
                detail: label.into(),
            })
            .into(),
        }
    }

    fn trust(&self, path: &Path) -> Result<WorkspaceTrustStatus, String> {
        if !self.failed_once.swap(true, Ordering::SeqCst) {
            return Err(FAILURE.into());
        }
        self.trusted.store(true, Ordering::SeqCst);
        Ok(self.inspect(path))
    }

    fn trusted(&self) -> Result<Vec<String>, String> {
        Ok(if self.trusted.load(Ordering::SeqCst) {
            vec![FOLDER.into()]
        } else {
            Vec::new()
        })
    }

    fn revoke(&self, path: &str) -> Result<Vec<String>, String> {
        if path == FOLDER {
            self.trusted.store(false, Ordering::SeqCst);
        }
        self.trusted()
    }
}

fn text(window: &NSWindow, key: &str) -> String {
    control(window, key)
        .downcast::<NSTextField>()
        .unwrap_or_else(|_| panic!("{key} label"))
        .stringValue()
        .to_string()
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule trust step");
}

fn wait(step: usize, ready: fn(&NSWindow) -> bool, then: fn(PathBuf), directory: PathBuf) {
    let window = test_window();
    if ready(&window) {
        return after(0, move |_| {
            let result = std::panic::catch_unwind(|| then(directory));
            if result.is_err() {
                std::process::exit(1);
            }
        });
    }
    assert!(step < 300, "trust banner state did not settle");
    after(step, move |step| wait(step, ready, then, directory));
}

fn shown(window: &NSWindow) -> bool {
    find_control(window, "trust-summary").is_some()
}

fn failed(window: &NSWindow) -> bool {
    find_control(window, "trust-detail").is_some()
}

fn hidden(window: &NSWindow) -> bool {
    find_control(window, "trust-summary").is_none()
}

fn check_button(window: &NSWindow, title: &str) {
    let view = control(window, "trust-folder");
    let button = view.downcast::<NSButton>().expect("native trust button");
    assert_eq!(button.title().to_string(), title);
    assert!(button.isEnabled());
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*button)
            .expect("trust label")
            .to_string(),
        title
    );
    assert!(
        window.makeFirstResponder(Some(&button)),
        "Trust folder accepts keyboard focus"
    );
}

fn banner(directory: PathBuf) {
    let window = test_window();
    let summary = text(&window, "trust-summary");
    assert!(
        summary.starts_with(
            "Untrusted folder — isolated repo configs detected (Git hooks, MCP servers)."
        ),
        "{summary}"
    );
    check_button(&window, "Trust folder");
    let label = control(&window, "trust-summary");
    let summary = label.convertRect_toView(label.bounds(), None);
    let editor = draft(&window);
    let editor = editor.convertRect_toView(editor.bounds(), None);
    assert!(
        summary.origin.y >= editor.origin.y + editor.size.height,
        "banner sits above the composer"
    );
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("trust-banner.png"));
    press(&window, "trust-folder");
    wait(0, failed, error, directory);
}

fn error(directory: PathBuf) {
    let window = test_window();
    assert_eq!(
        text(&window, "trust-detail"),
        format!("Could not trust folder: {FAILURE}")
    );
    check_button(&window, "Trust folder");
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("trust-error.png"));
    press(&window, "trust-folder");
    wait(0, hidden, trusted, directory);
}

fn trusted(directory: PathBuf) {
    let window = test_window();
    assert!(find_control(&window, "trust-folder").is_none());
    assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
    save_window(&window, &directory.join("trust-trusted.png"));
    press(&window, "settings");
    wait(0, settings, open_folders, directory);
}

fn settings(window: &NSWindow) -> bool {
    find_control(window, "settings-sharing").is_some()
}

fn listed(window: &NSWindow) -> bool {
    find_control(window, "settings-revoke-trust-0").is_some()
}

fn open_folders(directory: PathBuf) {
    let window = test_window();
    assert!(find_control(&window, "settings-trusted-folders").is_none());
    press(&window, "settings-sharing");
    wait(0, listed, folders, directory);
}

fn folders(directory: PathBuf) {
    let window = test_window();
    assert_eq!(text(&window, "dock-title"), "Sharing & access");
    assert_eq!(text(&window, "settings-trusted-folder-0"), FOLDER);
    let revoke = control(&window, "settings-revoke-trust-0")
        .downcast::<NSButton>()
        .expect("native revoke button");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*revoke)
            .expect("revoke label")
            .to_string(),
        format!("Revoke trust for {FOLDER}")
    );
    assert_eq!(
        text(&window, "settings-folder-permissions"),
        "Folder permissions"
    );
    assert_eq!(
        text(&window, "settings-trusted-folders-title"),
        "Trusted folders"
    );
    let refresh = control(&window, "settings-refresh-trusted-folders")
        .downcast::<NSButton>()
        .expect("native refresh button");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*refresh)
            .expect("refresh label")
            .to_string(),
        "Refresh trusted folders"
    );
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("trust-settings.png"));
    assert!(window.makeFirstResponder(Some(&revoke)));
    super::mac::send_key(
        &window,
        " ",
        49,
        objc2_app_kit::NSEventModifierFlags::empty(),
    );
    wait(0, revoked, check_revocation, directory);
}

fn revoked(window: &NSWindow) -> bool {
    find_control(window, "settings-trusted-folders-notice").is_some()
        && !listed(window)
        && text(window, "settings-trusted-folders-notice") == "Trust revoked. No trusted folders."
}

fn check_revocation(directory: PathBuf) {
    let window = test_window();
    let refresh = control(&window, "settings-refresh-trusted-folders");
    assert!(
        window.firstResponder().as_deref() == Some(&*refresh),
        "Revoke did not return keyboard focus to Refresh"
    );
    assert!(find_control(&window, "settings-trusted-folder-0").is_none());
    save_window(&window, &directory.join("trust-empty.png"));
    press(&window, "settings-close");
    wait(0, shown, check_return, directory);
}

fn check_return(directory: PathBuf) {
    let window = test_window();
    assert!(text(&window, "trust-summary").starts_with("Untrusted folder"));
    assert!(find_control(&window, "trust-detail").is_none());
    check_button(&window, "Trust folder");
    save_window(&window, &directory.join("trust-revoked.png"));
    println!("AppKit workspace trust passed");
    std::process::exit(0);
}

/// Capture the Workspace Trust banner, its failure detail and the trusted
/// composer in `directory`.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let model = desktop_with_files(
        None,
        Some(&project),
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_workspace_trust(Host::default()),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || wait(0, shown, banner, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
