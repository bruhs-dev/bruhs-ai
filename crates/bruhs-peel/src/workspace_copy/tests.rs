use super::*;
use peel::{Input, Session, Shortcut};
use serde_json::{json, Value};

const ARCHIVE: &str =
    include_str!("../../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");

pub(super) fn finish(ui: &mut Session<Sidebar>) {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
}

#[test]
fn new_thread_copy_survives_shutdown_with_project_title_and_linked_child() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{"id":"a","title":"Original","project_name":"Alpha","project_path":"/alpha","messages":[],"unknown":12345678901234567890.123}],"current_model":"gpt-5.4","permission_mode":"plan","idle_settle_days":0}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
    assert!(ui.shortcut(Shortcut::character('n', false, false), Some("draft")));
    let parent = ui.model().current.clone();
    let key = ui.model().threads[&parent].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "rename")));
    assert!(ui.input("rename", Input::Edit("Review 🍊".into())));
    assert!(ui.input("rename", Input::Activate));
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    let child = ui.model().current.clone();
    assert_ne!(parent, child);
    drop(ui);
    let bytes = fs::read(&copy).unwrap();
    let reopened = snapshot::decode(&bytes, EpochMs::now()).unwrap();
    assert_eq!(
        reopened.threads.len(),
        3,
        "New chats disappeared after restart"
    );
    assert_eq!(reopened.threads[&parent].title, "Review 🍊");
    assert_eq!(
        reopened.threads[&child].parent.as_deref(),
        Some(parent.as_str())
    );
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["active_thread_id"], child);
    assert_eq!(data["thread_origins"][&child]["side_chat"], parent);
    for (index, id) in [(1, parent), (2, child)] {
        let saved = &data["threads"][index];
        assert_eq!(saved["id"], id);
        assert_eq!(saved["project_path"], "/alpha");
        assert_eq!(saved["project_name"], "Alpha");
        assert_eq!(saved["model_id"], "gpt-5.4");
        assert_eq!(saved["permission_mode"], "plan");
        assert_eq!(saved["messages"], json!([]));
    }
    assert!(String::from_utf8(bytes)
        .unwrap()
        .contains("12345678901234567890.123"));
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn new_thread_copy_project_change_detaches_the_previous_session_before_branching() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"idle_settle_days":0,
        "recent_projects":[{"name":"Chosen","path":"/chosen","custom":true}],
        "project_defaults":{"/chosen":{"permissions":"plan"}},
        "threads":[{"id":"t","title":"Original","project_name":"Old","project_path":"/old",
            "session_id":"stale","session_provider":"codex","instructions_stamp":"old stamp",
            "project_settings_root":"/repo","worktree_path":"/old","branch":"topic",
            "run_locked":true,"draft_placement":{"future":"unknown"},
            "prompt_queue":[{"opaque":12345678901234567890.123}],
            "messages":[{"role":"user","content":"Keep this decision"}]}]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
    assert!(ui.input("draft", Input::Edit("private draft".into())));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit("Chosen".into())));
    assert!(ui.input("project-filter", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads["t"].draft, "private draft");
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    drop(ui);
    let saved = fs::read_to_string(&copy).unwrap();
    let data: Value = serde_json::from_str(&saved).unwrap();
    let parent = &data["threads"][0];
    assert_eq!(
        parent["project_path"], "/chosen",
        "Project reverted on restart"
    );
    assert_eq!(parent["fresh_session"], true);
    assert_eq!(parent["run_locked"], false);
    for field in [
        "session_id",
        "session_provider",
        "instructions_stamp",
        "draft_placement",
        "project_settings_root",
    ] {
        assert!(parent[field].is_null(), "{field}");
    }
    for index in [0, 1] {
        let thread = &data["threads"][index];
        assert!(thread["worktree_path"].is_null());
        assert!(thread["branch"].is_null());
        assert_eq!(thread["project_name"], "Chosen");
        assert!(thread["import_context"]
            .as_str()
            .unwrap()
            .contains("Keep this decision"));
    }
    assert_eq!(data["threads"][1]["permission_mode"], "plan");
    assert_eq!(data["threads"][1]["project_permission_override"], true);
    assert!(saved.contains("12345678901234567890.123"));
    assert!(!saved.contains("private draft"));
    assert_eq!(data["recent_projects"][0]["custom"], true);
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn new_thread_copy_legacy_permission_uses_the_saved_active_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    fs::write(
        &source,
        r#"{"idle_settle_days":0,"active_thread_id":"b","threads":[
         {"id":"a","title":"First","project_name":"","messages":[],"permission_mode":"default"},
         {"id":"b","title":"Second","project_name":"","messages":[],"permission_mode":"plan"}
    ]}"#,
    )
    .unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 720.);
    assert!(ui.input("new", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(
        saved["threads"][2]["permission_mode"], "plan",
        "Lost saved plan mode"
    );
}

#[test]
fn new_thread_copy_retry_and_shutdown_respect_an_external_writer() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[],"archived_threads":[]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 720.);
    assert!(ui.input("new", Input::Activate));
    let foreign = r#"{"threads":[],"other_writer":true}"#;
    fs::write(&copy, foreign).unwrap();
    finish(&mut ui);
    assert!(ui.input("retry-copy", Input::Activate));
    finish(&mut ui);
    assert!(ui.model().workspace_copy.as_ref().unwrap().failed());
    drop(ui);
    assert_eq!(fs::read_to_string(copy).unwrap(), foreign);
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn new_thread_copy_delayed_completion_cannot_duplicate_or_resurrect_an_archive() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    fs::write(
        &source,
        r#"{"threads":[{"id":"a","title":"A","project_name":"","messages":[]}]}"#,
    )
    .unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 720.);
    assert!(ui.input("new", Input::Activate));
    let id = ui.model().current.clone();
    let key = ui.model().threads[&id].key;
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("draft", Input::Edit("Unsent 🍊".into())));
    assert!(ui.input("threads", Input::ContextMenu(key, "archive")));
    assert!(ui.input("new", Input::Activate));
    let current = ui.model().current.clone();
    assert!(ui.complete(late));
    finish(&mut ui);
    drop(ui);
    let bytes = fs::read(copy).unwrap();
    let reopened = snapshot::decode(&bytes, EpochMs::now()).unwrap();
    assert_eq!(reopened.threads.len(), 2);
    assert!(reopened.threads.contains_key(&current));
    assert_eq!(reopened.archive.threads[&id].draft, "Unsent 🍊");
    let state: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(state["active_thread_id"], current);
}

