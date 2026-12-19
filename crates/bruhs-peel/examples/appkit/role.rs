use super::mac::{
    control, draft, enter, find_control, press, save_window, schedule_driver, test_window,
};
use bruhs_models::agent::AgentProvider;
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, RuntimeCheck, RuntimeHost};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSTextField, NSTextInputClient, NSTextView, NSWindow,
};
use objc2_foundation::{NSRange, NSString};
use std::path::PathBuf;

fn label(window: &NSWindow, key: &str) -> String {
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
        .expect("schedule role step");
}

fn header(step: usize, directory: PathBuf) {
    if step < 30 {
        return after(step, move |step| header(step, directory));
    }
    let window = test_window();
    assert_eq!(label(&window, "role-chip"), "Writer");
    let chip = control(&window, "role-chip");
    assert_eq!(
        chip.accessibilityLabel().map(|l| l.to_string()).as_deref(),
        Some("Role: Writer. /role changes it.")
    );
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("role-header.png"));
    let editor: objc2::rc::Retained<NSTextView> = draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    // SAFETY: The editor is a live NSTextView on the main thread and (0, 0) is a valid range in its empty storage.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("/role"), NSRange::new(0, 0));
    }
    enter(&window);
    after(0, move |step| notice(step, directory));
}

fn notice(step: usize, directory: PathBuf) {
    if step < 30 {
        return after(step, move |step| notice(step, directory));
    }
    let window = test_window();
    assert_eq!(
        label(&window, "notice"),
        "Role: Writer. /role none removes it."
    );
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("role-notice.png"));
    press(&window, "settings");
    wait(
        0,
        |window| find_control(window, "settings-providers").is_some(),
        providers,
        directory,
    );
}

struct Runtimes;

impl RuntimeHost for Runtimes {
    fn disabled(&self) -> std::io::Result<std::collections::HashSet<AgentProvider>> {
        Ok(Default::default())
    }

    fn set_enabled(&self, _: AgentProvider, _: bool) -> std::io::Result<()> {
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        Vec::new()
    }
}

fn wait(step: usize, ready: fn(&NSWindow) -> bool, then: fn(PathBuf), directory: PathBuf) {
    if ready(&test_window()) {
        return after(0, move |_| {
            if std::panic::catch_unwind(|| then(directory)).is_err() {
                std::process::exit(1);
            }
        });
    }
    assert!(step < 300, "the role settings did not settle");
    after(step, move |step| wait(step, ready, then, directory));
}

fn spoken(window: &NSWindow, key: &str) -> String {
    let button = control(window, key)
        .downcast::<NSButton>()
        .unwrap_or_else(|_| panic!("{key} button"));
    NSAccessibility::accessibilityLabel(&*button)
        .map(|label| label.to_string())
        .unwrap_or_default()
}

fn providers(directory: PathBuf) {
    let window = test_window();
    press(&window, "settings-providers");
    wait(
        0,
        |window| find_control(window, "settings-role").is_some(),
        roles,
        directory,
    );
}

fn roles(directory: PathBuf) {
    let window = test_window();
    assert_eq!(label(&window, "settings-row-roles"), "Roles");
    assert_eq!(
        spoken(&window, "settings-role"),
        "Role to edit, Choose a role"
    );
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("settings-roles.png"));
    press(&window, "settings-role-new");
    wait(
        0,
        |window| find_control(window, "settings-role-name").is_some(),
        editor,
        directory,
    );
}

fn editor(directory: PathBuf) {
    let window = test_window();
    assert_eq!(spoken(&window, "settings-role"), "Role to edit, New role");
    assert_eq!(
        spoken(&window, "settings-role-model"),
        "Role model, The sender's model"
    );
    assert!(find_control(&window, "settings-role-delete").is_some());
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("settings-roles-editor.png"));
    println!("AppKit role chip, /role notice and the Roles editor passed");
    std::process::exit(0);
}

/// Open a desktop workspace whose thread has a role, then capture the
/// header chip and the `/role` notice in `directory`.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let project = std::fs::canonicalize(&project)?;
    let data = root.path().join("data");
    std::fs::create_dir(&data)?;
    let store = root.path().join("desktop-state.json");
    let state = serde_json::json!({
        "active_thread_id": "roles",
        "roles": {"roles": [{"id": "writer", "name": "Writer", "instructions": "Write plainly."}]},
        "threads": [{
            "id": "roles", "title": "Release notes", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "role": "writer", "updated_at_ms": 1, "messages": []
        }]
    });
    std::fs::write(&store, serde_json::to_vec(&state)?)?;
    let model = desktop_with_files(
        Some(&data),
        Some(&project),
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_live_store(store)
            .with_runtimes(Runtimes),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || header(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
