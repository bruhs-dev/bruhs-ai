use super::*;
use bruhs_models::AttachmentMeta;
use std::sync::Mutex;

#[derive(Default)]
struct Fixture {
    events: Mutex<Vec<String>>,
}

impl Fixture {
    fn log(&self, event: &str, name: &str) {
        self.events.lock().unwrap().push(format!("{event} {name}"));
    }
}

impl KnowledgeStorage for Fixture {
    fn store(&self, path: &Path) -> Result<AttachmentMeta, &'static str> {
        let name = path.to_str().unwrap();
        self.log("copy", name);
        if name == "large" {
            return Err("Too large");
        }
        Ok(AttachmentMeta {
            file_name: name.to_owned(),
            id: format!("copy-{name}"),
            size_bytes: 23,
            mime_type: "text/plain".into(),
        })
    }

    fn open(&self, id: &str) -> Result<(), &'static str> {
        self.log("open", id);
        Ok(())
    }

    fn remove(&self, ids: &[String]) {
        for id in ids {
            self.log("remove", id);
        }
    }
}

fn files(path: &Path, storage: Arc<Fixture>) -> Session<Sidebar> {
    let doc = KnowledgeDocument::new("Garden", "Notes", 11);
    let bytes = serde_json::to_vec(&serde_json::json!({
        "threads": [], "knowledge_documents": [doc], "extra": [true]
    }))
    .unwrap();
    std::fs::write(path, bytes).unwrap();
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.into());
    model.dock.library.writable = true;
    model.dock.library.storage = Some(storage);
    let mut ui = Session::new(model, 1180., 780.);
    ui.take_requests();
    launch(&mut ui, 5);
    finish(&mut ui);
    assert!(ui.input("knowledge-list", Input::Open(0)));
    assert!(ui.input("knowledge-files", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-attach"));
    ui
}

fn choose(ui: &mut Session<Sidebar>, paths: &[&str]) {
    assert!(ui.input("knowledge-attach", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    let completion = prompt
        .finish(Ok(paths.iter().map(PathBuf::from).collect()))
        .unwrap();
    assert!(ui.complete(completion));
}

#[test]
fn file_selection_from_a_closed_panel_cannot_attach_to_a_reopened_document() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let storage = Arc::new(Fixture::default());
    let mut ui = files(&path, storage.clone());
    assert!(ui.input("knowledge-attach", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert!(ui.input("knowledge-files", Input::Activate));
    assert!(ui.complete(prompt.finish(Ok(vec!["secret".into()])).unwrap()));
    choose(&mut ui, &[]);
    assert!(ui.take_requests().is_empty());
    assert!(storage.events.lock().unwrap().is_empty());
}

#[test]
fn failed_file_batch_and_busy_workspace_roll_back_only_new_payloads() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let storage = Arc::new(Fixture::default());
    let mut ui = files(&path, storage.clone());
    let bytes = std::fs::read(&path).unwrap();
    choose(&mut ui, &["one", "large"]);
    finish(&mut ui);
    assert!(ui.node("knowledge-edit-error").is_some());
    let _lock = bruhs_os::state_file::acquire_lock(&path).unwrap();
    choose(&mut ui, &["two"]);
    finish(&mut ui);
    assert_eq!(
        *storage.events.lock().unwrap(),
        [
            "copy one",
            "copy large",
            "remove copy-one",
            "copy two",
            "remove copy-two"
        ]
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(!path.with_extension("json.bak").exists());
}

#[test]
fn open_attachment_by_identity_then_delete_only_after_confirmed_successful_write() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let storage = Arc::new(Fixture::default());
    let mut ui = files(&path, storage.clone());
    choose(&mut ui, &["orange.txt", "second"]);
    assert!(storage.events.lock().unwrap().is_empty());
    finish(&mut ui);
    let bytes = std::fs::read(&path).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let doc = &data["knowledge_documents"][0];
    assert_eq!(doc["attachments"][1]["id"], "copy-second");
    assert_eq!(doc["versions"].as_array().unwrap().len(), 1);
    assert!(ui.input("knowledge-files", Input::Activate));
    ui.resize(390., 600.);
    assert!(ui.input("knowledge-attachments", Input::Open(1)));
    finish(&mut ui);
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert!(ui.input("knowledge-delete", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-cancel"));
    assert!(!ui.shortcut(
        peel::Shortcut::character('s', false, false),
        Some("knowledge-cancel")
    ));
    let lock = bruhs_os::state_file::acquire_lock(&path).unwrap();
    assert!(ui.input("knowledge-confirm-delete", Input::Activate));
    finish(&mut ui);
    drop(lock);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        *storage.events.lock().unwrap(),
        ["copy orange.txt", "copy second", "open copy-second"]
    );
    assert!(ui.input("knowledge-confirm-delete", Input::Activate));
    assert!(!ui.input("knowledge-confirm-delete", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert_eq!(
        &storage.events.lock().unwrap()[3..],
        ["remove copy-orange.txt", "remove copy-second"]
    );
    let after: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(after["knowledge_documents"], serde_json::json!([]));
    assert_eq!(after["extra"], serde_json::json!([true]));
    assert_eq!(
        std::fs::read(path.with_extension("json.bak")).unwrap(),
        bytes
    );
}