#[test]
fn new_thread_copy_child_finds_its_just_restored_parent_before_acknowledgement() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    fs::write(&source,r#"{"idle_settle_days":0,"threads":[{"id":"a","title":"Root","project_name":"Repo","project_path":"/repo","messages":[],"import_context":"Previous conversation","worktree_path":"/branch","branch":"revision"}]}"#).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-archived", Input::Activate));
    assert!(ui.input("archive-list", Input::ContextMenu(0, "restore")));
    assert!(ui.input("settings-close", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    if ui.node("detail-new-side-chat").is_none() {
        assert!(ui.input("details-toggle", Input::Activate));
    }
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    let child = ui.model().current.clone();
    assert!(ui.complete(late));
    finish(&mut ui);
    assert!(
        !ui.model().workspace_copy.as_ref().unwrap().failed(),
        "Restore and side chat must save together"
    );
    let data: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(data["archived_threads"], json!([]));
    assert_eq!(data["threads"].as_array().unwrap().len(), 2);
    let saved = &data["threads"][1];
    assert_eq!(saved["id"], child);
    assert_eq!(saved["branch"], "revision");
    assert_eq!(saved["worktree_path"], "/branch");
    assert_eq!(saved["import_context"], "Previous conversation");
    assert_eq!(data["thread_origins"][&child]["side_chat"], "a");
}

#[test]
fn archived_thread_restores_draft_and_history_after_restart() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let restored = dir.path().join("restored");
    let original = r#"{"idle_settle_days":0,"threads":[{"id":"a","title":"A","project_name":"Test","messages":[{"role":"assistant","content":"Original reply"}],"opaque":9999999999999999999999999}]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    assert_eq!(ui.model().order(), ["a"]);
    assert!(ui.input("draft", Input::Edit("Unsent thought 🍊".into())));
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    assert_ne!(ui.model().current, "a");
    assert!(!ui.input("threads", Input::Open(0)));
    finish(&mut ui);
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["threads"], json!([]));
    assert_eq!(saved["archived_threads"][0]["draft"], "Unsent thought 🍊");
    assert_eq!(saved["archived_threads"][0]["thread"]["id"], "a");
    let mut ui = Session::new(create_copy(&copy, &restored).unwrap(), 1280., 900.);
    let current = ui.model().current.clone();
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-archived", Input::Activate));
    assert!(ui.input("archive-list", Input::ContextMenu(0, "restore")));
    assert_eq!(ui.model().current, current);
    assert!(ui.input("settings-close", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(ui.model().threads["a"].draft, "Unsent thought 🍊");
    finish(&mut ui);
    let bytes = fs::read(&restored).unwrap();
    assert!(std::str::from_utf8(&bytes)
        .unwrap()
        .contains("9999999999999999999999999"));
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["archived_threads"], json!([]));
    assert_eq!(
        saved["threads"][0]["messages"][0]["content"],
        "Original reply"
    );
    assert_eq!(
        snapshot::decode(&bytes, EpochMs::now()).unwrap().threads["a"].draft,
        "Unsent thought 🍊"
    );
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}

#[test]
fn sidebar_delete_is_confirmed_and_removes_the_thread_and_its_links() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = json!({"idle_settle_days":0,"active_thread_id":"a","threads":[
        {"id":"a","title":"Keep","project_name":"","messages":[]},
        {"id":"b","title":"Gone","project_name":"","messages":[{"role":"user","content":"Hi"}]}
    ],"thread_origins":{"a":{"side_chat":"b"}}})
    .to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    let key = ui.model().threads["b"].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert_eq!(ui.take_focus(), Some("thread-delete-cancel"));
    assert!(ui
        .find(peel::Role::Label, "Delete \u{201c}Gone\u{201d}?")
        .is_some());
    assert!(ui.input("thread-delete-cancel", Input::Activate));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.model().order().len(), 2, "Cancel keeps the thread");
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.model().order(), ["a"]);
    assert!(!ui.input("threads", Input::Open(key)));
    finish(&mut ui);
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["threads"].as_array().unwrap().len(), 1);
    assert_eq!(saved["threads"][0]["id"], "a");
    assert_eq!(saved["archived_threads"], json!([]));
    assert_eq!(saved["thread_origins"], json!({}));
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}

#[test]
fn threads_linked_to_scheduled_tasks_offer_no_delete() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = json!({"idle_settle_days":0,"active_thread_id":"a","threads":[
        {"id":"a","title":"Free","project_name":"","messages":[]},
        {"id":"b","title":"Linked","project_name":"","messages":[{"role":"user","content":"Hi"}]}
    ],"desktop_task_links":{"b":{"task-1":"Daily standup"},"gone":{"task-2":"Old"}}})
    .to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    let linked = ui.model().threads["b"].key;
    let free = ui.model().threads["a"].key;
    let commands = |ui: &Session<Sidebar>, key| -> Vec<&'static str> {
        let peel::Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
            panic!("thread list");
        };
        rows.items()[rows.position(key).unwrap()]
            .commands
            .as_ref()
            .unwrap()
            .iter()
            .map(|c| c.key)
            .collect()
    };
    assert!(commands(&ui, free).contains(&"delete-thread"));
    assert!(!commands(&ui, linked).contains(&"delete-thread"));
    assert!(commands(&ui, linked).contains(&"archive"));
    assert!(!ui.input("threads", Input::ContextMenu(linked, "delete-thread")));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.model().order().len(), 2);
    assert!(ui.take_requests().is_empty());
    drop(ui);
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}

#[test]
fn archived_filter_delete_is_confirmed_and_never_overwrites_a_foreign_edit() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let rows:Vec<_>=(0..6).map(|i|json!({"thread":{"id":i.to_string(),"title":format!("Café {i}"),"project_name":"Peel","messages":[]},"future":[i],"draft":"private"})).collect();
    let saved=json!({"threads":[],"archived_threads":rows,"thread_origins":{"1":{"side_chat":"0"},"2":{"side_chat":"1"},"3":{"side_chat":"4"},"4":{"future_key":"1"},"5":{"handoff":"1"}},"hidden_inline_thread_details":["1","2"]}).to_string();
    fs::write(&source, &saved).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 650., 700.);
    assert!(!ui.input("threads", Input::ContextMenu(6, "archive")));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-show-search", Input::Activate));
    assert!(ui.input("settings-search", Input::Edit("restore".into())));
    assert!(ui.input("settings-search", Input::Activate));
    let snapshot = |ui: &Session<crate::Sidebar>| {
        let peel::Control::List { rows, .. } = &ui.node("archive-list").unwrap().control else {
            panic!("archive list");
        };
        rows.clone()
    };
    let all = snapshot(&ui);
    assert!(ui.input("archive-filter", Input::Edit("nothing".into())));
    assert!(ui.node("archive-no-match").is_some());
    assert!(ui.input("archive-filter", Input::Cancel));
    assert!(all.same_snapshot(&snapshot(&ui)));
    assert!(ui.input("archive-filter", Input::Edit("PEEL cafe 1".into())));
    assert_eq!(
        ui.node("archive-count").unwrap().control.name(),
        "1 of 6 archived threads"
    );
    assert!(!ui.input("archive-list", Input::ContextMenu(2, "delete")));
    assert!(ui.input("archive-list", Input::ContextMenu(1, "delete")));
    assert_eq!(ui.take_focus(), Some("archive-cancel"));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("archive-list").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("archive-list", Input::Open(1)));
    assert!(ui.input("archive-delete", Input::Activate));
    assert!(ui.input("archive-confirm", Input::Activate));
    assert!(ui.node("archive-filter").is_some());
    assert_eq!(ui.take_focus(), Some("archive-filter"));
    assert!(ui.input("archive-filter", Input::Cancel));
    let remaining = snapshot(&ui);
    assert_eq!(remaining.items().len(), 5);
    assert_eq!(remaining.position(1), None);
    assert_eq!(all.position(1), Some(1));
    fs::write(&copy, "changed externally").unwrap();
    finish(&mut ui);
    assert_eq!(fs::read_to_string(&copy).unwrap(), "changed externally");
    assert!(ui.input("settings-close", Input::Activate));
    fs::write(&copy, &saved).unwrap();
    assert!(ui.input("retry-copy", Input::Activate));
    finish(&mut ui);
    let saved_copy: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(
        saved_copy["thread_origins"],
        json!({"3":{"side_chat":"4"},"4":{"future_key":"1"}})
    );
    assert_eq!(saved_copy["hidden_inline_thread_details"], json!(["2"]));
    assert_eq!(saved_copy["archived_threads"].as_array().unwrap().len(), 5);
    assert_eq!(saved_copy["archived_threads"][1], rows[2]);
    assert_eq!(fs::read_to_string(source).unwrap(), saved);
}

