use super::super::tests::launch::{init, launch, launch_as, quit, saved};
use super::{Owner, PersistedWorkspaceState, SaveStatus};
use crate::views::chat::Message;
use crate::views::workspace::{decode_desktop_state, desktop_state_backup_path, DiskVersion};
use bruhs_os::state_file::{OwnerLease, SaveError};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::path::Path;
use std::time::Duration;

const ROOT_BLOB: &str =
    r#"{"store_version":1, "shortcuts":[{"z":1,"a":2}],"big":18446744073709551616}"#;
const THREAD_BLOB: &str =
    r#"{ "draft" : "half a thought",  "chips":[] , "model":{"id":"codex/gpt-5"} }"#;
const MESSAGE_BLOB: &str = r#"{"local_only":true}"#;
const ARCHIVED_THREAD_BLOB: &str = r#"{"thread_access":"plan","desktop_history":false}"#;
const RECORD_BLOB: &str = r#"{"reserved":[1.50,2e3]}"#;

fn shared_file() -> String {
    format!(
        r#"{{
  "peel": {ROOT_BLOB},
  "active_thread_id": "thread-a",
  "threads": [
    {{
      "id": "thread-a",
      "title": "Shared thread",
      "project_name": "",
      "model_id": "claude-sonnet-4-6",
      "peel": {THREAD_BLOB},
      "messages": [
        {{"role": "user", "content": "From Peel", "peel": {MESSAGE_BLOB}}},
        {{"role": "assistant", "content": "Answer"}}
      ]
    }},
    {{
      "id": "thread-b",
      "title": "GPUI thread",
      "project_name": "",
      "model_id": "claude-sonnet-4-6",
      "peel": null,
      "messages": []
    }}
  ],
  "archived_threads": [
    {{
      "thread": {{
        "id": "thread-c",
        "title": "Archived",
        "project_name": "",
        "model_id": "claude-sonnet-4-6",
        "peel": {ARCHIVED_THREAD_BLOB},
        "messages": [{{"role": "user", "content": "Old", "peel": {MESSAGE_BLOB}}}]
      }},
      "draft": "kept",
      "peel": {RECORD_BLOB}
    }}
  ]
}}"#
    )
}

#[derive(Deserialize)]
struct Doc {
    peel: Option<Box<RawValue>>,
    threads: Vec<Thread>,
    #[serde(default)]
    archived_threads: Vec<Archived>,
}

#[derive(Deserialize)]
struct Thread {
    id: String,
    peel: Option<Box<RawValue>>,
    messages: Vec<Blobbed>,
}

#[derive(Deserialize)]
struct Blobbed {
    peel: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
struct Archived {
    thread: Thread,
    peel: Option<Box<RawValue>>,
}

fn text(blob: Option<&RawValue>) -> Option<&str> {
    blob.map(RawValue::get)
}

fn read_doc(path: &Path) -> Doc {
    serde_json::from_slice(&std::fs::read(path).expect("the saved workspace")).expect("a document")
}

fn thread<'a>(doc: &'a Doc, id: &str) -> &'a Thread {
    doc.threads
        .iter()
        .chain(doc.archived_threads.iter().map(|record| &record.thread))
        .find(|thread| thread.id == id)
        .unwrap_or_else(|| panic!("{id} is saved"))
}

fn message_blobs(thread: &Thread) -> Vec<Option<&str>> {
    thread
        .messages
        .iter()
        .map(|message| text(message.peel.as_deref()))
        .collect()
}

#[test]
fn a_save_writes_each_blob_as_it_was_read() {
    let state = decode_desktop_state(shared_file().as_bytes()).expect("the shared file loads");
    let written = serde_json::to_vec(&state).expect("encodes");
    let doc: Doc = serde_json::from_slice(&written).expect("a document");
    assert_eq!(text(doc.peel.as_deref()), Some(ROOT_BLOB));
    assert_eq!(
        text(thread(&doc, "thread-a").peel.as_deref()),
        Some(THREAD_BLOB)
    );
    assert_eq!(
        message_blobs(thread(&doc, "thread-a")),
        [Some(MESSAGE_BLOB), None]
    );
    assert_eq!(
        thread(&doc, "thread-b").peel.as_deref().map(RawValue::get),
        None
    );
    assert_eq!(
        text(doc.archived_threads[0].thread.peel.as_deref()),
        Some(ARCHIVED_THREAD_BLOB)
    );
    assert_eq!(
        text(doc.archived_threads[0].peel.as_deref()),
        Some(RECORD_BLOB)
    );
}

