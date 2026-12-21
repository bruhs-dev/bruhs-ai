use super::super::{state_file, Selection};
use super::*;
use crate::projects::Project;
use peel::{Control, Input, Session};
use serde_json::{json, Value};

mod folders;
mod fork;
mod kiro;
#[cfg(target_os = "macos")]
mod meetings;
mod pulls;
mod roles;
mod scripts;
mod wrapping;

const FIXTURE: &[u8] =
    include_bytes!("../../../../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");

struct Scripted(std::collections::VecDeque<crate::chat::Event>);

impl crate::chat::Turn for Scripted {
    fn poll_event(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<crate::chat::Event> {
        self.0
            .pop_front()
            .map_or(std::task::Poll::Pending, std::task::Poll::Ready)
    }
}

type Sent = std::rc::Rc<std::cell::RefCell<Vec<crate::chat::Request>>>;

fn launch(
    data: &Path,
    store: &Path,
    root: Option<&Path>,
    sent: &Sent,
) -> io::Result<Session<Sidebar>> {
    launch_with(data, store, root, sent, |_| {})
}

fn launch_with(
    data: &Path,
    store: &Path,
    root: Option<&Path>,
    sent: &Sent,
    edit: impl FnOnce(&mut Sidebar),
) -> io::Result<Session<Sidebar>> {
    use crate::chat::Event;
    let log = sent.clone();
    let initial = crate::chat::with_setup(
        root,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        move |request| {
            let answer = format!("answer to {}", request.prompt.lines().last().unwrap_or(""));
            log.borrow_mut().push(request);
            Box::new(Scripted(
                [
                    Event::Session(Some("codex-session".into())),
                    Event::Text(answer),
                    Event::Done,
                ]
                .into(),
            ))
        },
    )?;
    let mut sidebar = open(initial, data, store)?;
    sidebar.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
    edit(&mut sidebar);
    Ok(Session::new(sidebar, 1280., 740.))
}

fn window(data: &Path, store: &Path) -> io::Result<Session<Sidebar>> {
    launch(data, store, None, &Sent::default())
}

fn step(ui: &mut Session<Sidebar>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    let ready = jobs.pop().unwrap().run().unwrap();
    assert!(ui.complete(ready));
}

fn save(ui: &mut Session<Sidebar>) {
    step(ui);
    step(ui);
}

fn fixture(dir: &Path) -> PathBuf {
    let path = dir.join("desktop-state.json");
    fs::write(&path, FIXTURE).unwrap();
    path
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn key(ui: &Session<Sidebar>, id: &str) -> u64 {
    ui.model().threads[id].key
}

fn open_thread(ui: &mut Session<Sidebar>, id: &str) {
    let key = key(ui, id);
    assert!(ui.input("threads", Input::Open(key)));
    assert_eq!(ui.model().current, id);
}

fn draft(ui: &Session<Sidebar>) -> String {
    match &ui.node("draft").unwrap().control {
        Control::Editor { value, .. } => value.clone(),
        _ => panic!("expected the composer"),
    }
}

fn send(ui: &mut Session<Sidebar>, text: &str) {
    assert!(ui.input("draft", Input::Edit(text.into())));
    assert!(ui.input("send", Input::Activate));
    for _ in 0..3 {
        ui.poll_local(|| {});
    }
}

#[test]
fn the_gpui_fixture_opens_with_its_ids_and_is_not_rewritten() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let ui = window(dir.path(), &path).unwrap();
    let model = ui.model();
    assert_eq!(model.current, "thread-b");
    assert!(model.threads.contains_key("thread-a"));
    let project = &model.threads["thread-b"];
    assert_eq!(model.project_name(project), "bruhs-ai");
    assert!(model.live.as_ref().unwrap().missing_project(project));
    assert_eq!(project.model.id, "gpt-5.5");
    assert!(ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Folder unavailable"));
    drop(ui);
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
}

#[test]
fn a_draft_edit_patches_only_peel_owned_bytes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    open_thread(&mut ui, "thread-a");
    assert!(ui.input("draft", Input::Edit("unsent 🍊".into())));
    save(&mut ui);
    drop(ui);
    let saved = fs::read_to_string(&path).unwrap();
    let original = std::str::from_utf8(FIXTURE).unwrap();
    let mut before: Value = serde_json::from_str(original).unwrap();
    let after: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(after["threads"][0]["peel"]["draft"], "unsent 🍊");
    let mut changed = after.clone();
    changed["threads"][0]
        .as_object_mut()
        .unwrap()
        .remove("peel");
    changed.as_object_mut().unwrap().remove("peel");
    before["active_thread_id"] = after["active_thread_id"].clone();
    assert_eq!(changed, before);
    let message = &after["threads"][0]["messages"][1];
    assert_eq!(message["usage"]["cache_read_input_tokens"], 5);
    assert_eq!(after["threads"][0]["branch"], "main");
    assert_eq!(after["threads"][0]["updated_at"], "now");
    assert_eq!(after["sidebar_tab"], before["sidebar_tab"]);
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().current, "thread-a");
    assert_eq!(draft(&ui), "unsent 🍊");
}

#[test]
fn a_turn_appends_messages_and_records_its_session_owner() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    let id = ui.model().current.clone();
    send(&mut ui, "first question");
    drop(ui);
    let saved = read(&path);
    let thread = &saved["threads"][0];
    assert_eq!(thread["id"], id.as_str());
    assert_eq!(thread["session_id"], "codex-session");
    assert_eq!(thread["session_provider"], "codex");
    assert_eq!(thread["permission_mode"], "default");
    assert_eq!(thread["messages"][0]["role"], "user");
    assert_eq!(thread["messages"][1]["content"], "answer to first question");
    assert_eq!(saved["peel"]["store_version"], 1);
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    assert_eq!(ui.model().current, id);
    send(&mut ui, "second question");
    assert_eq!(
        sent.borrow().last().unwrap().session.as_deref(),
        Some("codex-session")
    );
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["threads"][0]["messages"].as_array().unwrap().len(), 4);
}