#[test]
fn archived_batch_moves_survive_overlapping_saves_and_clear_the_active_reference() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let rows: Vec<_> = ["first", "second", "third"]
        .into_iter()
        .map(|id| json!({"id":id,"title":id,"project_name":"","messages":[]}))
        .collect();
    fs::write(
        &source,
        json!({"idle_settle_days":0,"threads":rows,"active_thread_id":"first"}).to_string(),
    )
    .unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    assert!(ui.input("threads", Input::ContextMenu(1, "pin")));
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    assert!(ui.input("threads", Input::ContextMenu(1, "archive")));
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
    finish(&mut ui);
    assert!(ui
        .model()
        .workspace_copy
        .as_ref()
        .unwrap()
        .pending
        .is_none());
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["threads"], json!([rows[2]]));
    assert_eq!(saved["archived_threads"][0]["thread"]["id"], "first");
    assert_eq!(saved["archived_threads"][1]["thread"]["id"], "second");
    assert_eq!(saved["archived_threads"][1]["thread"]["pinned"], true);
    assert!(
        saved["active_thread_id"].is_null(),
        "active selection still points into the archive"
    );
}

#[test]
fn archived_rejects_repeated_identity_and_handles_final_deletion() {
    let row = json!({"id":"a","title":"A","project_name":"","messages":[]});
    let record = json!({"thread":row});
    let decode =
        |json: Value| snapshot::decode(&serde_json::to_vec(&json).unwrap(), EpochMs::now());
    assert!(decode(json!({"threads":[row],"archived_threads":[record]})).is_err());
    assert!(decode(json!({"threads":[],"archived_threads":[record,record]})).is_err());
    let model = decode(json!({"threads":[],"archived_threads":[]})).unwrap();
    assert_eq!(model.order().len(), 1);
}

fn stash(ui: &mut Session<Sidebar>, name: &str) {
    assert!(ui.input("draft", Input::Edit(name.into())));
    assert!(ui.shortcut(Shortcut::character('s', false, false), Some("draft")));
}

#[test]
fn agenda_booking_a_failed_save_keeps_the_slot_and_retries_without_rebooking() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let mut prefs = bruhs_models::SchedulingPreferences::default();
    prefs.add_link(bruhs_models::SchedulingLink::new("Planning", 30), 123);
    let original=json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"scheduling_preferences":prefs}).to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("booking-links", Input::Open(0)));
    assert!(ui.input("booking-slot-1", Input::Activate));
    fs::write(&copy, "external edit").unwrap();
    let job = ui.take_requests().pop().unwrap();
    assert!(ui.complete(job.run().unwrap()));
    assert_eq!(
        ui.node("booking-status").unwrap().control.name(),
        bruhs_models::logic::booking::BOOKING_NOT_SAVED
    );
    assert!(!ui.input("booking-slot-1", Input::Activate));
    assert_eq!(fs::read_to_string(&copy).unwrap(), "external edit");
    fs::write(&copy, original).unwrap();
    assert!(ui.input("retry-copy", Input::Activate));
    let job = ui.take_requests().pop().unwrap();
    assert!(ui.complete(job.run().unwrap()));
    assert!(ui
        .node("booking-status")
        .unwrap()
        .control
        .name()
        .starts_with("Booked for "));
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["calendar_events"].as_array().unwrap().len(), 1);
}

#[test]
fn agenda_booking_creates_a_unique_link_and_saves_only_one_buffered_event() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let mut prefs = bruhs_models::SchedulingPreferences::default();
    let mut old = bruhs_models::SchedulingLink::new("Review", 30);
    old.enabled = false;
    prefs.add_link(old, 123);
    let mut original = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"scheduling_preferences":prefs});
    original["scheduling_preferences"]["links"][0]["future"] = json!(true);
    fs::write(&source, original.to_string()).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("booking-title", Input::Edit(" Review ".into())));
    for duration in ["14", "481", "30m"] {
        assert!(ui.input("booking-duration", Input::Edit(duration.into())));
        assert!(ui.input("booking-create", Input::Activate));
        assert!(ui.node("booking-error").is_some());
        assert!(ui.take_requests().is_empty());
    }
    assert!(ui.input("booking-duration", Input::Edit("45".into())));
    assert!(ui.input("booking-create", Input::Activate));
    assert!(ui.input("booking-links", Input::Open(1)));
    assert!(ui.node("booking-unavailable").is_some());
    assert!(ui.input("booking-back", Input::Activate));
    assert!(ui.input("booking-links", Input::Open(0)));
    assert!(ui.input("booking-name", Input::Edit(" Ana ".into())));
    ui.resize(600., 900.);
    assert!(
        ui.node("booking-slot-1").unwrap().bounds.y > ui.node("booking-slot-0").unwrap().bounds.y
    );
    ui.resize(640., 900.);
    assert_eq!(
        ui.node("booking-slot-1").unwrap().bounds.y,
        ui.node("booking-slot-0").unwrap().bounds.y
    );
    assert!(ui.input("booking-slot-0", Input::Activate));
    assert!(!ui.input("booking-slot-0", Input::Activate));
    assert_eq!(
        ui.node("booking-status").unwrap().control.name(),
        bruhs_models::logic::booking::BOOKING_SAVING
    );
    for _ in 0..3 {
        let jobs = ui.take_requests();
        if jobs.is_empty() {
            break;
        }
        for job in jobs {
            assert!(ui.complete(job.run().unwrap()));
        }
    }
    assert!(ui
        .node("booking-status")
        .unwrap()
        .control
        .name()
        .starts_with("Booked for "));
    assert!(ui.input("booking-back", Input::Activate));
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.input("booking-links", Input::Open(0)));
    assert!(ui.node("booking-status").is_none());
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    let links = &saved["scheduling_preferences"]["links"];
    assert_eq!(links.as_array().unwrap().len(), 2);
    assert_eq!(links[0]["slug"], "review-2");
    assert_eq!(links[1], original["scheduling_preferences"]["links"][0]);
    let events = saved["calendar_events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event["title"], "Review, Ana");
    assert_eq!(
        event["end_at_ms"].as_i64().unwrap() - event["start_at_ms"].as_i64().unwrap(),
        55 * 60_000
    );
    assert!(event["notes"].as_str().unwrap().contains("#/book/review-2"));
    assert_eq!(fs::read_to_string(source).unwrap(), original.to_string());
}