#[test]
fn a_file_without_blobs_saves_without_them() {
    let written =
        serde_json::to_string(&PersistedWorkspaceState::default()).expect("encodes a default");
    assert!(!written.contains("\"peel\""), "{written}");
    let state: PersistedWorkspaceState =
        serde_json::from_value(serde_json::json!({"peel": {"store_version": 1}, "threads": []}))
            .expect("a blob decodes from a value");
    assert_eq!(
        state.peel.as_deref().map(RawValue::get),
        Some(r#"{"store_version":1}"#)
    );
}

#[gpui::test]
async fn the_app_carries_every_blob_through_load_and_save(cx: &mut gpui::TestAppContext) {
    init(cx);
    let files = bruhs_os::temp::tempdir().expect("a temporary directory");
    let path = files.path().join("desktop-state.json");
    std::fs::write(&path, shared_file()).expect("writes the shared file");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |workspace, _window, cx| {
        let chat = workspace
            .threads
            .iter()
            .find(|thread| thread.id == "thread-a")
            .expect("the shared thread")
            .chat
            .clone();
        chat.update(cx, |chat, _| chat.messages.push(Message::user("From GPUI")));
        workspace.persist_and_notify(cx);
    });
    saved(&workspace, cx).await;
    let doc = read_doc(&path);
    assert_eq!(text(doc.peel.as_deref()), Some(ROOT_BLOB));
    assert_eq!(
        text(thread(&doc, "thread-a").peel.as_deref()),
        Some(THREAD_BLOB)
    );
    assert_eq!(
        message_blobs(thread(&doc, "thread-a")),
        [Some(MESSAGE_BLOB), None, None],
        "a message GPUI adds has no blob"
    );
    assert_eq!(text(thread(&doc, "thread-b").peel.as_deref()), None);
    assert_eq!(
        text(thread(&doc, "thread-c").peel.as_deref()),
        Some(ARCHIVED_THREAD_BLOB)
    );
    assert_eq!(
        message_blobs(thread(&doc, "thread-c")),
        [Some(MESSAGE_BLOB)]
    );
    assert_eq!(
        text(doc.archived_threads[0].peel.as_deref()),
        Some(RECORD_BLOB)
    );

    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.archive_thread("thread-a", cx)
    });
    saved(&workspace, cx).await;
    let doc = read_doc(&path);
    assert!(doc.threads.iter().all(|thread| thread.id != "thread-a"));
    let archived = &doc.archived_threads[0];
    assert_eq!(archived.thread.id, "thread-a");
    assert_eq!(text(archived.thread.peel.as_deref()), Some(THREAD_BLOB));
    assert_eq!(
        message_blobs(&archived.thread),
        [Some(MESSAGE_BLOB), None, None]
    );
    assert_eq!(
        text(archived.peel.as_deref()),
        None,
        "a new record has no blob"
    );
    assert_eq!(
        text(doc.archived_threads[1].peel.as_deref()),
        Some(RECORD_BLOB)
    );
    quit(&workspace, cx);

    let (restarted, cx) = launch(&mut relaunch, &path);
    restarted.update_in(cx, |workspace, _window, cx| {
        workspace.persist_and_notify(cx)
    });
    saved(&restarted, cx).await;
    let doc = read_doc(&path);
    assert_eq!(text(doc.peel.as_deref()), Some(ROOT_BLOB));
    assert_eq!(
        text(thread(&doc, "thread-a").peel.as_deref()),
        Some(THREAD_BLOB)
    );
    assert_eq!(
        text(thread(&doc, "thread-c").peel.as_deref()),
        Some(ARCHIVED_THREAD_BLOB)
    );
    assert_eq!(
        text(doc.archived_threads[1].peel.as_deref()),
        Some(RECORD_BLOB)
    );
}

