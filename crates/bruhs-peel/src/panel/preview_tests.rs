use super::*;
use peel::{Completion, Control, Input, Key, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
struct Preview {
    listeners: Mutex<Vec<Server>>,
    opened: Mutex<Vec<String>>,
}

impl Backend for Preview {
    fn preview_servers(&self) -> Vec<Server> {
        self.listeners.lock().unwrap().clone()
    }

    fn open_preview(&self, url: &str) -> Result<(), String> {
        self.opened.lock().unwrap().push(url.to_owned());
        if url == "https://fixture.test/fails" {
            Err("Synthetic browser failure".into())
        } else {
            Ok(())
        }
    }

    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("preview must not read project files")
    }

    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        panic!("preview must not start a task watcher")
    }

    fn stop(&self, _: &str) -> Result<(), String> {
        panic!("unexpected stop")
    }

    fn dismiss(&self, _: &str) -> Result<(), String> {
        panic!("unexpected dismissal")
    }
}

fn window() -> (Session<Sidebar>, Arc<Preview>) {
    let service = Arc::new(Preview::default());
    let mut app = Sidebar::fixture();
    app.panel.service = Some(service.clone());
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.delay().is_some()));
    (ui, service)
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn toggle(ui: &mut Session<Sidebar>, focus: Key) {
    assert!(ui.shortcut(Shortcut::character('j', true, false), Some(focus)));
}

fn ready(ui: &mut Session<Sidebar>) -> Completion<Action> {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1, "expected one preview request");
    let request = requests.pop().unwrap();
    assert!(request.delay().is_none(), "preview must not poll");
    request.run().unwrap()
}

fn finish(ui: &mut Session<Sidebar>) {
    let result = ready(ui);
    assert!(ui.complete(result));
    assert!(ui.take_requests().is_empty());
}

fn address(ui: &Session<Sidebar>) -> &str {
    let Control::Field { value, .. } = &ui.node("preview-url").unwrap().control else {
        panic!("missing preview address")
    };
    value
}

fn enter(ui: &mut Session<Sidebar>, url: &str) {
    assert!(ui.input("preview-url", Input::Edit(url.into())));
    press(ui, "preview-url");
}

#[cfg(target_os = "macos")]
fn page(ui: &Session<Sidebar>, expected: &str) -> u64 {
    let Control::WebView { url, revision, .. } = &ui.node("preview-page").unwrap().control else {
        panic!("missing preview page")
    };
    assert_eq!(url, expected);
    *revision
}

fn assert_current(ui: &Session<Sidebar>, expected: &str) {
    assert_eq!(address(ui), expected);
    assert!(ui.node("preview-external").is_some());
    assert!(ui.node("preview-clear").is_some());
    assert!(ui.node("preview-servers").is_none());
    #[cfg(target_os = "macos")]
    page(ui, expected);
    #[cfg(not(target_os = "macos"))]
    {
        assert!(ui.node("preview-page").is_none());
        assert!(ui.node("preview-reload").is_none());
    }
}

fn server(port: u16) -> Server {
    Server {
        port,
        command: "fixture".into(),
        pid: u32::from(port),
    }
}

#[test]
fn panel_preview_launcher_and_shortcut_keep_the_page_until_clear() {
    let (mut ui, service) = window();
    press(&mut ui, "panel-toggle");
    let focus = ui.take_focus();
    assert!(ui.node("panel-preview").is_some());
    assert!(ui.character('p', focus));
    assert_eq!(ui.take_focus(), Some("preview-url"));
    finish(&mut ui);
    enter(&mut ui, " 5173 ");
    let expected = "http://localhost:5173";
    assert_current(&ui, expected);
    #[cfg(target_os = "macos")]
    {
        let previous = page(&ui, expected);
        press(&mut ui, "preview-reload");
        assert_ne!(page(&ui, expected), previous);
    }
    toggle(&mut ui, "preview-url");
    assert!(ui.node("preview-url").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    toggle(&mut ui, "draft");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert_current(&ui, expected);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "preview-clear");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert_eq!(address(&ui), "");
    assert!(ui.node("preview-page").is_none());
    assert!(ui.node("preview-clear").is_none());
    finish(&mut ui);
    assert!(ui.node("preview-refresh").is_some());
    assert!(service.opened.lock().unwrap().is_empty());
}