#[test]
fn agenda_planning_preserves_raw_preferences_and_clamps_the_working_day() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let mut prefs = json!(bruhs_models::SchedulingPreferences::default());
    prefs["future"] = json!(42);
    prefs["focus"]["future"] = json!(true);
    prefs["availability"][0]["future"] = json!("keep");
    prefs["availability"][0]["start_minute"] = json!(0);
    prefs["availability"][0]["end_minute"] = json!(30);
    let original = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "scheduling_preferences":prefs})
    .to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    for key in [
        "toggle-focus-protection",
        "availability-start-minus",
        "availability-start-plus",
        "availability-end-minus",
    ] {
        assert!(ui.input(key, Input::Activate), "{key}");
    }
    assert_eq!(
        ui.node("toggle-focus-protection").unwrap().control.name(),
        "Off"
    );
    assert!(ui
        .node("calendar-hours")
        .unwrap()
        .control
        .name()
        .contains("00:15 to 00:30"));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    let next = &saved["scheduling_preferences"];
    assert!(next["updated_at_ms"].as_i64().unwrap() > 0);
    prefs["updated_at_ms"] = next["updated_at_ms"].clone();
    prefs["availability"][0]["start_minute"] = json!(15);
    prefs["focus"]["enabled"] = json!(false);
    assert_eq!(next, &prefs);
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn agenda_find_time_respects_saved_hours_busy_intervals_and_copy_links() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let now = bruhs_models::EpochMs::now().as_millis();
    let day = bruhs_ui::calendar::now().date() + bruhs_ui::calendar::Span::days(3);
    let mut prefs = bruhs_models::SchedulingPreferences::default();
    let rule = &mut prefs.availability[0];
    rule.weekdays = vec![u8::try_from(day.weekday().num_days_from_sunday()).unwrap()];
    rule.start_minute = 7 * 60;
    rule.end_minute = 8 * 60;
    let first = bruhs_ui::calendar::instant_from_wall_clock(
        day.and_hms(7, 0, 0).unwrap(),
        bruhs_ui::calendar::local_offset_minutes_east,
    );
    let snapshot = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "scheduling_preferences":prefs,
        "work_items":[
            {"id":"done","title":"Skip","priority":"high","status":"done","updated_at":now},
            {"id":"review","title":"Review","priority":"high","status":"todo","updated_at":0,
                "planning":{"estimate_minutes":30,"future":{"preserve":true}}}
        ],
        "calendar_events":[{"id":"local","title":"Local","start_at":format!("{day}T07:00:00"),
            "end_at":format!("{day}T07:15:00"),"all_day":false}],
        "google_events":[{"id":"provider","title":"Busy","start_at_ms":first+900000,
            "end_at_ms":first+1800000,"all_day":false,"created_at":0,"updated_at":0,"source":"google"}]
    });
    fs::write(&source, snapshot.to_string()).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-find-0", Input::Activate));
    assert!(ui.node("calendar-rail-empty").is_some());
    assert!(!ui.input("calendar-find-0", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["calendar_events"].as_array().unwrap().len(), 2);
    let event = &saved["calendar_events"][0];
    assert_eq!(event["title"], "Focus: Review");
    assert_eq!(event["start_at_ms"], first + 1800000);
    assert_eq!(event["end_at_ms"], first + 3600000);
    assert_eq!(event["notes"], "Time block for task review");
    assert_eq!(event["color"], "blueberry");
    let task = &saved["work_items"][1];
    assert_eq!(
        task["planning"]["time_block_event_ids"],
        json!([event["id"]])
    );
    assert_eq!(task["planning"]["future"]["preserve"], true);
    assert_ne!(task["updated_at"], 0);
    assert_eq!(saved["work_items"][0], snapshot["work_items"][0]);
    assert_eq!(saved["google_events"], snapshot["google_events"]);
    assert_eq!(fs::read_to_string(source).unwrap(), snapshot.to_string());
}

#[test]
fn agenda_find_time_shows_no_slot_without_editing_the_file() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let mut prefs = bruhs_models::SchedulingPreferences::default();
    prefs.availability.clear();
    let snapshot = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "scheduling_preferences":prefs,
        "work_items":[{"id":"x","title":"Review","priority":"high","status":"todo","updated_at":0}]});
    fs::write(&source, snapshot.to_string()).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-find-0", Input::Activate));
    assert_eq!(
        ui.node("calendar-slot-error").unwrap().control.name(),
        "No open slot matches your availability in the next 30 days."
    );
    assert!(ui.node("calendar-find-0").is_some());
    drop(ui);
    assert_eq!(fs::read(copy).unwrap(), fs::read(source).unwrap());
}

#[test]
fn agenda_rail_and_task_filters_keep_identity_and_exclude_completed_or_scheduled_work() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let task = |id: &str, status: &str, due: &str, waiting: &str, blocks: &[&str]| {
        json!({
            "id":id,"title":id,"priority":"urgent","updated_at":"now","status":status,
            "due_date":due,"planning":{"waiting_on":waiting,"time_block_event_ids":blocks}
        })
    };
    let snapshot = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
    "work_items":[task("done","done","2000-01-01","yes",&[]),task("late","todo","2000-01-01","",&["existing"]),task("review","todo","2099-01-01","team",&[])]});
    fs::write(&source, snapshot.to_string()).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
    let rows = |ui: &Session<Sidebar>, key: &str| {
        let peel::Control::List { rows, .. } = &ui.node(key).unwrap().control else {
            panic!()
        };
        rows.items().iter().map(|r| r.id).collect::<Vec<_>>()
    };
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert_eq!(ui.node("calendar-task-0").unwrap().control.name(), "review");
    assert!(ui.node("calendar-task-1").is_none());
    assert!(ui.input("calendar-task-0", Input::Activate));
    assert!(ui.node("task-body").is_some());
    assert!(ui.input("task-overdue", Input::Activate));
    assert_eq!(rows(&ui, "task-list"), [1]);
    assert_eq!(ui.node("task-list").unwrap().selected, None);
    assert!(ui.node("task-reveal").is_some());
    assert!(ui.input("task-waiting", Input::Activate));
    assert_eq!(ui.node("task-list").unwrap().selected, Some(2));
    assert!(ui.node("task-reveal").is_none());
    assert_eq!(rows(&ui, "task-list"), [2]);
    assert!(ui.input("task-list", Input::Check(2, true)));
    assert!(ui.node("task-empty").is_some());
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.node("calendar-rail-empty").is_some());
    drop(ui);
    let data: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(data["work_items"][2]["status"], "done");
    assert_eq!(data["work_items"][1], snapshot["work_items"][1]);
}

