use super::mac::{control, find_control, save_window, schedule_driver, send_key, test_window};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use objc2::{msg_send, rc::Retained};
use objc2_app_kit::{
    NSAccessibility, NSEvent, NSEventModifierFlags, NSEventType, NSTableView, NSTextField,
    NSUserInterfaceItemIdentification, NSView, NSWindow,
};
use objc2_foundation::NSPoint;
use std::path::PathBuf;

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule rename step");
}

fn title_point(window: &NSWindow) -> NSPoint {
    let title = control(window, "title");
    let bounds = title.bounds();
    title.convertPoint_toView(
        NSPoint::new(8., bounds.origin.y + bounds.size.height / 2.),
        None,
    )
}

fn mouse(window: &NSWindow, kind: NSEventType, at: NSPoint, clicks: isize) -> Retained<NSEvent> {
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        at,
        NSEventModifierFlags::empty(),
        0.,
        window.windowNumber(),
        None,
        0,
        clicks,
        if matches!(kind, NSEventType::MouseMoved) { 0. } else { 1. },
    )
    .expect("pointer event")
}

fn alpha(window: &NSWindow) -> f64 {
    control(window, "rename-title").alphaValue()
}

fn hover(step: usize, directory: PathBuf) {
    if step < 30 {
        return after(step, move |step| hover(step, directory));
    }
    let window = test_window();
    assert!(window.makeFirstResponder(None));
    let pen = control(&window, "rename-title");
    assert_eq!(
        pen.accessibilityLabel().map(|l| l.to_string()).as_deref(),
        Some("Rename thread")
    );
    assert_eq!(alpha(&window), 0., "the pen waits for the pointer");
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("thread list");
    let tags: Vec<_> = (0..table.numberOfRows())
        .filter_map(|row| tag(&*table.viewAtColumn_row_makeIfNecessary(0, row, true)?))
        .collect();
    assert_eq!(tags, ["Writer"], "only the card with a role names it");
    save_window(&window, &directory.join("sidebar-role-card.png"));
    let content = window.contentView().expect("window content");
    let event = mouse(&window, NSEventType::MouseMoved, title_point(&window), 0);
    // SAFETY: The content view handles mouseMoved: on the main thread for this window's event.
    unsafe {
        let _: () = msg_send![&content, mouseMoved: &*event];
    }
    assert_eq!(alpha(&window), 1., "pointing at the header shows the pen");
    save_window(&window, &directory.join("header-pen.png"));
    let at = title_point(&window);
    window.sendEvent(&mouse(&window, NSEventType::LeftMouseDown, at, 2));
    window.sendEvent(&mouse(&window, NSEventType::LeftMouseUp, at, 2));
    after(0, move |step| field(step, directory));
}

fn tag(card: &NSView) -> Option<String> {
    card.subviews().to_vec().into_iter().find_map(|view| {
        let label = view.downcast::<NSTextField>().ok()?;
        (label.identifier()?.to_string() == "PeelFooterTag" && !label.isHidden())
            .then(|| label.stringValue().to_string())
    })
}

fn field(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| field(step, directory));
    }
    let window = test_window();
    assert!(
        find_control(&window, "title").is_none(),
        "the field replaces the title"
    );
    let field = control(&window, "title-rename");
    assert_eq!(
        field.accessibilityLabel().map(|l| l.to_string()).as_deref(),
        Some("Thread title")
    );
    save_window(&window, &directory.join("header-rename.png"));
    send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
    after(0, move |step| cancelled(step, directory));
}

fn cancelled(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| cancelled(step, directory));
    }
    let window = test_window();
    assert!(find_control(&window, "title-rename").is_none());
    let title = control(&window, "title")
        .downcast::<NSTextField>()
        .expect("title label");
    assert_eq!(title.stringValue().to_string(), "Release notes");
    let _ = directory;
    println!("AppKit header rename, hover pen and role card passed");
    std::process::exit(0);
}

/// Open a workspace whose open thread has a role, then check the hover pen,
/// the double-click rename field and the card's role in `directory`.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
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
        "active_thread_id": "roles",
        "roles": {"roles": [{"id": "writer", "name": "Writer", "instructions": "Write plainly."}]},
        "threads": [{
            "id": "roles", "title": "Release notes", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "role": "writer", "updated_at_ms": now, "messages": []
        }, {
            "id": "other", "title": "Garden plan", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "updated_at_ms": now - 1, "messages": []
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
    schedule_driver(true, move || hover(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