#[test]
fn a_foreign_session_stays_on_disk_while_the_thread_starts_fresh() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let home = Project::from_directory(&bruhs_os::home_dir().unwrap()).unwrap();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "active_thread_id": "gpui",
            "threads": [{
                "id": "gpui", "title": "Claude chat", "project_name": "",
                "project_path": home.path, "model_id": "codex/fixture",
                "session_id": "claude-session", "session_provider": "claude",
                "goal": {"text": "keep"}, "messages": [
                    {"role": "user", "content": "hi", "checkpoint": "tree"},
                    {"role": "assistant", "content": "hello", "usage": {"input_tokens": 3, "output_tokens": 4}}
                ]
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    send(&mut ui, "next");
    assert!(sent.borrow().last().unwrap().session.is_none());
    drop(ui);
    let saved = read(&path);
    let thread = &saved["threads"][0];
    assert_eq!(thread["goal"]["text"], "keep");
    assert_eq!(thread["messages"][0]["checkpoint"], "tree");
    assert_eq!(thread["messages"][1]["usage"]["output_tokens"], 4);
    assert_eq!(thread["messages"].as_array().unwrap().len(), 4);
    assert_eq!(thread["session_provider"], "codex");
}

#[test]
fn a_second_window_opens_read_only_and_never_writes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let first = window(dir.path(), &path).unwrap();
    let mut second = window(dir.path(), &path).unwrap();
    assert!(second
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Folder unavailable"));
    open_thread(&mut second, "thread-a");
    assert!(second.node("notice").unwrap().control.name().contains(BUSY));
    assert!(second.input("draft", Input::Edit("lost".into())));
    assert!(second.take_requests().is_empty());
    let phone = |ui: &Session<Sidebar>| {
        ui.model()
            .live
            .as_ref()
            .and_then(|live| live.recovery.as_ref())
            .and_then(Recovery::phone_directory)
    };
    assert_eq!(phone(&first), Some(dir.path().join("peel/desktop.connect")));
    assert_eq!(phone(&second), None);
    drop(second);
    drop(first);
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
}

#[cfg(unix)]
#[test]
fn a_symlinked_peel_folder_is_refused() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.path().join("peel")).unwrap();
    let error = window(dir.path(), &path).err().expect("refused");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
}

#[test]
fn a_damaged_primary_opens_its_backup_read_only() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, b"{broken").unwrap();
    fs::write(state_file::backup_path(&path), FIXTURE).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().current, "thread-b");
    open_thread(&mut ui, "thread-a");
    assert!(ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains(RECOVERED));
    assert!(ui.input("draft", Input::Edit("not saved".into())));
    assert!(ui.take_requests().is_empty());
    drop(ui);
    assert_eq!(fs::read(&path).unwrap(), b"{broken");
    fs::remove_file(state_file::backup_path(&path)).unwrap();
    assert!(window(dir.path(), &path).is_err());
}

#[test]
fn an_outside_write_between_saves_is_kept() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    open_thread(&mut ui, "thread-a");
    assert!(ui.input("draft", Input::Edit("first".into())));
    save(&mut ui);
    let mut outside = read(&path);
    outside["meeting_prefs"] = json!({"whisper_model": "large"});
    outside["threads"][1]["role"] = json!("reviewer");
    fs::write(&path, serde_json::to_vec(&outside).unwrap()).unwrap();
    assert!(ui.input("draft", Input::Edit("second".into())));
    save(&mut ui);
    assert!(ui.node("retry-save").is_none());
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["meeting_prefs"]["whisper_model"], "large");
    assert_eq!(saved["threads"][1]["role"], "reviewer");
    assert_eq!(saved["threads"][0]["peel"]["draft"], "second");
}

#[test]
fn a_save_waits_out_another_writers_brief_lock() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    open_thread(&mut ui, "thread-a");
    assert!(ui.input("draft", Input::Edit("after the dock save".into())));
    let lock = state_file::acquire_lock(&path).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        drop(lock);
    });
    save(&mut ui);
    release.join().unwrap();
    assert!(ui.node("retry-save").is_none());
    drop(ui);
    assert_eq!(
        read(&path)["threads"][0]["peel"]["draft"],
        "after the dock save"
    );
}

#[test]
fn a_recorded_migration_stays_done_after_its_chat_is_deleted() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let checkpoints = dir.path().join("peel");
    fs::create_dir_all(&checkpoints).unwrap();
    fs::write(
        checkpoints.join("claude-0.json"),
        serde_json::to_vec(&json!({
            "peel_chat_version": 1, "launch_project": "general:/nowhere", "provider": "claude",
            "current_model": "claude/fixture", "active_thread_id": "native-1",
            "threads": [{
                "id": "native-1", "title": "Native", "updated_at_ms": 5, "project_name": "",
                "project_path": "/nowhere", "model_id": "claude/fixture", "model_options": {},
                "messages": [{"role": "user", "content": "question"}],
                "session_id": null, "fresh_session": false, "prompt_queue": [],
                "peel_draft": "", "peel_chips": []
            }],
            "peel_archive": [], "saved_prompts": [], "favorite_models": [], "recent_projects": []
        }))
        .unwrap(),
    )
    .unwrap();
    drop(window(dir.path(), &path).unwrap());
    let mut saved = read(&path);
    assert_eq!(saved["peel"]["migrated"][0]["file"], "claude-0.json");
    let threads = saved["threads"].as_array_mut().unwrap();
    let before = threads.len();
    threads.retain(|thread| thread["id"] != "native-1");
    assert_eq!(threads.len(), before - 1);
    fs::write(&path, serde_json::to_vec_pretty(&saved).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    assert!(!ui.model().threads.contains_key("native-1"));
    drop(ui);
    let after = read(&path);
    assert!(after["threads"]
        .as_array()
        .unwrap()
        .iter()
        .all(|thread| thread["id"] != "native-1"));
    assert_eq!(after["peel"]["migrated"], saved["peel"]["migrated"]);
}