#[test]
fn agenda_copy_keeps_links_precise_raw_values_and_read_only_invitations() {
    use bruhs_ui::calendar as cal;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let today = cal::now().date();
    let start =
        cal::instant_from_wall_clock(cal::at_hour(today, 10), cal::local_offset_minutes_east)
            + 12345;
    let end = start + 3_600_000;
    let invite = json!({"id":"external","title":"Invitation","start_at_ms":start,"end_at_ms":end,
        "all_day":false,"created_at":1,"updated_at":1,"google_event_id":"g"});
    let data = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "calendar_events":[{"id":"local","title":"Before","start_at":"ignored","end_at":"ignored","start_at_ms":start,"end_at_ms":end,"all_day":false,"future":"raw"}],
        "google_events":[invite,invite],
        "work_items":[{"id":"t","title":"Due","priority":"urgent","updated_at":"now","status":"todo","due_date":today.to_string()}],
        "meeting_notes":[{"id":"n","title":"Linked","body":"one","created_at":1,"updated_at":2,"recording_id":"keep"}]
    });
    let original = data
        .to_string()
        .replace("\"raw\"", "12345678901234567890.123");
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    #[cfg(target_os = "macos")]
    assert!(ui.input("calendar-grid-events", Input::Activate));
    let peel::Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
        panic!()
    };
    let rows = rows.clone();
    let id = |title: &str| rows.items().iter().find(|r| &*r.label == title).unwrap().id;
    assert_eq!(rows.items().len(), 3);
    assert!(ui.input("agenda-list", Input::Open(id("Invitation"))));
    assert!(ui.node("agenda-details").is_some());
    assert!(ui.node("agenda-save").is_none());
    assert!(ui.node("agenda-delete").is_none());
    assert!(ui.input("agenda-cancel", Input::Activate));
    #[cfg(target_os = "macos")]
    assert!(ui.input("calendar-grid-events", Input::Activate));
    assert!(ui.input("agenda-list", Input::Open(id("Before"))));
    assert!(ui.input("agenda-title", Input::Edit("After".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    #[cfg(target_os = "macos")]
    assert!(ui.input("calendar-grid-events", Input::Activate));
    assert!(!ui.input("agenda-list", Input::Open(id("Before"))));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.node("task-body").is_some());
    assert!(ui.input("task-done", Input::Activate));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("agenda-search", Input::Edit("one".into())));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.input("agenda-body", Input::Edit("two 🍊".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    let (timers, mut writes): (Vec<_>, Vec<_>) = ui
        .take_requests()
        .into_iter()
        .partition(|r| r.key() == Some("task-midnight") && r.delay().is_some());
    assert_eq!(timers.len(), usize::from(cfg!(target_os = "macos")));
    assert_eq!(writes.len(), 1);
    assert!(ui.complete(writes.pop().unwrap().run().unwrap()));
    finish(&mut ui);
    drop(ui);
    let raw = fs::read_to_string(copy).unwrap();
    assert!(raw.contains("12345678901234567890.123"));
    let actual: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(actual["work_items"][0]["status"], "done");
    assert_eq!(actual["calendar_events"][0]["title"], "After");
    assert_eq!(actual["calendar_events"][0]["start_at_ms"], start);
    assert_eq!(actual["calendar_events"][0]["end_at_ms"], end);
    assert_eq!(actual["meeting_notes"][0]["body"], "two 🍊");
    assert_eq!(actual["meeting_notes"][0]["recording_id"], "keep");
    assert_eq!(actual["google_events"], data["google_events"]);
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn dock_copy_preserves_unknown_task_fields_and_coalesces_recurrence() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
    "work_items":[{"id":"task","title":"Review","priority":"urgent","updated_at":"now","status":"todo",
    "due_date":"2026-12-18","planning":{"recurrence":"weekdays","time_block_event_ids":["keep"]},
    "future":12345678901234567890.123}]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
    assert!(ui.input("usage", Input::Activate));
    assert!(ui.node("usage-offline").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("usage-close", Input::Activate));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    #[cfg(target_os = "macos")]
    {
        let timers = ui.take_requests();
        assert_eq!(timers.len(), 1);
        assert_eq!(timers[0].key(), Some("task-midnight"));
        assert!(timers[0].delay().is_some());
    }
    assert!(ui.input("task-list", Input::Check(0, true)));
    assert!(ui.input("task-hide", Input::Activate));
    assert!(ui.input("task-list", Input::Open(1)));
    assert!(ui.input("task-progress", Input::Activate));
    assert!(ui.input("task-search", Input::Edit("not there".into())));
    assert!(ui.node("task-empty").is_some());
    assert!(ui.node("task-body").is_some());
    assert!(ui.node("task-reveal").is_some());
    assert!(ui.input("task-detail-close", Input::Activate));
    assert!(ui.node("task-body").is_none());
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    let bytes = fs::read_to_string(&copy).unwrap();
    assert!(bytes.contains("12345678901234567890.123"));
    let json: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    let items = json["work_items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["status"], "done");
    assert_eq!(items[0]["planning"]["time_block_event_ids"][0], "keep");
    assert_ne!(items[0]["id"], items[1]["id"]);
    assert_eq!(items[1]["due_date"], "2026-12-21");
    assert_eq!(items[1]["status"], "in_progress");
    assert_eq!(
        items[1]["planning"]["time_block_event_ids"],
        serde_json::json!([])
    );
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}

#[test]
fn inline_details_edit_new_and_old_threads_and_keep_unrecognized_copy_data() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"idle_settle_days":0,"hidden_inline_thread_details":["a","unknown"],"threads":[
        {"id":"a","title":"A","project_name":"","messages":[]},
        {"id":"b","title":"B","project_name":"","messages":[]}
    ],"extra":12345678901234567890.123}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
    assert!(ui.node("detail-environment").is_none());
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.node("detail-environment").is_some());
    assert!(ui.input("threads", Input::Open(1)));
    assert!(ui.input("details-toggle", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.input("new", Input::Activate));
    let id = ui.model().current.clone();
    assert!(ui.input("details-toggle", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    drop(ui);
    assert_eq!(fs::read_to_string(source).unwrap(), original);
    let saved = fs::read_to_string(copy).unwrap();
    assert!(saved.contains("12345678901234567890.123"));
    let saved: Value = serde_json::from_str(&saved).unwrap();
    let hidden = saved["hidden_inline_thread_details"].as_array().unwrap();
    assert_eq!(hidden.len(), 3);
    for expected in ["b", "unknown", id.as_str()] {
        assert!(hidden.iter().any(|v| v == expected));
    }
    assert_eq!(saved["threads"].as_array().unwrap().len(), 3);
    assert_eq!(saved["threads"][2]["id"], id);
}

#[test]
fn sidebar_shelf_wake_and_settle_restore_saved_ranks_and_timestamps() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"sidebar_snoozed_open":true,"threads":[{
        "id":"old","title":"Old","project_name":"","messages":[],"pinned":true,
        "snoozed_until_ms":4100000000000,"pin_rank":3,"active_rank":7,
        "settled":false,"idle_settle_resumed_at":1,"updated_at_ms":2,
        "extra":{"precision":12345678901234567890.123}
    }]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    assert!(ui.input("threads", Input::ContextMenu(0, "settle")));
    assert!(ui.model().groups.snoozed.is_empty());
    let save = ui
        .take_requests()
        .into_iter()
        .find(|r| r.delay().is_none())
        .unwrap();
    assert!(ui.complete(save.run().unwrap()));
    assert!(ui.input("undo-shelf", Input::Activate));
    let requests = ui.take_requests();
    assert_eq!(requests.len(), 2, "copy write and restored snooze timer");
    let save = requests.into_iter().find(|r| r.delay().is_none()).unwrap();
    assert!(ui.complete(save.run().unwrap()));
    let data: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    let restored = &data["threads"][0];
    assert_eq!(restored["pin_rank"], 3);
    assert_eq!(restored["active_rank"], 7);
    assert_eq!(restored["idle_settle_resumed_at"], 1);
    assert_eq!(restored["snoozed_until_ms"], 4100000000000_i64);
    assert!(restored["settled_at_ms"].is_null());
    assert!(ui.input("threads", Input::ContextMenu(0, "wake")));
    assert!(!ui.input("threads", Input::ContextMenu(0, "wake")));
    drop(ui);
    let saved = fs::read_to_string(&copy).unwrap();
    assert!(saved.contains("12345678901234567890.123"));
    let reopened = snapshot::decode(saved.as_bytes(), EpochMs::now()).unwrap();
    assert_eq!(reopened.groups.pinned, ["old"]);
    let row = &reopened.threads["old"].shelf;
    assert_eq!(row.pin_rank, Some(3));
    assert_eq!(row.active_rank, None);
    assert_eq!(
        row.idle_settle_resumed_at,
        Some(EpochMs::saturating_from_i64(2))
    );
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn sidebar_pin_undo_preserves_rank_and_does_not_wake_an_idle_pin() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{
        "id":"a","title":"Old","project_name":"","messages":[],"pinned":true,
        "pin_rank":3,"settled":true,"settled_at_ms":2,"updated_at_ms":1
    }]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    assert!(ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
    let save = ui
        .take_requests()
        .into_iter()
        .find(|request| request.delay().is_none())
        .unwrap();
    assert!(ui.complete(save.run().unwrap()));
    assert!(ui.input("undo-shelf", Input::Activate));
    assert_eq!(ui.model().groups.settled, ["a"]);
    drop(ui);
    assert_eq!(fs::read_to_string(copy).unwrap(), original);
}

#[test]
fn keyboard_removals_keep_metadata_with_the_surviving_rule() {
    for first_written in [false, true] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{
            "keybinding_schema":1, "keybindings":[
                {"command":"thread.pin","key":"mod+r","token":"A"},
                {"command":"thread.pin","key":"mod+g","token":"B"},
                {"command":"thread.pin","key":"mod+l","token":"C"},
                {"command":"future.raw","key":"mod+alt+3","data":"future"}],
            "threads":[{"id":"active","title":"Active","project_name":"","messages":[]}]
        }"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-keyboard", Input::Activate));
        assert!(ui.input("keyboard-list", Input::Open(0)));
        assert!(ui.input("keyboard-remove", Input::Activate));
        let first = ui.take_requests().pop().unwrap();
        let late = first_written.then(|| first.run().unwrap());
        assert!(ui.input("keyboard-list", Input::Open(0)));
        assert!(ui.input("keyboard-remove", Input::Activate));
        assert!(ui.take_requests().is_empty());
        if let Some(done) = late {
            assert!(ui.complete(done));
            finish(&mut ui);
        }
        drop(ui);
        let state: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(state["keybindings"][0]["token"], "C");
        assert_eq!(state["keybindings"][0]["key"], "mod+l");
        assert_eq!(state["keybindings"][1]["data"], "future");
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
    }
}

