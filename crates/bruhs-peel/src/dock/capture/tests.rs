use super::*;
use bruhs_models::logic::keybindings::default_keybindings;
use peel::{Input, Session, Shortcut};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn model(path: &Path) -> Sidebar {
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.to_owned());
    app.dock.library.writable = true;
    app
}

fn setup(path: &Path) -> Session<Sidebar> {
    let mut app = model(path);
    app.compact_detail = true;
    let mut ui = Session::new(app, 390., 650.);
    assert!(ui.node("draft").is_some());
    ui.take_requests();
    ui
}

fn complete(ui: &mut Session<Sidebar>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

fn saved(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn shortcut() -> Shortcut {
    Shortcut::character(' ', true, false)
}

#[test]
fn global_capture_links_every_destination_preserves_opaque_data_and_never_sends() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    fs::write(&path, br#"{"threads":[],"people_cache":{"extra":2.0001e+31,"pending_creates":["other"]},"untouched":100000.00000123456789}"#).unwrap();
    let mut ui = setup(&path);
    for (index, (key, table)) in [
        ("capture-task", "work_items"),
        ("capture-event", "calendar_events"),
        ("capture-contact", "people_cache"),
        ("capture-note", "knowledge_documents"),
        ("capture-message", "inbox_conversations"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(ui.shortcut(shortcut(), Some("draft")));
        assert_eq!(ui.take_focus(), Some(TEXT));
        assert!(ui.input(TEXT, Input::Edit("  Planning 🍊\n  Bring notes  ".into())));
        assert!(ui.input(key, Input::Activate));
        assert_eq!(ui.take_focus(), Some(TEXT));
        assert!(ui.input("capture-save", Input::Activate));
        ui.dispatch(edit(Edit::Save));
        ui.dispatch(edit(Edit::Cancel));
        assert!(ui.node("capture-saving").is_some());
        complete(&mut ui);
        assert_eq!(ui.take_focus(), Some("draft"));
        let disk = saved(&path);
        assert_eq!(disk["captures"].as_array().unwrap().len(), index + 1);
        let record = &disk["captures"][0];
        assert_eq!(record["title"], "Planning 🍊");
        assert_eq!(record["body"], "Bring notes");
        let target = if table == "people_cache" {
            &disk[table]["records"][0]
        } else {
            &disk[table][0]
        };
        assert!(record["target_id"].is_string());
        assert_eq!(record["target_id"], target["id"]);
        match table {
            "work_items" => assert_eq!(target["description"], "Bring notes"),
            "calendar_events" => {
                assert_eq!(target["notes"], "Bring notes");
                let event = &ui.model().dock.agenda.events[0];
                assert_eq!(
                    event.end_at_ms.unwrap() - event.start_at_ms.unwrap(),
                    3_600_000
                );
                assert_eq!(event.id, target["id"]);
                assert!(!event.all_day);
            }
            "people_cache" => {
                assert_eq!(target["display_name"], "Planning 🍊");
                assert_eq!(
                    disk[table]["pending_creates"],
                    json!(["other", target["id"]])
                );
            }
            "knowledge_documents" => assert_eq!(target["body_markdown"], "Bring notes"),
            "inbox_conversations" => {
                assert_eq!(target["subject"], "Planning 🍊");
                assert_eq!(target["participants"][0]["address"], "");
                assert_eq!(target["messages"][0]["send_state"], "draft");
                assert_eq!(target["messages"][0]["body"], "Bring notes");
                assert!(target["external_id"].is_null());
            }
            _ => unreachable!(),
        }
    }
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("100000.00000123456789"));
    assert!(text.contains("2.0001e+31"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn global_capture_rejects_malformed_targets_keeps_the_input_and_retries() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut ui = setup(&path);
    assert!(ui.shortcut(shortcut(), Some("draft")));
    assert!(ui.input(TEXT, Input::Edit("  ".into())));
    assert!(!ui.input("capture-save", Input::Activate));
    assert!(ui.input(TEXT, Input::Edit("Fix it".into())));
    for broken in [
        r#"{"work_items":{}}"#,
        r#"{"captures":[{}]}"#,
        r#"{"threads":[],"threads":[]}"#,
    ] {
        fs::write(&path, broken).unwrap();
        assert!(ui.input("capture-save", Input::Activate));
        complete(&mut ui);
        assert_eq!(ui.take_focus(), Some(TEXT));
        assert!(ui.node("capture-error").is_some());
        assert_eq!(ui.model().dock.capture.as_ref().unwrap().text, "Fix it");
        assert!(ui.model().dock.board.items.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
    }
    fs::write(&path, r#"{"threads":[],"untouched":123}"#).unwrap();
    assert!(ui.input("capture-save", Input::Activate));
    complete(&mut ui);
    let disk = saved(&path);
    assert_eq!(disk["work_items"][0]["title"], "Fix it");
    assert_eq!(disk["untouched"], 123);
    assert_eq!(disk["captures"].as_array().unwrap().len(), 1);
}

#[test]
fn global_capture_palette_shortcut_respects_remapping_and_read_only_workspaces() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut app = model(&path);
    app.dock.library.writable = false;
    let mut read_only = Session::new(app, 1024., 710.);
    assert!(!read_only.shortcut(shortcut(), Some("draft")));
    read_only.dispatch(edit(Edit::Open("draft")));
    assert!(read_only.node(TEXT).is_none());
    let mut app = model(&path);
    let mut rules = default_keybindings();
    rules
        .iter_mut()
        .find(|key| key.command == "capture.open")
        .unwrap()
        .key = "mod+shift+9".into();
    app.keybindings = crate::dock::keyboard::Shortcuts::new(rules);
    let mut ui = Session::new(app, 1024., 710.);
    assert!(!ui.shortcut(shortcut(), Some("draft")));
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("filter")));
    assert!(ui.input("command-query", Input::Edit("Capture anything".into())));
    assert!(ui.input("command-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some(TEXT));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("filter"));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.shortcut(Shortcut::character('9', true, false), Some("agenda-new")));
    assert_eq!(ui.take_focus(), Some(TEXT));
    assert!(ui.input(TEXT, Input::Edit("Discard".into())));
    assert!(ui.input("capture-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("agenda-new"));
    assert!(!path.exists());
}

#[test]
fn global_capture_quit_flushes_submitted_records_once_but_never_unsaved_text() {
    for run_job in [false, true] {
        let root = bruhs_os::temp::tempdir().unwrap();
        let path = root.path().join("desktop.json");
        let mut ui = setup(&path);
        assert!(ui.shortcut(shortcut(), Some("draft")));
        assert!(ui.input(TEXT, Input::Edit("Unsaved".into())));
        drop(ui);
        assert!(!path.exists());
        let mut ui = setup(&path);
        assert!(ui.shortcut(shortcut(), Some("draft")));
        assert!(ui.input(TEXT, Input::Edit("Saved".into())));
        assert!(ui.input("capture-save", Input::Activate));
        if run_job {
            ui.take_requests().pop().unwrap().run().unwrap();
        }
        drop(ui);
        assert!(
            path.exists(),
            "Closing immediately after Capture lost the submitted record"
        );
        let disk = saved(&path);
        assert_eq!(disk["captures"].as_array().unwrap().len(), 1);
        assert_eq!(disk["work_items"].as_array().unwrap().len(), 1);
        assert_eq!(disk["work_items"][0]["title"], "Saved");
    }
}

#[test]
fn global_capture_live_store_reopens_the_linked_task_and_rejects_a_second_writer() {
    use crate::chat::{desktop_with_files, DesktopServices, FileStore};
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let live = || {
        let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
            .with_desktop_workspace(path.clone())
            .with_live_store(path.clone());
        let app = desktop_with_files(
            Some(root.path()),
            Some(root.path()),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            services,
            |_| unreachable!(),
        )
        .unwrap();
        Session::new(app, 1200., 720.)
    };
    let mut ui = live();
    assert!(ui.shortcut(shortcut(), Some("draft")));
    assert!(ui.input(TEXT, Input::Edit("Prune citrus trees".into())));
    assert!(ui.input("capture-save", Input::Activate));
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(SAVE))
        .unwrap();
    assert!(ui.complete(job.run().unwrap()));
    let mut read_only = live();
    assert!(!read_only.shortcut(shortcut(), Some("draft")));
    drop(read_only);
    assert!(ui.input("draft", Input::Edit("Follow up".into())));
    drop(ui);
    let before = saved(&path);
    let mut ui = live();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.node("task-list").is_some());
    assert!(ui.input("task-list", Input::Down));
    assert!(ui.input("task-list", Input::Activate));
    assert!(ui.input("task-detail-title", Input::Edit("Review branches".into())));
    drop(ui);
    let after = saved(&path);
    assert_eq!(before["captures"], after["captures"]);
    assert_eq!(after["work_items"].as_array().unwrap().len(), 1);
    assert_eq!(after["work_items"][0]["title"], "Review branches");
    assert_eq!(
        before["captures"][0]["target_id"],
        after["work_items"][0]["id"]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn global_capture_tall_type_tabs_keep_the_editor_and_footer_reachable() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut ui = Session::with_scroll_areas(model(&path), 640., 480.);
    ui.take_requests();
    assert!(ui.shortcut(shortcut(), Some("draft")));
    assert_eq!(ui.take_focus(), Some(TEXT));
    for (width, height) in [(640., 480.), (1280., 820.), (480., 340.), (390., 270.)] {
        ui.resize(width, height);
        let first = ui.node("capture-task").expect("first choice").bounds;
        let last = ui.node("capture-message").expect("last choice").bounds;
        assert!(
            first.height >= 48.,
            "Capture type buttons need room for an icon above each label"
        );
        assert!(last.height >= 48.);
        assert_eq!(last.y > first.y, width < 508.);
        let editor = ui.node(TEXT).unwrap();
        assert!(
            editor.bounds.height >= 85.,
            "small editor: {:?}",
            editor.bounds
        );
        let save = ui.node("capture-save").unwrap();
        assert!(save.scroll.is_none());
        assert!(save.bounds.y + save.bounds.height <= height && save.bounds.height >= 30.);
        if height < 350. {
            assert!(
                editor.scroll.is_some(),
                "Capture body must scroll above the footer"
            );
        }
    }
    assert!(ui.input("capture-cancel", Input::Activate));
    assert!(!path.exists());
}
