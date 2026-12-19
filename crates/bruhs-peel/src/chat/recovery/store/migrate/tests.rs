use super::super::super::{open as checkpoint, open_with_history, state_file};
use super::super::open as store;
use super::*;
use crate::{chat::with_setup, Sidebar};
use peel::{Input, Session};
use serde_json::{json, Value};
use std::path::PathBuf;

const FIXTURE: &[u8] = include_bytes!(
    "../../../../../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json"
);

fn initial() -> Sidebar {
    with_setup(
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        |_| panic!("no turn expected"),
    )
    .unwrap()
}

fn chat(id: &str, title: &str, draft: &str) -> Value {
    json!({
        "id": id, "title": title, "updated_at_ms": 5, "project_name": "",
        "project_path": "/nowhere", "model_id": "claude/fixture", "model_options": {},
        "messages": [{"role": "user", "content": "question"}, {"role": "assistant", "content": "answer"}],
        "session_id": format!("{id}-session"), "session_provider": "claude", "fresh_session": false,
        "prompt_queue": [], "peel_draft": draft, "peel_chips": []
    })
}

fn checkpoint_file(directory: &Path, name: &str, threads: Vec<Value>, archive: Value) -> PathBuf {
    fs::create_dir_all(directory).unwrap();
    let path = directory.join(name);
    let active = threads[0]["id"].clone();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "peel_chat_version": 1, "launch_project": "general:/nowhere", "provider": "claude",
            "current_model": "claude/fixture", "active_thread_id": active, "threads": threads,
            "peel_archive": archive, "task_linked": ["native-1"],
            "saved_prompts": [], "favorite_models": [], "recent_projects": []
        }))
        .unwrap(),
    )
    .unwrap();
    path
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn ids(saved: &Value) -> Vec<String> {
    saved["threads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn checkpoints_fold_in_once_keeping_sessions_archives_and_links() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, FIXTURE).unwrap();
    let peel = dir.path().join("peel");
    let source = checkpoint_file(
        &peel,
        "claude-0.json",
        vec![
            chat("native-1", "Native", "first draft"),
            chat("native-2", "Archived", "kept draft"),
        ],
        json!([{"id": "native-2", "archived_at": 7}]),
    );
    let original = fs::read(&source).unwrap();
    drop(store(initial(), dir.path(), &path).unwrap());
    let saved = read(&path);
    assert_eq!(ids(&saved), ["thread-a", "thread-b", "native-1"]);
    let native = &saved["threads"][2];
    assert_eq!(native["session_id"], "native-1-session");
    assert_eq!(native["session_provider"], "claude");
    assert_eq!(native["peel"]["draft"], "first draft");
    assert_eq!(native["messages"][1]["content"], "answer");
    let archived = &saved["archived_threads"][0];
    assert_eq!(archived["thread"]["id"], "native-2");
    assert_eq!(archived["archived_at"], 7);
    assert_eq!(archived["draft"], "kept draft");
    assert_eq!(saved["peel"]["task_linked"], json!(["native-1"]));
    let marker = &saved["peel"]["migrated"][0];
    assert_eq!(marker["file"], "claude-0.json");
    assert_eq!(saved["threads"][0], read_fixture()["threads"][0]);
    assert_eq!(
        fs::read(&source).unwrap(),
        original,
        "checkpoints stay on disk"
    );
    let after = fs::read(&path).unwrap();
    drop(store(initial(), dir.path(), &path).unwrap());
    assert_eq!(
        fs::read(&path).unwrap(),
        after,
        "a second run changes nothing"
    );
}

fn read_fixture() -> Value {
    serde_json::from_slice(FIXTURE).unwrap()
}

#[test]
fn busy_or_broken_checkpoints_are_skipped_and_reported() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, FIXTURE).unwrap();
    let peel = dir.path().join("peel");
    let busy = checkpoint_file(
        &peel,
        "claude-1.json",
        vec![chat("busy", "Busy", "")],
        json!([]),
    );
    fs::write(peel.join("codex-2.json"), b"{not json").unwrap();
    let lease = state_file::acquire_lock(&busy.with_extension("window")).unwrap();
    let report = run(&path, &peel);
    assert!(report.merged.is_empty());
    assert_eq!(report.skipped.len(), 2, "{report:?}");
    assert!(report
        .skipped
        .iter()
        .any(|(file, why)| file == "claude-1.json" && why.contains("open")));
    assert!(report
        .skipped
        .iter()
        .any(|(file, _)| file == "codex-2.json"));
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
    drop(lease);
    let report = run(&path, &peel);
    assert_eq!(report.merged, ["claude-1.json"]);
    assert!(ids(&read(&path)).contains(&"busy".to_owned()));
}

#[test]
fn imported_history_copies_do_not_come_back_as_duplicates() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, FIXTURE).unwrap();
    let mut ui = Session::new(
        open_with_history(initial(), dir.path(), Some(&path)).unwrap(),
        1280.,
        740.,
    );
    assert_eq!(ui.model().threads.len(), 2);
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("draft", Input::Edit("my own chat".into())));
    let native = ui.model().current.clone();
    drop(ui);
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
    let report = run(&path, &dir.path().join("peel"));
    assert_eq!(report.duplicates, 2, "{report:?}");
    let saved = read(&path);
    assert_eq!(ids(&saved), ["thread-a", "thread-b", native.as_str()]);
    assert_eq!(saved["threads"][2]["peel"]["draft"], "my own chat");
    drop(checkpoint(initial(), dir.path()).unwrap());
}

#[test]
fn a_continued_import_is_kept_and_marked_as_derived() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, FIXTURE).unwrap();
    let peel = dir.path().join("peel");
    let fixture = read_fixture();
    let mut messages: Vec<Value> = fixture["threads"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let message: StoredMessage = serde_json::from_value(m.clone()).unwrap();
            serde_json::to_value(message.transcript_only()).unwrap()
        })
        .collect();
    messages.push(json!({"role": "user", "content": "a follow up"}));
    let mut copy = chat("copy", "General chat", "");
    copy["messages"] = Value::Array(messages);
    copy["desktop_history"] = json!(true);
    copy["session_id"] = Value::Null;
    copy["session_provider"] = Value::Null;
    checkpoint_file(&peel, "codex-3.json", vec![copy], json!([]));
    let report = run(&path, &peel);
    assert_eq!(report.duplicates, 0);
    let saved = read(&path);
    let kept = &saved["threads"][2];
    assert_eq!(kept["id"], "copy");
    assert_eq!(kept["peel"]["derived_from"], "thread-a");
    assert_eq!(kept["peel"]["desktop_history"], true);
    assert_eq!(
        kept["messages"][0]["peel"]["local_only"], true,
        "{}",
        kept["messages"]
    );
}