#[test]
fn keyboard_edits_survive_restart_without_rewriting_the_source() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{
        "keybindings":[{"command":"thread.pin","key":"mod+r","context_id":"preserve"},
            {"command":"future.action","key":"mod+shift+9","when":"previewOpen","future_data":23456789012345678901.23}],
        "threads":[{"id":"active","title":"Active","project_name":"","messages":[]}],
        "opaque":12345678901234567890.123
    }"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    let pin = Shortcut::character('r', false, false);
    let replacement = Shortcut::character('g', false, true);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(ui.input("keyboard-record", Input::Activate));
    assert!(ui.shortcut(replacement, Some("keyboard-record")));
    assert!(ui.input("keyboard-when", Input::Edit("composerFocus".into())));
    assert!(ui.input("keyboard-save", Input::Activate));
    assert!(ui.input("settings-close", Input::Activate));
    assert!(!ui.shortcut(pin, Some("draft")));
    assert!(!ui.shortcut(replacement, Some("filter")));
    assert!(ui.shortcut(replacement, Some("draft")));
    finish(&mut ui);
    let saved = fs::read_to_string(&copy).unwrap();
    assert!(saved.contains("12345678901234567890.123"));
    let state: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(state["keybinding_schema"], 1);
    assert!(saved.contains("23456789012345678901.23"));
    assert_eq!(state["keybindings"][0]["context_id"], "preserve");
    assert_eq!(state["keybindings"][1]["command"], "future.action");
    assert_eq!(state["keybindings"][0]["when"], "composerFocus");
    let mut reopened = Session::new(snapshot::open_snapshot(&copy).unwrap(), 1280., 680.);
    assert!(!reopened.shortcut(pin, Some("draft")));
    assert!(reopened.shortcut(replacement, Some("draft")));
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}