#[test]
fn archive_restore_and_delete_move_records_like_gpui() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut ui = window(dir.path(), &path).unwrap();
    open_thread(&mut ui, "thread-a");
    assert!(ui.input("draft", Input::Edit("kept with the archive".into())));
    let thread = key(&ui, "thread-a");
    assert!(ui.input("threads", Input::ContextMenu(thread, "archive")));
    drop(ui);
    let saved = read(&path);
    let ids = |saved: &Value| -> Vec<String> {
        saved["threads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(
        !ids(&saved).contains(&"thread-a".to_owned()),
        "{:?}",
        ids(&saved)
    );
    assert!(ids(&saved).contains(&"thread-b".to_owned()));
    let record = &saved["archived_threads"][0];
    assert_eq!(record["thread"]["id"], "thread-a");
    assert_eq!(record["draft"], "kept with the archive");
    assert!(record["thread"]["peel"].get("draft").is_none());
    assert_eq!(record["thread"]["messages"][1]["usage"]["input_tokens"], 12);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-archived", Input::Activate));
    let archived = ui.model().archive.threads["thread-a"].key;
    assert!(ui.input("archive-list", Input::Open(archived)));
    assert!(ui.input("archive-restore", Input::Activate));
    drop(ui);
    let saved = read(&path);
    assert!(saved["archived_threads"].as_array().unwrap().is_empty());
    let restored = saved["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "thread-a")
        .unwrap();
    assert_eq!(restored["peel"]["draft"], "kept with the archive");
    let mut outside = saved.clone();
    outside["title_requests"] = json!({"thread-a": {"attempts": 1}, "thread-b": {"attempts": 2}});
    outside["hidden_inline_thread_details"] = json!(["thread-a"]);
    fs::write(&path, serde_json::to_vec(&outside).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let thread = key(&ui, "thread-a");
    ui.dispatch(crate::Action::Archive(crate::archive::Event::AskRemove(
        thread,
    )));
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    drop(ui);
    let saved = read(&path);
    assert!(!ids(&saved).contains(&"thread-a".to_owned()));
    assert_eq!(
        saved["title_requests"],
        json!({"thread-b": {"attempts": 2}})
    );
    assert_eq!(saved["hidden_inline_thread_details"], json!([]));
}

#[test]
fn an_empty_store_gets_the_first_thread_on_the_first_save() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut ui = window(dir.path(), &path).unwrap();
    let id = ui.model().current.clone();
    assert!(!path.exists());
    assert!(ui.input("draft", Input::Edit("hello".into())));
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["threads"][0]["id"], id.as_str());
    assert_eq!(saved["threads"][0]["title"], "New thread");
    assert_eq!(saved["threads"][0]["peel"]["draft"], "hello");
    assert!(!state_file::backup_path(&path).exists());
    assert!(ui.input("draft", Input::Edit("hello again".into())));
    save(&mut ui);
    assert!(state_file::backup_path(&path).exists());
}

#[test]
fn a_project_launch_uses_the_saved_permissions_for_its_first_turn() {
    use bruhs_models::agent::PermissionMode;

    for threads in [
        json!([]),
        json!([{"id": "general", "title": "General", "project_name": "", "messages": []}]),
    ] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let project = dir.path().join("project");
        fs::create_dir(&project).unwrap();
        let folder = Project::from_directory(&project).unwrap();
        let path = dir.path().join("desktop-state.json");
        let state = json!({
            "permission_mode": "acceptEdits",
            "project_defaults": {(folder.path): {"permissions": "plan"}},
            "threads": threads
        });
        fs::write(&path, state.to_string()).unwrap();
        let sent = Sent::default();
        let mut ui = launch(dir.path(), &path, Some(&project), &sent).unwrap();
        send(&mut ui, "first question");
        drop(ui);
        let sent = sent.borrow();
        let request = sent.first().unwrap();
        assert_eq!(
            request.permission_mode,
            PermissionMode::Plan,
            "the first project turn must use the saved project permissions"
        );
        let saved = read(&path);
        assert_eq!(saved["permission_mode"], "acceptEdits");
        let thread = saved["threads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|thread| thread["id"] == request.thread_id.as_str())
            .unwrap();
        assert_eq!(thread["project_permission_override"], true);
        assert_eq!(thread["permission_mode"], "plan");
    }
}

#[test]
fn a_project_launch_opens_that_folders_thread_and_shares_the_file() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let project = dir.path().join("project");
    fs::create_dir(&project).unwrap();
    let folder = Project::from_directory(&project).unwrap();
    let path = dir.path().join("desktop-state.json");
    let home = Project::from_directory(&bruhs_os::home_dir().unwrap()).unwrap();
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "active_thread_id": "general",
            "threads": [
                {"id": "general", "title": "General", "project_name": "", "project_path": home.path,
                 "model_id": "codex/fixture", "updated_at_ms": 30, "messages": []},
                {"id": "older", "title": "Older", "project_name": folder.name, "project_path": folder.path,
                 "model_id": "codex/fixture", "updated_at_ms": 10, "messages": []},
                {"id": "newer", "title": "Newer", "project_name": folder.name, "project_path": folder.path,
                 "model_id": "claude/fixture", "updated_at_ms": 20, "messages": []}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut ui = launch(dir.path(), &path, Some(&project), &Sent::default()).unwrap();
    assert_eq!(ui.model().current, "newer");
    assert_eq!(ui.model().threads["newer"].model.id, "claude/fixture");
    assert!(ui.model().threads.contains_key("general"));
    assert!(ui.input("draft", Input::Edit("from the project window".into())));
    drop(ui);
    let saved = read(&path);
    assert_eq!(
        saved["threads"][2]["peel"]["draft"],
        "from the project window"
    );
    assert_eq!(saved["threads"].as_array().unwrap().len(), 3);
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    let ui = launch(dir.path(), &path, Some(&other), &Sent::default()).unwrap();
    let id = ui.model().current.clone();
    assert!(!["general", "older", "newer"].contains(&id.as_str()));
    let thread = &ui.model().threads[&id];
    assert_eq!(
        thread.reply.project_path(),
        Project::from_directory(&other).unwrap().path
    );
}

#[test]
fn a_new_thread_on_another_runtime_keeps_its_model() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut current = String::new();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |sidebar| {
        current = sidebar.current.clone();
        sidebar.threads.get_mut(&current).unwrap().model = Selection::new("cursor/default".into());
    })
    .unwrap();
    assert!(ui.input("draft", Input::Edit("x".into())));
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["threads"][0]["model_id"], "cursor/default");
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().threads[&current].model.id, "cursor/default");
}