#[test]
fn panel_preview_rejects_stale_scans_and_listener_clicks() {
    let (mut ui, service) = window();
    *service.listeners.lock().unwrap() = vec![server(4100)];
    toggle(&mut ui, "draft");
    let superseded = ready(&mut ui);
    *service.listeners.lock().unwrap() = vec![server(4101)];
    press(&mut ui, "preview-refresh");
    finish(&mut ui);
    assert!(!ui.complete(superseded));
    let Control::List { rows, activate, .. } = &ui.node("preview-servers").unwrap().control else {
        panic!("missing preview listeners")
    };
    let old = &rows.items()[0];
    assert!(old.label.contains("localhost:4101"));
    let delayed = activate(old.id);
    *service.listeners.lock().unwrap() = vec![server(4102)];
    press(&mut ui, "preview-refresh");
    finish(&mut ui);
    ui.dispatch(delayed);
    assert_eq!(address(&ui), "");
    press(&mut ui, "preview-servers");
    assert_current(&ui, "http://localhost:4102");
    press(&mut ui, "preview-clear");
    let pending = ready(&mut ui);
    assert!(ui.input("preview-url", Input::Edit("localhost:6600".into())));
    press(&mut ui, "preview-go");
    assert!(!ui.complete(pending));
    assert_current(&ui, "http://localhost:6600");
    assert!(service.opened.lock().unwrap().is_empty());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn panel_preview_switching_tabs_or_closing_cancels_scans_and_removal_resets_the_page() {
    let (mut ui, service) = window();
    *service.listeners.lock().unwrap() = vec![server(3000)];
    toggle(&mut ui, "draft");
    let first = ready(&mut ui);
    press(&mut ui, "panel-close");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(!ui.complete(first));
    assert!(ui.take_focus().is_none());
    press(&mut ui, "panel-toggle");
    let second = ready(&mut ui);
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-files");
    assert_eq!(ui.take_focus(), Some("panel-close"));
    assert!(!ui.complete(second));
    assert!(ui.take_focus().is_none());
    assert!(ui.node("preview-url").is_none());
    press(&mut ui, "panel-preview");
    finish(&mut ui);
    let url = "https://fixture.test/inspect?q=1#target";
    enter(&mut ui, url);
    press(&mut ui, "panel-files");
    press(&mut ui, "panel-preview");
    assert_current(&ui, url);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "panel-remove");
    assert!(ui.node("preview-url").is_none());
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-preview");
    assert_eq!(address(&ui), "");
    assert!(ui.node("preview-page").is_none());
    finish(&mut ui);
    assert!(service.opened.lock().unwrap().is_empty());
}

#[test]
fn panel_preview_unsafe_targets_never_navigate_or_launch_an_external_application() {
    let (mut ui, service) = window();
    toggle(&mut ui, "draft");
    finish(&mut ui);
    for target in [
        "file:///private/notes",
        "javascript:alert(1)",
        "data:text/plain,fixture",
        "ftp://fixture.test/",
        "//fixture.test",
        "https://alice:secret@fixture.test",
        "http://name@localhost:8080",
        "https://fixture.test/\tpath",
        "http://",
        "localhost:0",
        "65536",
    ] {
        enter(&mut ui, target);
        let error = ui
            .node("preview-error")
            .unwrap_or_else(|| panic!("accepted {target}"));
        assert!(!error.control.name().contains("secret"));
        assert!(ui.node("preview-page").is_none());
        assert!(ui.node("preview-clear").is_none());
        assert!(ui.take_requests().is_empty());
    }
    assert!(service.opened.lock().unwrap().is_empty());
}

#[test]
fn panel_preview_opens_only_the_committed_address_and_rejects_stale_browser_failures() {
    let (mut ui, service) = window();
    toggle(&mut ui, "draft");
    finish(&mut ui);
    let fails = "https://fixture.test/fails";
    let next = "https://fixture.test/ok";
    enter(&mut ui, fails);
    assert!(ui.input("preview-url", Input::Edit(next.into())));
    press(&mut ui, "preview-external");
    ui.input("preview-external", Input::Activate);
    assert!(service.opened.lock().unwrap().is_empty());
    finish(&mut ui);
    assert_eq!(*service.opened.lock().unwrap(), [fails]);
    assert!(ui.node("preview-error").is_some());
    press(&mut ui, "preview-external");
    let pending = ready(&mut ui);
    assert_eq!(address(&ui), next);
    press(&mut ui, "preview-url");
    ui.complete(pending);
    assert!(ui.node("preview-error").is_none());
    assert_current(&ui, next);
    press(&mut ui, "preview-external");
    finish(&mut ui);
    assert_eq!(*service.opened.lock().unwrap(), [fails, fails, next]);
}

#[test]
fn panel_preview_narrow_overlay_keeps_controls_visible_and_restores_draft_focus() {
    let (mut ui, _) = window();
    assert!(ui.input("threads", Input::Open(0)));
    toggle(&mut ui, "draft");
    finish(&mut ui);
    enter(&mut ui, "3000");
    for width in [640., 390.] {
        ui.resize(width, 560.);
        let overlay = ui.dialog_bounds().expect("narrow preview overlay");
        assert!(!ui.input("draft", Input::Edit("covered".into())));
        for key in [
            "preview-url",
            "preview-go",
            "preview-external",
            "preview-clear",
            "panel-close",
        ] {
            let item = ui.node(key).unwrap().bounds;
            assert!(item.width > 0. && item.height > 0., "{key}");
            assert!(
                item.x >= overlay.x && item.x + item.width <= overlay.x + overlay.width,
                "{key}"
            );
            assert!(
                item.y >= overlay.y && item.y + item.height <= overlay.y + overlay.height,
                "{key}"
            );
        }
        assert_current(&ui, "http://localhost:3000");
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.node("draft").is_some());
}