#[test]
fn sidebar_pin_copy_coalesces_restoration_and_preserves_unedited_fields() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{
        "keybinding_schema":1, "keybindings":[{"command":"thread.pin","key":"mod+r"}],
        "sidebar_working_section":false,
        "threads":[
            {"id":"old","title":"Old","project_name":"","messages":[],"updated_at_ms":1,"active_rank":7,
             "model_options":{ "future": 12345678901234567890.123 }},
            {"id":"ranked","title":"Ranked","project_name":"","messages":[],"pinned":true,"pin_rank":2,"updated_at_ms":2,"idle_settle_resumed_at":2},
            {"id":"later","title":"Later","project_name":"","messages":[],"snoozed_until_ms":4100000000000,"active_rank":4,"updated_at_ms":3,"idle_settle_resumed_at":3}
        ]
    }"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    let pin = Shortcut::character('r', false, false);
    assert_eq!(ui.model().order(), ["ranked"]);
    assert!(!ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(ui.model().order(), ["old", "ranked"]);
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(ui.model().order(), ["ranked", "old"]);
    assert!(ui.input("threads", Input::Open(crate::folds::SNOOZED)));
    assert!(ui.input("threads", Input::Open(2)));
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(ui.model().order(), ["later", "ranked", "old"]);
    let requests = ui.take_requests();
    assert_eq!(requests.len(), 2);
    for request in requests {
        assert!(ui.complete(request.run().unwrap()));
    }
    finish(&mut ui);
    assert!(ui.input("new", Input::Activate));
    let id = ui.model().current.clone();
    assert!(ui.shortcut(pin, Some("draft")));
    finish(&mut ui);
    finish(&mut ui);
    drop(ui);
    let saved = fs::read_to_string(copy).unwrap();
    assert!(saved.contains(r#"{ "future": 12345678901234567890.123 }"#));
    let reopened = snapshot::decode(saved.as_bytes(), EpochMs::now()).unwrap();
    let mut order = reopened.order();
    assert!(reopened.threads[&id].shelf.pinned);
    order.retain(|thread| *thread != id);
    assert_eq!(order, ["later", "ranked", "old"]);
    let data: Value = serde_json::from_str(&saved).unwrap();
    let threads = &data["threads"];
    assert_eq!(threads.as_array().unwrap().len(), 4);
    assert_eq!(threads[3]["id"], id);
    assert_eq!(threads[0]["idle_settle_resumed_at"], 1);
    assert!(threads[0]["active_rank"].is_null());
    assert_eq!(threads[1]["pin_rank"], 2);
    assert_eq!(threads[2]["active_rank"], 4);
    assert!(threads[2]["snoozed_until_ms"].is_null());
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn sidebar_model_effort_update_preserves_unknown_options_and_saves_new_threads() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{"id":"a","model_id":"gpt-5.5","model_options":{"future":{"factor":12345678901234567890.123},"effort":"medium"},"title":"One","project_name":"","messages":[]}]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    assert_eq!(ui.node("effort").unwrap().control.name(), "Medium");
    assert!(ui.input("effort", Input::Activate));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("model", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("5.4".into())));
    assert!(ui.input("model-query", Input::Activate));
    drop(ui);
    let saved = fs::read_to_string(copy).unwrap();
    assert!(saved.contains("12345678901234567890.123"));
    let parsed: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(parsed["threads"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["threads"][1]["model_id"], "gpt-5.4");
    assert_eq!(parsed["threads"][0]["model_options"]["effort"], "high");
    assert_eq!(parsed["threads"][0]["model_id"], "gpt-5.5");
}

#[test]
fn sidebar_model_copy_preserves_the_source_and_other_thread_settings() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"current_model":"gpt-5.5","threads":[
        {"id":"a","model_id":"gpt-5.5","model_options":{"effort":"high"},"title":"One","project_name":"","messages":[],"future":12345678901234567890.123},
        {"id":"b","model_id":"claude-sonnet-4-6","title":"Two","project_name":"","messages":[]} ]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    assert_eq!(ui.node("effort").unwrap().control.name(), "High");
    assert!(ui.input("model", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("5.4".into())));
    assert!(ui.input("model-query", Input::Activate));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.input("favorite-model", Input::Activate));
    assert!(ui.dismiss_dialog());
    drop(ui);
    assert_eq!(fs::read_to_string(source).unwrap(), original);
    let saved = fs::read_to_string(&copy).unwrap();
    assert!(saved.contains("12345678901234567890.123"));
    let parsed: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(parsed["threads"][0]["model_id"], "gpt-5.4");
    assert_eq!(parsed["threads"][0]["model_options"]["effort"], "medium");
    assert_eq!(parsed["threads"][1]["model_id"], "claude-sonnet-4-6");
    assert_eq!(parsed["current_model"], "gpt-5.5");
    assert_eq!(parsed["favorite_models"], json!(["codex/gpt-5.4"]));
    let reopened = Session::new(snapshot::open_snapshot(&copy).unwrap(), 1280., 680.);
    assert_eq!(reopened.node("effort").unwrap().control.name(), "Medium");
}

#[test]
fn sidebar_saved_prompts_copy_coalesces_and_preserves_unmodeled_data() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let opaque = r#""future":12345678901234567890123456789.001"#;
    let original = ARCHIVE.replacen('{', &format!("{{{opaque},"), 1);
    fs::write(&source, &original).unwrap();
    assert!(create_copy(&source, &source).is_err());
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1100., 640.);
    assert!(create_copy(&source, &copy).is_err());
    assert_eq!(fs::read_to_string(&copy).unwrap(), original);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o077, 0);
    }
    stash(&mut ui, "first");
    stash(&mut ui, "second");
    stash(&mut ui, "third");
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    let data = fs::read_to_string(&copy).unwrap();
    assert!(data.contains(opaque));
    let mut saved: Value = serde_json::from_str(&data).unwrap();
    let entries = saved
        .as_object_mut()
        .unwrap()
        .remove("saved_prompts")
        .unwrap();
    assert_eq!(entries[0]["text"], "third");
    assert_eq!(entries[1]["text"], "second");
    assert_eq!(entries[2]["text"], "first");
    assert_eq!(saved, serde_json::from_str::<Value>(&original).unwrap());
    assert!(ui.input("stash", Input::Activate));
    assert!(ui.input("delete-prompt", Input::Activate));
    assert!(ui.input("saved-prompts", Input::Open(1)));
    drop(ui);
    let next = snapshot::decode(&fs::read(&copy).unwrap(), EpochMs::now()).unwrap();
    let items = next.prompts.snapshot();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].text, "third");
    assert_eq!(items[1].text, "first");
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn sidebar_saved_prompts_and_navigation_round_trip_together() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let bytes = br#"{
        "sidebar_project_filter":["linked:old:/other"],
        "sidebar_settled_open":null,
        "opaque":12345678901234567890.001,
        "threads":[
            {"id":"a","title":"A","project_name":"Alpha","project_path":"/alpha","messages":[]},
            {"id":"b","title":"B","project_name":"Beta","project_path":"/beta","settled":true,"messages":[]}
        ]
    }"#;
    fs::write(&source, bytes).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1100., 640.);
    assert!(ui.input("threads", Input::Open(crate::folds::SETTLED)));
    stash(&mut ui, "keep this");
    assert!(ui.input("scope", Input::Activate));
    assert!(ui.input("scope-query", Input::Edit("Beta".into())));
    assert!(ui.input("scope-query", Input::Activate));
    assert_eq!(ui.model().order(), ["b"]);
    finish(&mut ui);
    drop(ui);
    let data = fs::read_to_string(&copy).unwrap();
    assert!(data.contains("12345678901234567890.001"));
    let restored = snapshot::decode(data.as_bytes(), EpochMs::now()).unwrap();
    assert!(restored.folds.settled);
    assert_eq!(restored.order(), ["b"]);
    assert_eq!(restored.prompts.snapshot()[0].text, "keep this");
    assert_eq!(fs::read(&source).unwrap(), bytes);
}

#[test]
fn sidebar_saved_prompts_conflict_and_lock_contention_preserve_edits() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    fs::write(&source, ARCHIVE).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1100., 640.);
    let lock = bruhs_os::state_file::acquire_lock(&copy).unwrap();
    stash(&mut ui, "keep 🍊");
    finish(&mut ui);
    assert_eq!(fs::read_to_string(&copy).unwrap(), ARCHIVE);
    drop(lock);
    assert!(ui.input("retry-copy", Input::Activate));
    finish(&mut ui);
    assert!(fs::read_to_string(&copy).unwrap().contains("keep 🍊"));
    stash(&mut ui, "also keep");
    fs::write(&copy, "other writer").unwrap();
    finish(&mut ui);
    assert!(ui.input("retry-copy", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.model().prompts.snapshot().len(), 2);
    drop(ui);
    assert_eq!(fs::read_to_string(copy).unwrap(), "other writer");
}