#[test]
#[ignore = "timing measurement; run with --ignored --nocapture"]
fn save_cost_on_a_one_megabyte_store() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let home = Project::from_directory(&bruhs_os::home_dir().unwrap()).unwrap();
    let words = "lorem ipsum dolor sit amet ".repeat(40);
    let threads: Vec<Value> = (0..80)
        .map(|i| {
            json!({
                "id": format!("thread-{i}"), "title": format!("Thread {i}"), "project_name": "",
                "project_path": home.path, "model_id": "codex/fixture", "updated_at_ms": i,
                "messages": (0..10).map(|j| json!({"role": if j % 2 == 0 {"user"} else {"assistant"},
                    "content": format!("{j} {words}"), "usage": {"input_tokens": j}})).collect::<Vec<_>>()
            })
        })
        .collect();
    let bytes =
        serde_json::to_vec(&json!({"active_thread_id": "thread-0", "threads": threads})).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let mut samples = Vec::new();
    for round in 0..10 {
        assert!(ui.input("draft", Input::Edit(format!("draft {round}"))));
        step(&mut ui);
        let mut jobs = ui.take_requests();
        let job = jobs.pop().unwrap();
        let start = std::time::Instant::now();
        let ready = job.run().unwrap();
        samples.push(start.elapsed());
        assert!(ui.complete(ready));
    }
    samples.sort();
    let doc = fs::read_to_string(&path).unwrap();
    let live = ui.model().live.as_ref().unwrap();
    let recovery = live.recovery.as_ref().unwrap();
    let next = view::View::of(&Workspace::capture(ui.model(), live, recovery)).unwrap();
    let start = std::time::Instant::now();
    if let Disk::Store(writer) = &*recovery.disk.lock().unwrap() {
        diff::apply(&doc, &writer.baseline, &next).unwrap();
    }
    let patching = start.elapsed();
    let start = std::time::Instant::now();
    state_file::install_with_backup(&path, doc.as_bytes(), false).unwrap();
    let installing = start.elapsed();
    let start = std::time::Instant::now();
    let _ = state_file::DiskVersion::of_bytes(doc.as_bytes());
    let hashing = start.elapsed();
    println!(
        "store {} bytes: median save {:?}, max {:?}; patch {patching:?}, install with backup {installing:?}, one version hash {hashing:?}",
        bytes.len(),
        samples[samples.len() / 2],
        samples.last().unwrap()
    );
}

const PEEL_WRITTEN: &[u8] =
    include_bytes!("../../../../../bruhs-desktop/tests/fixtures/peel-store-2026-12-19-placed.json");

fn settle_times(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (name, field) in map.iter_mut() {
                if name.ends_with("_ms") && field.as_i64().is_some_and(|ms| ms > 1_760_000_000_000)
                {
                    *field = json!(1_766_102_400_000_i64);
                } else {
                    settle_times(field);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(settle_times),
        _ => {}
    }
}

#[test]
fn the_peel_written_fixture_is_what_a_session_on_the_gpui_fixture_writes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    open_thread(&mut ui, "thread-a");
    send(&mut ui, "fixture question");
    assert!(ui.input("draft", Input::Edit("unsent 🍊".into())));
    drop(ui);
    let mut written = read(&path);
    settle_times(&mut written);
    let expected: Value = serde_json::from_slice(PEEL_WRITTEN).unwrap();
    assert_eq!(
        written,
        expected,
        "{}",
        serde_json::to_string_pretty(&written).unwrap()
    );
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().current, "thread-a");
    assert_eq!(draft(&ui), "unsent 🍊");
}

#[test]
fn a_threads_own_access_round_trips_through_gpuis_permission_keys() {
    use bruhs_models::agent::PermissionMode;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut state: Value = serde_json::from_slice(FIXTURE).unwrap();
    let project = state["threads"][1]["project_path"].as_str().unwrap();
    state["project_defaults"] = json!({project: {"permissions": "plan"}});
    state["threads"][1]["project_permission_override"] = json!(true);
    state["threads"][1]["permission_mode"] = json!("bypassPermissions");
    state["threads"][0]["project_permission_override"] = json!(true);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    let own = |ui: &Session<Sidebar>, id: &str| {
        ui.model().threads[id]
            .access_override
            .map(crate::model_picker::Access::mode)
    };
    assert_eq!(
        own(&ui, "thread-b"),
        Some(PermissionMode::BypassPermissions)
    );
    assert_eq!(own(&ui, "thread-a"), None);
    drop(ui);
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |sidebar| {
        sidebar.threads.get_mut("thread-b").unwrap().access_override = None;
    })
    .unwrap();
    open_thread(&mut ui, "thread-a");
    assert!(ui.input("draft", Input::Edit("save".into())));
    save(&mut ui);
    drop(ui);
    let after = read(&path);
    assert_eq!(after["threads"][1]["project_permission_override"], false);
    assert_eq!(after["threads"][1]["permission_mode"], "acceptEdits");
    assert_eq!(after["permission_mode"], "acceptEdits");
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(own(&ui, "thread-b"), None);
}

#[test]
fn a_rewound_prompt_without_a_start_time_drops_the_old_prompts_keys() {
    let message = |value: Value| -> Arc<crate::snapshot::StoredMessage> {
        Arc::new(serde_json::from_value(value).unwrap())
    };
    let view = |messages| view::View {
        threads: vec![view::Thread {
            id: "t".into(),
            fields: serde_json::Map::new(),
            messages,
            archived: None,
        }],
        ..view::View::default()
    };
    let doc = json!({"threads": [{"id": "t", "messages": [
        {"role": "user", "content": "", "started_at_ms": null, "checkpoint": "old-tree",
         "usage": {"input_tokens": 1, "output_tokens": 2}},
        {"role": "assistant", "content": "grown", "started_at_ms": 7, "checkpoint": "kept"}
    ]}]})
    .to_string();
    let before = view(vec![
        message(json!({"role": "user", "content": ""})),
        message(json!({"role": "assistant", "content": "grow", "started_at_ms": 7})),
    ]);
    let after = view(vec![
        message(json!({"role": "user", "content": "a different prompt"})),
        message(json!({"role": "assistant", "content": "grown", "started_at_ms": 7})),
    ]);
    let saved: Value = serde_json::from_str(&diff::apply(&doc, &before, &after).unwrap()).unwrap();
    let messages = &saved["threads"][0]["messages"];
    assert_eq!(messages[0]["content"], "a different prompt");
    assert!(messages[0].get("checkpoint").is_none(), "{messages}");
    assert!(messages[0].get("usage").is_none(), "{messages}");
    assert_eq!(messages[1]["checkpoint"], "kept");
}

