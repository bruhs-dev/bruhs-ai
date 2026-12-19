use super::mac::{control, draft, enter, save_window, schedule_driver, test_window};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use objc2_app_kit::{NSAccessibility, NSTextField, NSTextInputClient, NSTextView, NSWindow};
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
    println!("AppKit role chip and /role notice passed");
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
            .with_live_store(store),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || header(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
