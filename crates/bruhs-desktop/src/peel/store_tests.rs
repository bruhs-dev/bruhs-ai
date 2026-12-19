use super::*;
use peel::{Control, Input, Session};
use std::{env, fs, process::Command};

const CHILD: &str = "BRUHS_PEEL_STORE_CHILD";

fn draft(ui: &Session<impl peel::App>) -> String {
    match &ui.node("draft").expect("composer").control {
        Control::Editor { value, .. } => value.clone(),
        _ => panic!("expected the composer"),
    }
}

#[test]
fn every_launch_mode_reads_and_writes_the_desktop_workspace() {
    if env::var_os(CHILD).is_none() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("project")).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "store_tests::every_launch_mode_reads_and_writes_the_desktop_workspace",
                "--nocapture",
            ])
            .current_dir(&root)
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", &root)
            .env("PATH", "/usr/bin:/bin")
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("BRUHS_WORKBENCH_DIR", root.join("workbench"))
            .env("BRUHS_ATTACHMENTS_DIR", root.join("attachments"))
            .env("BRUHS_DESKTOP_STATE_FILE", root.join("desktop-state.json"))
            .status()
            .unwrap();
        assert!(status.success());
        assert!(root.join("verified").is_file(), "the child must run");
        return;
    }
    let home = env::current_dir().unwrap();
    assert_eq!(env::var_os("HOME").unwrap(), home.as_os_str());
    let state = paths::desktop_state_file().unwrap();
    assert_eq!(state, home.join("desktop-state.json"));
    let project = home.join("project");
    fs::write(
        &state,
        serde_json::to_vec(&serde_json::json!({
            "active_thread_id": "general",
            "permission_mode": "acceptEdits",
            "sidebar_tab": "kept",
            "threads": [
                {"id": "general", "title": "General", "project_name": "",
                 "project_path": home.to_str().unwrap(), "model_id": "codex/fixture",
                 "updated_at_ms": 2, "messages": [{"role": "user", "content": "hello"}]},
                {"id": "work", "title": "Work", "project_name": "project",
                 "project_path": project.to_str().unwrap(), "model_id": "claude/fixture",
                 "permission_mode": "plan", "updated_at_ms": 1, "messages": []}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let app = Arc::new(
        AppState::builder()
            .secret_store(bruhs_core::secrets::SecretStore::in_memory())
            .connections(bruhs_core::connections::Connections::in_memory())
            .build(),
    );
    let open = |root: Option<&Path>, model: &str| {
        Session::new(
            desktop_with_preferences(
                runtime.handle().clone(),
                app.clone(),
                root,
                model.parse().unwrap(),
                file_store,
                bruhs_desktop::capture_preferences::Preferences::load(),
                paths::desktop_state_file(),
            )
            .unwrap(),
            1280.,
            740.,
        )
    };
    let mut ui = open(Some(&project), "codex/fixture");
    assert!(ui.input("draft", Input::Edit("from --project".into())));
    let mut second = open(None, "codex/fixture");
    assert_eq!(second.node("title").unwrap().control.name(), "General");
    assert_eq!(
        second.node("access-mode").unwrap().control.name(),
        "Accept edits"
    );
    assert!(second.input("draft", Input::Edit("lost".into())));
    drop(second);
    drop(ui);
    let bytes = fs::read(&state).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("lost"));
    let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["threads"][1]["peel"]["draft"], "from --project");
    assert_eq!(saved["threads"][1]["model_id"], "claude/fixture");
    assert_eq!(saved["sidebar_tab"], "kept");
    assert!(saved["threads"][0].get("peel").is_none());
    assert_eq!(saved["peel"]["store_version"], 1);

    let ui = open(None, "cursor/default");
    assert!(draft(&ui).is_empty());
    drop(ui);
    let ui = open(Some(&project), "codex/fixture");
    assert_eq!(draft(&ui), "from --project");
    drop(ui);
    let data = bruhs_os::BaseDirs::new()
        .unwrap()
        .data_dir()
        .join("bruhs-ai/peel");
    assert!(fs::read_dir(&data).unwrap().all(|entry| entry
        .unwrap()
        .path()
        .extension()
        .is_none_or(|ext| ext != "json")));
    fs::write(home.join("verified"), "").unwrap();
}