#[test]
fn placement_keys_load_like_gpui_and_a_draft_choice_writes_only_its_own_key() {
    use crate::chat::placement::Event;
    use bruhs_models::logic::run_place::WorkspaceChoice;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let cleanup = json!({"thread_id": "gone", "path": "/trees/gone", "project": "/work/app",
        "branch": "bruhs/gone", "keep_when": "tracked-changes", "identity": "abc"});
    let original = json!({
        "active_thread_id": "fresh",
        "run_choice": "new_worktree",
        "previous_worktree": {"path": "/trees/app-1", "branch": "bruhs/one", "label": "app"},
        "project_defaults": {"/work/app": {"placement": "previous_worktree", "model": "codex/x",
            "cleanup_mode": "custom", "cleanup_deleted_worktrees": true}},
        "worktree_prefs": {"start_from_remote": true, "submodules": "top-level"},
        "branch_naming": {"mode": "custom", "prefix": "team", "instructions": "key first"},
        "cleanup_deleted_worktrees": false,
        "cleanup_keep_when": "any-local-files",
        "worktree_retention": {"merged": true, "unchanged": false, "inactive_days": 8, "settled_days": null},
        "pending_worktree_cleanups": [cleanup],
        "threads": [
            {"id": "placed", "title": "Placed", "project_name": "app", "project_path": "/trees/app-1",
             "project_settings_root": "/work/app", "worktree_path": "/trees/app-1",
             "run_locked": true, "branch": "bruhs/one", "model_id": "codex/fixture",
             "updated_at_ms": 10, "messages": []},
            {"id": "fresh", "title": "Fresh", "project_name": "app", "project_path": "/work/app",
             "model_id": "codex/fixture", "updated_at_ms": 20, "messages": []}
        ]
    });
    fs::write(&path, serde_json::to_vec_pretty(&original).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    {
        let model = ui.model();
        let placed = &model.threads["placed"];
        assert_eq!(placed.reply.project_path(), "/trees/app-1");
        assert_eq!(placed.reply.settings_path(), "/work/app");
        assert!(placed.reply.place().has_place());
        let places = &model.live.as_ref().unwrap().places;
        assert_eq!(places.run_choice, Some(WorkspaceChoice::NewWorktree));
        assert_eq!(places.previous.as_ref().unwrap().branch, "bruhs/one");
        assert_eq!(
            places.projects["/work/app"].placement,
            Some(WorkspaceChoice::PreviousWorktree)
        );
        let settings = &model.dock.code.worktrees;
        assert!(places.cleanup_rules(settings, "/work/app").0);
        assert_eq!(settings.naming.prefix, "team");
        assert!(settings.prefs.start_from_remote);
        assert_eq!(settings.retention.inactive_days, Some(8));
        assert_eq!(places.cleanup.pending, vec![cleanup]);
        let projects: Vec<_> = model.projects.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(
            projects,
            ["/work/app"],
            "the worktree thread joins its project"
        );
    }
    assert_eq!(ui.model().current, "fresh");
    drop(ui);
    let untouched = read(&path);
    assert_eq!(untouched, original, "opening writes nothing");
    let mut ui = window(dir.path(), &path).unwrap();
    ui.dispatch(crate::Action::Placement(Event::Choose(
        WorkspaceChoice::Checkout,
    )));
    drop(ui);
    let mut after = read(&path);
    assert_eq!(
        after["threads"][1]["draft_placement"],
        json!({"choice": "checkout"})
    );
    after["threads"][1]
        .as_object_mut()
        .unwrap()
        .remove("draft_placement");
    after.as_object_mut().unwrap().remove("peel");
    assert_eq!(after, untouched, "nothing else changed");
    for key in [
        "run_choice",
        "previous_worktree",
        "project_defaults",
        "worktree_prefs",
        "branch_naming",
        "cleanup_deleted_worktrees",
        "cleanup_keep_when",
        "worktree_retention",
        "pending_worktree_cleanups",
    ] {
        assert_eq!(after[key], original[key], "{key}");
    }
    for key in [
        "project_settings_root",
        "worktree_path",
        "run_locked",
        "branch",
    ] {
        assert_eq!(
            after["threads"][0][key], original["threads"][0][key],
            "{key}"
        );
    }
    let ui = window(dir.path(), &path).unwrap();
    let fresh = &ui.model().threads["fresh"];
    assert_eq!(
        fresh.reply.place().draft.as_ref().map(|d| d.choice),
        Some(WorkspaceChoice::Checkout)
    );
}

#[test]
fn worktree_settings_write_the_desktop_root_keys_and_reload() {
    use crate::chat::placement::settings::{edit, Days, Edit, Field};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let original = json!({
        "active_thread_id": "fresh",
        "branch_naming": {"mode": "static", "prefix": "team", "instructions": ""},
        "threads": [
            {"id": "fresh", "title": "Fresh", "project_name": "app", "project_path": "/work/app",
             "model_id": "codex/fixture", "updated_at_ms": 20, "messages": []}
        ]
    });
    fs::write(&path, serde_json::to_vec_pretty(&original).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().dock.code.worktrees.naming.prefix, "team");
    for change in [
        Edit::Remote,
        Edit::Deleted,
        Edit::Merged,
        Edit::Days(Days::Inactive),
        Edit::CommitDays(Days::Inactive, true),
        Edit::Reset(Field::Prefix),
    ] {
        ui.dispatch(edit(change));
    }
    drop(ui);
    let after = read(&path);
    assert_eq!(
        after["worktree_prefs"],
        json!({"start_from_remote": true, "submodules": "none"})
    );
    assert_eq!(after["cleanup_deleted_worktrees"], json!(true));
    assert_eq!(
        after["worktree_retention"],
        json!({"merged": true, "unchanged": false, "inactive_days": 8, "settled_days": null})
    );
    assert_eq!(after["branch_naming"]["prefix"], json!("bruhs"));
    assert_eq!(after["branch_naming"]["mode"], json!("static"));
    assert_eq!(after["threads"][0]["title"], json!("Fresh"));
    let ui = window(dir.path(), &path).unwrap();
    let settings = &ui.model().dock.code.worktrees;
    assert!(settings.prefs.start_from_remote && settings.cleanup_deleted);
    assert_eq!(settings.retention.inactive_days, Some(8));
    assert_eq!(settings.naming.prefix, "bruhs");
}

#[test]
fn a_project_default_peel_cannot_read_survives_an_edit_to_its_other_worktree_keys() {
    use crate::chat::placement::settings::{edit, Choice, Edit};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let original = json!({
        "active_thread_id": "fresh",
        "project_defaults": {"/work/app": {"cleanup_mode": "someday", "start_from_remote": true,
            "model": "codex/x"}},
        "threads": [
            {"id": "fresh", "title": "Fresh", "project_name": "app", "project_path": "/work/app",
             "model_id": "codex/fixture", "updated_at_ms": 20, "messages": []}
        ]
    });
    fs::write(&path, serde_json::to_vec_pretty(&original).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let project = &ui.model().live.as_ref().unwrap().places.projects["/work/app"];
    assert_eq!(project.start_from_remote, Some(true));
    assert_eq!(project.cleanup_mode, None);
    for change in [
        Edit::Choose(Choice::Scope),
        Edit::Pick(1),
        Edit::Choose(Choice::Naming),
        Edit::Pick(3),
    ] {
        ui.dispatch(edit(change));
    }
    drop(ui);
    let saved = read(&path)["project_defaults"]["/work/app"].clone();
    assert_eq!(saved["branch_mode"], json!("thread_id"));
    assert_eq!(saved["start_from_remote"], json!(true));
    assert_eq!(saved["cleanup_mode"], json!("someday"));
    assert_eq!(saved["model"], json!("codex/x"));
}

#[test]
fn the_desktop_role_book_reaches_turns_and_a_thread_role_saves_under_gpui_keys() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let home = Project::from_directory(&bruhs_os::home_dir().unwrap()).unwrap();
    let stamp = bruhs_models::roles::instructions_stamp(Some("Write plainly."));
    let book = json!({
        "roles": [{"id": "writer", "name": "Writer", "access": "plan",
                   "instructions": "Write plainly.", "effort": "turbo"}],
        "by_project": {"elsewhere": [{"role": "writer", "instructions": "Other."}]}
    });
    let defaults = json!({"/fixture/repo": {"permissions": "acceptEdits", "model": "keep"}});
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "active_thread_id": "gpui",
            "roles": book,
            "claude_autocompact": "150000",
            "project_defaults": defaults,
            "threads": [{
                "id": "gpui", "title": "Roles", "project_name": "",
                "project_path": home.path, "model_id": "codex/fixture",
                "session_id": "codex-session", "session_provider": "codex",
                "role": "writer", "instructions_stamp": stamp,
                "messages": []
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    let live = ui.model().live.as_ref().unwrap();
    assert_eq!(live.roles.autocompact.as_deref(), Some("150000"));
    assert_eq!(
        live.roles.project_access.get("/fixture/repo"),
        Some(&bruhs_models::agent::PermissionMode::AcceptEdits)
    );
    assert_eq!(live.roles.book.roles[0].effort, None);
    assert!(ui.node("role-chip").is_some());
    send(&mut ui, "next");
    {
        let sent = sent.borrow();
        let request = sent.last().unwrap();
        assert_eq!(request.instructions.as_deref(), Some("Write plainly."));
        assert_eq!(
            request.permission_mode,
            bruhs_models::agent::PermissionMode::Plan
        );
        assert_eq!(request.session.as_deref(), Some("codex-session"));
        assert!(!request.fresh_session);
        assert_eq!(request.autocompact, None);
    }
    send(&mut ui, "/role none");
    send(&mut ui, "after");
    assert!(sent.borrow().last().unwrap().fresh_session);
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["roles"], book);
    assert_eq!(saved["project_defaults"], defaults);
    assert_eq!(saved["claude_autocompact"], "150000");
    let thread = &saved["threads"][0];
    assert_eq!(thread["role"], Value::Null);
    assert_eq!(thread["instructions_stamp"], Value::Null);
    assert_eq!(thread["session_id"], "codex-session");
    let ui = launch(dir.path(), &path, None, &Sent::default()).unwrap();
    assert!(ui.node("role-chip").is_none());
}

#[test]
fn every_key_peel_writes_is_in_the_shared_store_contract() {
    use bruhs_models::logic::desktop_store::keys;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut ui = window(dir.path(), &path).unwrap();
    send(&mut ui, "write everything");
    step(&mut ui);
    assert!(ui.input("draft", Input::Edit("after".into())));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let outside = |object: &Value, allowed: &[&str]| -> Vec<String> {
        object
            .as_object()
            .unwrap()
            .keys()
            .filter(|key| !allowed.contains(&key.as_str()))
            .cloned()
            .collect()
    };
    assert_eq!(
        outside(&saved, keys::PEEL_ROOT_WRITES),
        Vec::<String>::new()
    );
    let thread = &saved["threads"][0];
    assert_eq!(
        outside(thread, keys::PEEL_THREAD_WRITES),
        Vec::<String>::new()
    );
    let messages = thread["messages"].as_array().unwrap();
    assert!(messages.len() >= 2, "{messages:?}");
    for message in messages {
        assert_eq!(
            outside(message, keys::PEEL_MESSAGE_WRITES),
            Vec::<String>::new()
        );
    }
}

#[test]
fn editing_a_live_shortcut_updates_the_shared_rules_and_survives_fallback_edits() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["keybinding_schema"] = json!(0);
    state["keybindings"] = json!([
        {"command":"thread.pin","key":"mod+r","context_id":"preserve"},
        {"command":"future.action","key":"mod+shift+9","when":"previewOpen","tag":"future"}
    ]);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.input("draft", Input::Edit("Unsent 🍊".into())));
    save(&mut ui);
    let before = read(&path);
    assert_eq!(before["keybindings"], state["keybindings"]);
    assert_eq!(before["keybinding_schema"], 0);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(ui.input("keyboard-key", Input::Edit("mod+alt+g".into())));
    assert!(ui.input("keyboard-when", Input::Edit("composerFocus".into())));
    assert!(ui.input("keyboard-save", Input::Activate));
    save(&mut ui);
    drop(ui);
    let mut saved = read(&path);
    assert_eq!(
        saved["keybindings"][0]["key"], "mod+alt+g",
        "fallback still has the old shortcut"
    );
    assert_eq!(saved["keybinding_schema"], 1);
    assert_eq!(saved["keybindings"][0]["when"], "composerFocus");
    assert_eq!(saved["keybindings"][0]["context_id"], "preserve");
    assert_eq!(saved["keybindings"][1], state["keybindings"][1]);
    let mut ui = window(dir.path(), &path).unwrap();
    let replacement = peel::Shortcut::character('g', false, true);
    assert_eq!(draft(&ui), "Unsent 🍊");
    assert!(!ui.shortcut(replacement, Some("filter")));
    assert!(ui.shortcut(replacement, Some("draft")));
    drop(ui);
    saved = read(&path);
    saved["keybindings"][0]["key"] = json!("mod+alt+j");
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(!ui.shortcut(replacement, Some("draft")));
    assert!(ui.shortcut(peel::Shortcut::character('j', false, true), Some("draft")));
}