#[gpui::test]
async fn a_window_another_owns_saves_nothing(cx: &mut gpui::TestAppContext) {
    init(cx);
    let files = bruhs_os::temp::tempdir().expect("a temporary directory");
    let path = files.path().join("desktop-state.json");
    std::fs::write(&path, shared_file()).expect("writes the shared file");
    let peel = OwnerLease::acquire(&path, "peel 4242").expect("Peel owns the workspace");
    let owner = Owner::claim(&path, Duration::ZERO, Duration::ZERO);
    assert!(matches!(owner, Owner::Busy), "{owner:?}");
    let before = std::fs::read(&path).expect("the shared file");
    let (workspace, cx) = launch_as(cx, &path, owner);
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.sidebar_visible = !workspace.sidebar_visible;
        workspace.persist_and_notify(cx);
    });
    cx.run_until_parked();
    assert_eq!(std::fs::read(&path).expect("the shared file"), before);
    assert!(!desktop_state_backup_path(&path).exists());
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.save_status, SaveStatus::ReadOnly);
        assert!(workspace
            .save_status
            .alert()
            .is_some_and(|alert| alert.starts_with("Another Bruhs window owns this workspace")));
    });
    assert!(cx.debug_bounds("desktop-save-status").is_some());
    drop(peel);
}

#[gpui::test]
async fn the_window_that_owns_the_workspace_keeps_others_out(cx: &mut gpui::TestAppContext) {
    init(cx);
    let files = bruhs_os::temp::tempdir().expect("a temporary directory");
    let path = files.path().join("desktop-state.json");
    std::fs::write(&path, shared_file()).expect("writes the shared file");
    let owner = Owner::claim(&path, Duration::ZERO, Duration::ZERO);
    assert!(matches!(owner, Owner::Held(_)), "{owner:?}");
    let (workspace, cx) = launch_as(cx, &path, owner);
    assert!(matches!(
        OwnerLease::acquire(&path, "peel 4242"),
        Err(SaveError::Busy)
    ));
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.sidebar_visible = !workspace.sidebar_visible;
        workspace.persist_and_notify(cx);
    });
    saved(&workspace, cx).await;
    assert_eq!(text(read_doc(&path).peel.as_deref()), Some(ROOT_BLOB));
    assert!(
        desktop_state_backup_path(&path).is_file(),
        "the write kept a backup"
    );
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert!(workspace.persistence.owner.get().is_some());
    });
}

#[test]
fn a_start_waits_for_a_quitting_owner() {
    let files = bruhs_os::temp::tempdir().expect("a temporary directory");
    let path = files.path().join("desktop-state.json");
    let quitting = OwnerLease::acquire(&path, "bruhs-desktop 1").expect("the old window");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(quitting);
    });
    let owner = Owner::claim(&path, Duration::from_secs(5), Duration::from_millis(10));
    release.join().expect("the old window quit");
    assert!(matches!(owner, Owner::Held(_)), "{owner:?}");
}

#[test]
fn only_a_busy_lease_makes_the_loaded_state_read_only() {
    let files = bruhs_os::temp::tempdir().expect("a temporary directory");
    let path = files.path().join("desktop-state.json");
    let version = DiskVersion::of_bytes(b"{}");
    let held = Owner::claim(&path, Duration::ZERO, Duration::ZERO);
    assert!(matches!(
        held.restrict((None, None, version.clone())).2,
        DiskVersion::Present(_)
    ));
    let busy = Owner::claim(&path, Duration::ZERO, Duration::ZERO);
    assert!(matches!(busy, Owner::Busy));
    assert_eq!(
        busy.restrict((None, None, version.clone())).2,
        DiskVersion::Untrusted
    );
    assert_eq!(
        Owner::Unavailable.restrict((None, None, version.clone())).2,
        version
    );
    drop(held);
}

#[test]
fn a_read_only_status_outlasts_saves_already_running() {
    let mut status = SaveStatus::ReadOnly;
    assert!(!status.begin());
    status.finish(Err(SaveError::Conflict));
    assert_eq!(status, SaveStatus::ReadOnly);
    status.finish(Ok(()));
    assert_eq!(status, SaveStatus::ReadOnly);
}

#[test]
fn a_first_save_never_replaces_a_file_another_writer_just_created() {
    use crate::views::workspace::persistence::write_desktop_state_bytes;
    let files = bruhs_os::temp::tempdir().expect("a temporary directory");
    let path = files.path().join("desktop-state.json");
    std::fs::write(&path, shared_file()).expect("Peel created the file");
    let error = write_desktop_state_bytes(&path, b"{}", true).expect_err("the file exists");
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(
        std::fs::read_to_string(&path).expect("the shared file"),
        shared_file()
    );
    assert!(!desktop_state_backup_path(&path).exists());
    write_desktop_state_bytes(&path, b"{}", false).expect("a replace keeps a backup");
    assert_eq!(std::fs::read(&path).expect("the new file"), b"{}");
    assert!(desktop_state_backup_path(&path).is_file());
}
