use super::*;
use bruhs_models::delivery::{DeliveryPreferences, SetDeliveryPreference};

const PNG: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/claude@3x.png"));

struct Images;

impl crate::chat::CodeHost for Images {
    fn project_image(&self, path: &Path) -> Result<Vec<u8>, String> {
        match path.to_str().unwrap() {
            "test.png" => Ok(PNG.to_vec()),
            "wrong.png" => Ok(vec![0; 16]),
            _ => unreachable!(),
        }
    }
    fn delivery(&self) -> Result<DeliveryPreferences, String> {
        unreachable!()
    }
    fn set_delivery(&self, _: SetDeliveryPreference) -> Result<DeliveryPreferences, String> {
        unreachable!()
    }
    fn worktree_folder(&self) -> Result<PathBuf, String> {
        unreachable!()
    }
    fn choose_worktree_folder(&self, _: &Path) -> Result<PathBuf, String> {
        unreachable!()
    }
    fn background_paused(&self) -> bool {
        true
    }
    fn fetch_checkout(&self, _: &Path) -> Result<bool, String> {
        unreachable!()
    }
    fn fast_forward_checkout(&self, _: &Path) -> Result<bool, String> {
        unreachable!()
    }
}

fn picker(ui: &mut Session<Sidebar>, names: &[&str]) {
    assert!(ui.input("choose-project-image", Input::Activate));
    let request = ui.take_file_prompt().unwrap();
    assert_eq!(request.title, "Choose project icon");
    assert!(!request.folder);
    let paths = names.iter().map(PathBuf::from).collect();
    assert!(ui.complete(request.finish(Ok(paths)).unwrap()));
}

#[test]
fn project_icon_rejects_read_only_invalid_and_stale_image_changes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, serde_json::to_vec(&workspace()).unwrap()).unwrap();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |app| {
        app.dock.code.host = Some(Arc::new(Images));
    })
    .unwrap();
    let mut reader = window(dir.path(), &path).unwrap();
    select_project(&mut reader, "/alpha");
    assert!(!reader
        .node("choose-project-emoji")
        .unwrap()
        .control
        .is_enabled());
    assert!(!reader.input("choose-project-emoji", Input::Activate));
    assert!(reader.take_requests().is_empty());
    drop(reader);

    select_project(&mut ui, "/alpha");
    assert!(ui.input("choose-project-emoji", Input::Activate));
    for value in [
        "aa",
        "",
        "🛟🍊",
        "👩🏽‍💻\n🍊",
        &format!("a{}", "\u{0300}".repeat(32)),
    ] {
        assert!(ui.input("custom-project-emoji", Input::Edit(value.into())));
        assert!(ui.input("apply-project-emoji", Input::Activate));
        assert!(ui.node("project-icon-error").is_some());
        assert!(ui.take_requests().is_empty());
    }
    picker(&mut ui, &[]);
    assert_eq!(ui.take_focus(), Some("choose-project-image"));
    assert!(ui.take_requests().is_empty());
    picker(&mut ui, &["a", "b"]);
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("project-icon-error").is_some());
    picker(&mut ui, &["wrong.png"]);
    step(&mut ui);
    assert!(ui.node("project-icon-error").is_some());
    assert!(ui.take_requests().is_empty());
    picker(&mut ui, &["test.png"]);
    let image = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("choose-project-emoji"));
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(!ui.complete(image));
    assert!(ui.input("choose-project-image", Input::Activate));
    let stale = ui.take_file_prompt().unwrap();
    assert!(ui.input("project-settings-back", Input::Activate));
    let index = ui
        .model()
        .projects
        .iter()
        .position(|p| p.path == "/beta")
        .unwrap();
    assert!(ui.input("settings-project-list", Input::Open(index as u64)));
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(ui.complete(stale.finish(Ok(vec!["test.png".into()])).unwrap()));
    assert!(ui.take_requests().is_empty());
    assert!(ui.model().project_marks.saved.is_empty());
    picker(&mut ui, &["test.png"]);
    step(&mut ui);
    assert_eq!(
        ui.model()
            .project_marks
            .folder("/beta")
            .unwrap()
            .thumbnail(),
        Some(PNG)
    );
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(
        saved["project_defaults"]["/beta"]["artwork"],
        json!({"png":{"data":bruhs_models::base64::STANDARD.encode(PNG)}})
    );
    assert!(saved["project_defaults"].get("/alpha").is_none());
    let mut ui = window(dir.path(), &path).unwrap();
    select_project(&mut ui, "/beta");
    assert_eq!(
        ui.model()
            .project_marks
            .folder("/beta")
            .unwrap()
            .thumbnail(),
        Some(PNG)
    );
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(ui.input("project-icon-kiwi", Input::Activate));
    save(&mut ui);
    assert_eq!(
        read(&path)["project_defaults"]["/beta"]["artwork"],
        json!({"emoji":"🥝"})
    );
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(ui.input("reset-project-icon", Input::Activate));
    save(&mut ui);
    assert!(read(&path)["project_defaults"].get("/beta").is_none());
}

#[test]
fn project_icon_retains_new_defaults_and_rejects_a_conflicting_icon() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, serde_json::to_vec(&workspace()).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    select_project(&mut ui, "/alpha");
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(ui.input("project-icon-peach", Input::Activate));
    let mut data = read(&path);
    data["project_defaults"] = json!({"/alpha":{"future":9}});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    save(&mut ui);
    data = read(&path);
    assert_eq!(
        data["project_defaults"]["/alpha"],
        json!({"artwork":{"emoji":"🍑"},"future":9})
    );
    data["project_defaults"]["/alpha"]["artwork"] = json!({"emoji":"⛳️"});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(ui.input("reset-project-icon", Input::Activate));
    save(&mut ui);
    assert_eq!(read(&path)["project_defaults"], data["project_defaults"]);
    assert!(ui.model().live.as_ref().unwrap().failed_save());
}