#[test]
fn legacy_shortcuts_keep_other_desktop_commands_when_the_first_edit_unassigns_a_key() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["keybindings"] = json!([
        {"command":"thread.pin","key":"mod+shift+p"},
        {"command":"future.action","key":"mod+shift+9","tag":"keep"}
    ]);
    state["peel"] = json!({
        "shortcuts": [{"command":"thread.pin","key":"mod+r"}],
        "future": {"value":17}
    });
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let rules = ui.model().keybindings.saved().expect("legacy rules");
    assert_eq!(rules[0].key, "mod+r");
    assert!(
        rules.iter().any(|r| r.command == "future.action"),
        "legacy shortcuts hid a desktop command"
    );
    assert!(ui.input("draft", Input::Edit("before shortcut edit".into())));
    save(&mut ui);
    let before = read(&path);
    assert_eq!(before["peel"]["shortcuts"], state["peel"]["shortcuts"]);
    assert_eq!(before["keybindings"], state["keybindings"]);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(ui.input("keyboard-remove", Input::Activate));
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert!(saved["peel"].get("shortcuts").is_none());
    assert_eq!(saved["peel"]["future"], state["peel"]["future"]);
    assert_eq!(saved["keybindings"][0]["key"], "");
    assert_eq!(saved["keybindings"][1], state["keybindings"][1]);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(!ui.shortcut(peel::Shortcut::character('r', false, false), Some("draft")));
    assert!(!ui.shortcut(peel::Shortcut::character('p', true, false), Some("draft")));
}