#[test]
fn sidebar_saved_prompts_preserve_chips_metadata_and_unicode_boundaries() {
    let entry = json!({"id":"one","at_ms":100,"text":"@file","chips":[
        {"id":"chip","start":0,"end":5,"kind":{"type":"file","path":"file"}}
    ],"extra":{"note":"kept"}});
    let mut source = json!({"threads":[{"id":"t","title":"Thread","project_name":"","messages":[]}],
        "saved_prompts":[entry]});
    let bytes = serde_json::to_vec(&source).unwrap();
    let model = snapshot::decode(&bytes, EpochMs::now()).unwrap();
    let mut ui = Session::new(model, 1024., 700.);
    ui.input("draft", Input::Edit("🍊 ".into()));
    for _ in 0..2 {
        assert!(ui.input("stash", Input::Activate));
        assert!(ui.input("saved-prompts", Input::Open(0)));
    }
    let t = &ui.model().threads["t"];
    assert_eq!(t.draft, "🍊\n@file\n@file");
    assert_ne!(t.chips[0].id, "chip");
    assert_ne!(t.chips[0].id, t.chips[1].id);
    assert_eq!(t.chips[1].start, 11);
    ui.input("draft", Input::Edit("🍊\n@changed\n@file".into()));
    ui.input("stash", Input::Activate);
    assert!(ui.input("save-prompt", Input::Activate));
    assert_eq!(ui.model().threads["t"].draft, "🍊\n@changed\n@file");
    let entries = ui.model().prompts.snapshot();
    assert_eq!(entries[0].chips.len(), 1);
    assert_eq!(entries[0].chips[0].start, 14);
    let saved: Value = serde_json::from_slice(
        &patch(
            &bytes,
            &Changes {
                prompts: Some(entries),
                ..Changes::default()
            },
            0,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(saved["saved_prompts"][1], entry);
    source["saved_prompts"][0]["text"] = json!("🍊x");
    source["saved_prompts"][0]["chips"][0]["start"] = json!(1);
    assert!(snapshot::decode(&serde_json::to_vec(&source).unwrap(), EpochMs::now()).is_err());
    source["saved_prompts"] = json!([entry, entry]);
    assert!(snapshot::decode(&serde_json::to_vec(&source).unwrap(), EpochMs::now()).is_err());
}

#[test]
fn the_working_fold_starts_closed_and_its_choice_survives_a_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{"id":"a","title":"One","project_name":"","messages":[]}]}"#;
    fs::write(&source, original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
    assert!(!ui.model().folds.working);
    ui.dispatch(Action::Open(crate::folds::WORKING));
    assert!(ui.model().folds.working);
    finish(&mut ui);
    drop(ui);
    let saved = fs::read(&copy).unwrap();
    let data: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(data["sidebar_working_open"], true);
    assert!(
        snapshot::decode(&saved, EpochMs::now())
            .unwrap()
            .folds
            .working
    );
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn a_field_added_to_an_empty_record_stays_valid_json() {
    for record in [&b"{}"[..], b"{ }", br#"{"a":1}"#] {
        let fields: HashMap<String, &RawValue> = serde_json::from_slice(record).unwrap();
        let mut edits = Vec::new();
        replace_field(&mut edits, record, &fields, "title", br#""New""#.to_vec());
        let patched = apply_edits(record, edits);
        let value: serde_json::Value = serde_json::from_slice(&patched).unwrap();
        assert_eq!(
            value["title"],
            "New",
            "{}",
            String::from_utf8_lossy(&patched)
        );
    }
}

#[test]
fn agenda_booking_rejects_delayed_activation_after_changing_links() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let mut prefs = bruhs_models::SchedulingPreferences::default();
    prefs.add_link(bruhs_models::SchedulingLink::new("Planning", 30), 123);
    prefs.add_link(bruhs_models::SchedulingLink::new("Delivery", 45), 124);
    let original=json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"scheduling_preferences":prefs}).to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("booking-links", Input::Open(0)));
    let peel::Control::Button { action, .. } = &ui.node("booking-slot-0").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("booking-back", Input::Activate));
    assert!(ui.input("booking-links", Input::Open(1)));
    assert!(ui.input("booking-name", Input::Edit("Ada".into())));
    ui.dispatch(stale);
    assert!(
        ui.node("booking-status").is_none(),
        "a delayed click booked a different scheduling link"
    );
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read_to_string(&copy).unwrap(), original);
    assert!(ui.input("booking-slot-0", Input::Activate));
    finish(&mut ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    let events = saved["calendar_events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert!(events[0]["title"].as_str().unwrap().contains("Ada"));
}

#[test]
fn meeting_note_copy_distinguishes_an_absent_link_from_a_removed_link() {
    let mut changes = Changes::default();
    let edits = changes.agenda.entry("meeting_notes").or_default();
    for id in ["unlinked", "linked", "created"] {
        edits.push(RecordEdit {
            id: id.into(),
            value: Some(
                serde_json::value::to_raw_value(&json!({"id":id,"recording_id":null})).unwrap(),
            ),
            append: true,
        });
    }
    let original = json!({"threads":[],"meeting_notes":[
        {"id":"unlinked","future":42},{"id":"linked","recording_id":"old"}
    ]});
    let updated = patch(original.to_string().as_bytes(), &changes, 0).unwrap();
    let data: Value = serde_json::from_slice(&updated).unwrap();
    let notes = &data["meeting_notes"];
    assert_eq!(
        notes[0], original["meeting_notes"][0],
        "filing an unlinked note introduced a recording field"
    );
    assert!(notes[1]["recording_id"].is_null());
    assert!(notes[2].get("recording_id").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn task_copy_footer_fits_the_compact_editor_after_saving() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let source = root.path().join("source");
    let data = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "work_items":[{"id":"t","title":"Review","status":"todo","priority":"low","updated_at":1}]
    });
    fs::write(&source, data.to_string()).unwrap();
    let app = create_copy(&source, &root.path().join("copy")).unwrap();
    let mut ui = Session::new(app, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-list", Input::Open(0)));
    ui.resize(420., 510.);
    assert!(ui.input("task-body", Input::Edit("Edited".into())));
    assert_eq!(ui.node("notice").unwrap().control.name(), "Saving changes…");
    finish(&mut ui);
    let footer = ui.node("notice").unwrap();
    let text = footer.control.name();
    let font = crate::appearance::theme().body;
    assert_eq!(
        font.wrapped_lines(text, footer.bounds.width - 6., 2),
        Some(1),
        "Offline copy footer clips below the compact task editor"
    );
    assert!(text.contains("Offline") && text.contains("copy"));
    let hint = footer.control.accessibility_label().unwrap();
    assert!(hint.contains("saved") && hint.contains("drafts stay in memory"));
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());
}
