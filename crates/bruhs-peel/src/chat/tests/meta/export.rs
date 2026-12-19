use super::*;
use crate::chat::{ExportHost, ExportRequest};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Exports {
    requests: Arc<Mutex<Vec<ExportRequest>>>,
    failure: Arc<Mutex<Option<String>>>,
}

impl ExportHost for Exports {
    fn export_reply(&self, request: &ExportRequest) -> Result<(), String> {
        self.requests.lock().unwrap().push(request.clone());
        self.failure.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

fn exporting() -> (Session<Sidebar>, Log, Exports) {
    let (mut model, log) = test_model(None);
    let exports = Exports::default();
    model.live.as_mut().unwrap().export.host = Some(Arc::new(exports.clone()));
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, None));
    (ui, log, exports)
}

fn toggled(ui: &Session<Sidebar>, key: &str) -> Option<bool> {
    ui.node(key).and_then(|node| node.control.toggled())
}

fn name(ui: &Session<Sidebar>, key: &str) -> Option<String> {
    ui.node(key).map(|node| node.control.name().to_owned())
}

fn save(ui: &mut Session<Sidebar>, chosen: peel::FileSelection) {
    assert!(ui.input("export-save", Input::Activate));
    let prompt = ui.take_file_prompt().expect("save panel");
    assert_eq!(prompt.suggested_name.as_deref(), Some("response.zip"));
    assert!(ui.complete(prompt.finish(chosen).unwrap()));
    for request in ui.take_requests() {
        if request.key() == Some("export-save-work") {
            let done = request.run().expect("exported");
            ui.complete(done);
        }
    }
}

#[test]
fn export_opens_a_named_panel_whose_checkboxes_toggle_and_close_returns_focus() {
    let (mut ui, _, _) = exporting();
    assert!(open(&mut ui, "Export reply"));
    assert!(ui.dialog_bounds().is_some());
    assert_eq!(ui.take_focus(), Some("export-remote"));
    let panel = ui.node("export-panel").expect("panel group");
    assert_eq!(panel.control.role(), peel::Role::Group);
    assert_eq!(panel.control.name(), "Export reply");
    for key in [
        "export-remote",
        "export-state",
        "export-save",
        "export-close",
    ] {
        assert_eq!(ui.node(key).unwrap().group, Some("export-panel"), "{key}");
    }
    assert_eq!(name(&ui, "export-zip").as_deref(), Some("ZIP"));
    assert_eq!(
        ui.node("export-close")
            .and_then(|node| node.control.accessibility_label()),
        Some("Close export options")
    );
    assert_eq!(toggled(&ui, "export-remote"), Some(false));
    assert_eq!(toggled(&ui, "export-state"), Some(false));
    for key in ["export-remote", "export-state"] {
        assert!(ui.node(key).unwrap().control.is_checkbox(), "{key}");
    }
    assert_eq!(
        name(&ui, "export-remote-detail").as_deref(),
        Some("Keeps remote links; local media and widgets are included.")
    );
    assert!(ui.input("export-remote", Input::Activate));
    assert_eq!(toggled(&ui, "export-remote"), Some(true));
    assert_eq!(
        name(&ui, "export-remote-detail").as_deref(),
        Some("Downloads linked remote media into the archive.")
    );
    assert!(ui.input("export-state", Input::Activate));
    assert_eq!(toggled(&ui, "export-state"), Some(true));
    assert!(ui.input("export-cancel", Input::Activate));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(open(&mut ui, "Export reply"));
    assert_eq!(toggled(&ui, "export-remote"), Some(true), "choices stay");
    assert!(ui.dismiss_dialog());
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn save_zip_writes_the_reply_with_its_choices_to_the_chosen_path() {
    let (mut ui, _, exports) = exporting();
    let path = std::path::PathBuf::from("/tmp/answer.zip");
    assert!(open(&mut ui, "Export reply"));
    assert!(ui.input("export-remote", Input::Activate));
    save(&mut ui, Ok(Vec::new()));
    assert!(exports.requests.lock().unwrap().is_empty(), "cancelled");
    save(&mut ui, Ok(vec![path.clone()]));
    let requests = exports.requests.lock().unwrap().clone();
    let [request] = requests.as_slice() else {
        panic!("one export, got {requests:?}")
    };
    assert_eq!(request.markdown, "Answer");
    assert_eq!(request.path, path);
    assert!(request.include_remote);
    assert!(!request.include_state);
    assert!(request.widgets.is_empty());
    assert!(ui.dialog_bounds().is_some(), "the panel stays like GPUI's");
    assert!(ui.node("export-error").is_none());
}

#[test]
fn a_failed_export_shows_and_announces_the_reason_as_an_alert() {
    let (mut ui, _, exports) = exporting();
    *exports.failure.lock().unwrap() = Some("Export response bundle failed: 502".into());
    assert!(open(&mut ui, "Export reply"));
    save(&mut ui, Ok(vec!["/tmp/answer.zip".into()]));
    assert_eq!(
        name(&ui, "export-error").as_deref(),
        Some("Export response bundle failed: 502")
    );
    let alert = ui.node("export-alert").expect("alert");
    assert!(alert.control.group().unwrap().alert);
    assert_eq!(ui.node("export-error").unwrap().group, Some("export-alert"));
    save(&mut ui, Err(std::io::Error::other("The save panel failed")));
    assert_eq!(
        name(&ui, "export-error").as_deref(),
        Some("The save panel failed")
    );
    assert!(ui.input("export-close", Input::Activate));
    assert!(open(&mut ui, "Export reply"));
    assert!(ui.node("export-error").is_none(), "reopening starts clean");
}

#[test]
fn export_without_a_host_says_why() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    finish(&mut ui, &log, 0, "Answer", usage(10, 1, None));
    assert!(open(&mut ui, "Export reply"));
    assert!(ui.input("export-save", Input::Activate));
    assert!(ui.take_file_prompt().is_none());
    assert_eq!(
        name(&ui, "export-error").as_deref(),
        Some("Exporting needs the Bruhs desktop app.")
    );
}