#[test]
fn the_first_prompt_names_the_real_project_thread_and_survives_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let project = dir.path().join("Orchard");
    fs::create_dir(&project).unwrap();
    let folder = Project::from_directory(&project).unwrap();
    let path = dir.path().join("desktop-state.json");
    let state = json!({
        "title_instructions": "prefix: General",
        "title_instructions_by_project": {(folder.name): "prefix: Garden"},
        "text_generation_model": "local",
        "threads": []
    });
    fs::write(&path, state.to_string()).unwrap();
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, Some(&project), &sent).unwrap();
    let id = ui.model().current.clone();
    let title = |ui: &Session<Sidebar>| ui.model().threads[&id].title.clone();
    assert_eq!(title(&ui), "New thread");
    send(&mut ui, "Check   the orchard\nDetails stay in the chat");
    let expected = bruhs_models::logic::sidebar::apply_title_instructions(
        "Check the orchard",
        "prefix: Garden",
    );
    assert_eq!(
        title(&ui),
        expected,
        "the first project prompt did not replace the placeholder title"
    );
    send(&mut ui, "Do not overwrite the first title");
    save(&mut ui);
    drop(ui);
    let ui = launch(dir.path(), &path, Some(&project), &sent).unwrap();
    assert_eq!(title(&ui), expected);
    assert_eq!(sent.borrow().len(), 2);
    assert_eq!(read(&path)["threads"][0]["title"], expected);
}

#[test]
fn an_interrupted_title_reopens_with_its_retry_budget_without_resending_chat() {
    use crate::chat::{FirstTitleFailure, TitleHost, TitleRequest};

    struct Host;
    impl TitleHost for Host {
        fn regenerate(&self, _: &TitleRequest) -> Result<String, String> {
            panic!("unexpected manual request")
        }

        fn first_title(&self, request: &TitleRequest) -> Result<String, FirstTitleFailure> {
            assert_eq!(request.turns.len(), 1);
            assert_eq!(request.turns[0].text, "Repair the orchard");
            Err(FirstTitleFailure::Temporary)
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let sent = Sent::default();
    let open = || {
        launch_with(dir.path(), &path, None, &sent, |sidebar| {
            sidebar.titles.host = Some(Arc::new(Host))
        })
        .unwrap()
    };
    let run = |ui: &mut Session<Sidebar>, key: &str| {
        let job = ui
            .take_requests()
            .into_iter()
            .find(|r| r.key() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        assert!(ui.complete(job.run().unwrap()));
    };
    let mut ui = open();
    let id = ui.model().current.clone();
    send(&mut ui, "Repair the orchard");
    run(&mut ui, "regenerate-title");
    drop(ui);
    let mut saved = read(&path);
    assert_eq!(
        saved["title_requests"][&id]["failures"], 1,
        "the first title retry budget must survive a restart"
    );
    let pending = saved["title_requests"][&id].clone();
    saved["title_requests"][&id]["retry_at_ms"] = i64::MAX.into();
    saved["title_requests"]["other"] = json!({"unknown":true});
    fs::write(&path, saved.to_string()).unwrap();
    let mut ui = open();
    let mut observer = open();
    assert!(!observer
        .take_requests()
        .iter()
        .any(|r| matches!(r.key(), Some("retry-first-title" | "regenerate-title"))));
    drop(observer);
    let timer = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("retry-first-title"))
        .unwrap();
    assert!(timer.delay().unwrap() <= std::time::Duration::from_secs(4));
    assert!(ui.complete(timer.run().unwrap()));
    run(&mut ui, "regenerate-title");
    run(&mut ui, "retry-first-title");
    run(&mut ui, "regenerate-title");
    assert!(!ui.model().titles.pending(&id));
    drop(ui);
    let mut saved = read(&path);
    assert!(saved["title_requests"].get(&id).is_none());
    assert_eq!(saved["title_requests"]["other"]["unknown"], true);
    saved["title_requests"][&id] = pending;
    saved["threads"][0]["messages"][0]["content"] = "Edited before reopening".into();
    fs::write(&path, saved.to_string()).unwrap();
    let mut ui = open();
    assert!(!ui.model().titles.pending(&id));
    assert!(!ui
        .take_requests()
        .iter()
        .any(|r| matches!(r.key(), Some("retry-first-title" | "regenerate-title"))));
    assert_eq!(sent.borrow().len(), 1);
}

#[test]
fn composer_parity_normal_saves_do_not_insert_a_status_line() {
    let dir = bruhs_os::temp::tempdir().expect("workspace");
    let path = dir.path().join("desktop-state.json");
    let mut ui = window(dir.path(), &path).expect("writable chat");
    for _ in 0..2 {
        assert!(
            ui.node("notice").is_none(),
            "idle composer repeats the model and storage status"
        );
        assert!(ui.node("model").is_some());
        assert!(ui.input("draft", Input::Edit("question".into())));
        assert!(
            ui.node("notice").is_none(),
            "saving must not move the composer"
        );
        send(&mut ui, "hello");
        assert!(ui.node("reply").is_some());
    }
}

#[test]
fn footer_parity_context_follows_the_desktop_preference_after_the_first_message() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    for (hide, started, worktree, visible) in [
        (true, true, true, false),
        (false, true, true, true),
        (false, true, false, false),
        (true, false, false, true),
    ] {
        let mut thread = json!({
            "id":"chat","title":"Chat","project_name":"Orchard","project_path":dir.path(),
            "run_locked":started,"model_id":"codex/fixture","updated_at_ms":10,"messages":[]
        });
        if worktree {
            thread["worktree_path"] = json!(dir.path());
            thread["branch"] = json!("topic");
        }
        if started {
            thread["messages"] = json!([{"role":"user","content":"hello"}]);
        }
        let state = json!({
            "fonts": {"hide_context_after_start":hide},
            "active_thread_id":"chat",
            "threads": [thread]
        });
        fs::write(&path, state.to_string()).unwrap();
        let ui = window(dir.path(), &path).unwrap();
        assert_eq!(ui.node("composer-project").is_some(), visible,
            "ignored the saved context strip preference (hide={hide}, started={started}, worktree={worktree})");
        assert_eq!(ui.node("composer-branch").is_some(), visible && worktree);
        assert!(ui.node("project-crumb").is_some());
    }
}

#[test]
fn open_reviews_protect_the_correct_idle_threads_across_workspace_restore() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut threads = Vec::new();
    let mut observations = serde_json::Map::new();
    for (id, root, branch, state) in [
        ("active", "/work", "main", "open"),
        ("draft", "/work", "topic", "draft"),
        ("override", "/other", "topic", "open"),
        ("switched", "/work", "next", "open"),
        ("closed", "/work", "topic", "closed"),
    ] {
        threads.push(json!({"id": id, "title": id, "project_name": "app",
            "project_path": format!("/trees/{id}"), "project_settings_root": root,
            "branch": branch, "model_id": "codex/fixture", "updated_at_ms": 10, "messages": []}));
        observations.insert(
            id.into(),
            json!({"project":root,"branch":"topic",
            "number":42,"state":state,"handled":false}),
        );
    }
    let saved = json!({"active_thread_id":"active","threads":threads,
        "idle_settle_days": 2, "pull_preferences": {"keep":true},
        "project_defaults":{"/other":{"keep_pull":false,"idle_settle_days":3}},
        "known_thread_pulls":observations});
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    let app = ui.model();
    assert_eq!(
        app.facts("draft").idle_settle_after_ms,
        None,
        "an open draft review must protect its idle worktree chat"
    );
    assert!(!app.groups.settled.iter().any(|id| id == "draft"));
    for (id, days) in [("override", 3), ("switched", 2), ("closed", 2)] {
        assert_eq!(app.facts(id).idle_settle_after_ms, Some(days * 86_400_000));
        assert!(app.groups.settled.iter().any(|item| item == id));
    }
}

