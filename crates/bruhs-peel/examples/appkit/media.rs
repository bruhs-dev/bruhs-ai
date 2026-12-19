use super::mac::{
    control, find_control, save_window, schedule_driver, send_key, shortcut, test_window,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use objc2_app_kit::{NSEventModifierFlags, NSTextField, NSWindow};
use std::path::PathBuf;

struct Host;

impl bruhs_peel::MediaHost for Host {
    fn image(&self, src: &str, _: Option<&str>) -> Result<Vec<u8>, String> {
        assert_eq!(src, "chart.png");
        Ok(include_bytes!("../../assets/camera@3x.png").to_vec())
    }
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule media step");
}

fn label(window: &NSWindow, key: &str) -> String {
    control(window, key)
        .downcast::<NSTextField>()
        .map(|field| field.stringValue().to_string())
        .unwrap_or_default()
}

fn image(step: usize, directory: PathBuf) {
    if step < 60 {
        return after(step, move |step| image(step, directory));
    }
    let window = test_window();
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("inline-image.png"));
    assert!(find_control(&window, "thread-find").is_none());
    assert!(shortcut(&window, "f", 3, false), "Cmd+F opens find");
    after(0, move |step| typed(step, directory));
}

fn typed(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| typed(step, directory));
    }
    let window = test_window();
    control(&window, "thread-find");
    send_key(&window, "cargo", 8, NSEventModifierFlags::empty());
    after(0, move |step| found(step, directory));
}

fn found(step: usize, directory: PathBuf) {
    if step < 20 {
        return after(step, move |step| found(step, directory));
    }
    let window = test_window();
    assert_eq!(label(&window, "thread-find-count"), "1 of 3");
    save_window(&window, &directory.join("find-bar.png"));
    println!("AppKit inline image and thread find captured");
    std::process::exit(0);
}

/// Open a thread whose answer shows a project image, capture it, then open
/// thread find with a query and capture the bar in `directory`.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&directory)?;
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let project = std::fs::canonicalize(&project)?;
    let data = root.path().join("data");
    std::fs::create_dir(&data)?;
    let store = root.path().join("desktop-state.json");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let state = serde_json::json!({
        "active_thread_id": "media",
        "threads": [{
            "id": "media", "title": "Build chart", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "updated_at_ms": now, "messages": [
                {"role": "user", "content": "Chart the cargo build times."},
                {"role": "assistant", "content": "Here is the chart.\n\n![Build chart](chart.png)\n\nRun cargo build, then cargo test."}
            ]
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
            .with_media(Host),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || image(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