#[test]
fn a_sent_turn_returns_a_settled_or_snoozed_chat_to_active_without_losing_rank() {
    for settled in [true, false] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("desktop-state.json");
        let saved = json!({"active_thread_id":"previous","threads":[{
            "id":"previous","title":"Previous","project_name":"","project_path":"",
            "model_id":"codex/fixture","messages":[],"updated_at_ms":10,"active_rank":8,
            "settled":settled,"snoozed_until_ms":(!settled).then_some(4_000_000_000_000_i64)
        }]});
        fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
        let sent = Sent::default();
        let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
        assert!(!ui.model().groups.active.iter().any(|id| id == "previous"));
        send(&mut ui, "continue");
        assert_eq!(sent.borrow().len(), 1);
        let shelf = ui.model().threads["previous"].shelf;
        assert!(
            !shelf.settled && shelf.snoozed_until_ms.is_none(),
            "sending a turn must bring the chat back from its old shelf"
        );
        assert_eq!(shelf.active_rank, Some(8));
        assert!(ui.model().groups.active.iter().any(|id| id == "previous"));
        drop(ui);
        let again = window(dir.path(), &path).unwrap();
        assert!(again
            .model()
            .groups
            .active
            .iter()
            .any(|id| id == "previous"));
        assert_eq!(again.model().threads["previous"].shelf.active_rank, Some(8));
    }
}

#[test]
fn sidebar_folders_preserve_distinct_paths_and_reveal_matches_without_saving_search() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let saved = json!({
        "active_thread_id":"two", "idle_settle_days":0,
        "labs_sidebar":{"enabled":true,"two_lines":true,"collapsed":["/work/alpha"],"extra":42},
        "threads":[
          {"id":"one","title":"Alpha session","project_name":"Alpha","project_path":"/trees/one",
           "project_settings_root":"/work/alpha","branch":"topic","model_id":"codex/fixture","updated_at_ms":10,"messages":[]},
          {"id":"two","title":"Second alpha","project_name":"Alpha","project_path":"/other/alpha",
           "branch":"topic","model_id":"codex/fixture","updated_at_ms":20,"messages":[]}
        ],
        "known_thread_pulls":{"one":{"project":"/work/alpha","branch":"topic","number":42,"state":"draft","handled":false}}
    });
    fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let one = key(&ui, "one");
    let two = key(&ui, "two");
    let rows = &ui.model().rows;
    assert_eq!(
        rows.items().iter().filter(|r| r.is_disclosure()).count(),
        2,
        "each checkout needs its own folder disclosure even when names match"
    );
    assert!(rows.position(one).is_none());
    assert!(rows.position(two).is_some());
    let header = rows
        .items()
        .iter()
        .find(|r| r.disclosure == Some(false))
        .unwrap()
        .id;
    assert!(ui.input("filter", Input::Edit("Alpha session".into())));
    let rows = &ui.model().rows;
    assert_eq!(rows.items().len(), 2);
    assert_eq!(rows.items()[0].id, header);
    assert_eq!(rows.items()[0].disclosure, Some(true));
    assert_eq!(rows.items()[1].id, one);
    assert!(rows.items()[1].display_text(" ").contains("#42"));
    assert!(ui.input("threads", Input::Open(header)));
    assert!(ui.input("filter", Input::Edit(String::new())));
    assert!(ui.model().rows.position(one).is_none());
    assert_eq!(ui.model().current, "two");
    assert!(ui.input("threads", Input::Open(header)));
    assert!(ui.model().rows.position(one).is_some());
    save(&mut ui);
    drop(ui);
    let after = read(&path);
    assert_eq!(after["labs_sidebar"]["collapsed"], json!([]));
    assert_eq!(after["labs_sidebar"]["extra"], 42);
    let ui = window(dir.path(), &path).unwrap();
    assert!(ui.model().rows.position(one).is_some());
}

#[test]
fn thread_details_editor_round_trips_distinct_folder_and_file_preferences() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut value = read(&path);
    value["thread_folder_opener"] = json!("zed");
    value["editor_id"] = json!("cursor");
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().panel.folder_opener.as_deref(), Some("zed"));
    assert_eq!(ui.model().panel.editor_id.as_deref(), Some("cursor"));
    assert!(ui.input("draft", Input::Edit("preserve".into())));
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["thread_folder_opener"], "zed");
    assert_eq!(saved["editor_id"], "cursor");
}

#[test]
fn thread_import_palette_search_and_cancel_do_not_write_an_empty_workspace() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Import thread".into())));
    assert!(ui.dismiss_dialog());
    drop(ui);
    assert!(
        !path.exists(),
        "Canceling a palette search wrote the empty workspace"
    );
}
