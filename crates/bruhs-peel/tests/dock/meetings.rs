use crate::*;

#[test]
fn meetings_folders_filter_notes_and_keep_recording_metadata_after_refiling() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "meeting_notes":[
            {"id":"other","title":"Private","body":"unfiled","created_at":1,"updated_at":2},
            {"id":"same","title":"Plan","body":"remember","created_at":1,"updated_at":2}
        ],
        "meeting_folders":[
            {"id":"design","name":"Design","future":42,"items":[{"kind":"meeting","id":"same","keep":11},{"kind":"note","id":"same"}]},
            {"id":"launch","name":"Launch"}]
    });
    fs::write(&source, original.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(
        ui.input("meeting-folders", Input::Activate),
        "missing meeting folder navigation"
    );
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control, Control::Field{value,..} if value=="Plan")
    );
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert_eq!(ui.node("note-folders").unwrap().selected, Some(0));
    assert!(ui.input("note-folders", Input::Down));
    assert_eq!(ui.node("note-folders").unwrap().selected, Some(1));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.node("agenda-list").is_none());
    assert_eq!(ui.node("meeting-folders").unwrap().selected, Some(0));
    assert!(ui.input("meeting-folders", Input::Down));
    assert_eq!(ui.node("meeting-folders").unwrap().selected, Some(1));
    assert!(ui.input("meeting-folders", Input::Activate));
    assert!(ui.node("agenda-list").is_some());
    assert!(ui.input("meeting-folder-rename", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("  Rollout 🍊 ".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["meeting_notes"], original["meeting_notes"]);
    let folders = &saved["meeting_folders"];
    assert_eq!(folders[0]["future"], 42);
    assert_eq!(
        folders[0]["items"],
        json!([{"kind":"meeting","id":"same","keep":11}])
    );
    assert_eq!(folders[1]["name"], "Rollout 🍊");
    assert_eq!(folders[1]["items"], json!([{"kind":"note","id":"same"}]));
    assert_eq!(fs::read_to_string(source).unwrap(), original.to_string());
}

#[test]
fn meetings_compact_folder_creation_and_deletion_leave_the_note_and_guard_stale_rows() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 390., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("meeting-folder-choose", Input::Activate));
    assert!(ui.input("meeting-folder-new", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-folder-name"));
    assert!(ui.input("meeting-folder-name", Input::Edit("   ".into())));
    assert!(!ui.input("meeting-folder-save", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("Work".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-folder-choose"));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("A note".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.node("agenda-list").is_some());
    assert!(ui.input("meeting-folder-choose", Input::Activate));
    assert!(ui.input("meeting-folder-delete", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-folder-cancel"));
    assert!(ui.input("meeting-folder-cancel", Input::Activate));
    assert!(ui.input("meeting-folder-choose", Input::Activate));
    ui.resize(1280., 900.);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.input("meeting-folder-delete", Input::Activate));
    assert!(ui.input("meeting-folder-confirm", Input::Activate));
    assert!(ui.node("meeting-folders").is_none());
    assert!(ui.node("agenda-list").is_some());
    assert!(ui.input("meeting-folder-new", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("Second".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    assert!(!ui.input("meeting-folders", Input::Open(0)));
    assert!(ui.node("agenda-list").is_none());
    assert!(ui.input("meeting-notes", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control, Control::Field{value,..} if value=="A note")
    );
}

#[test]
fn meetings_unknown_folder_links_do_not_block_chat_or_rewrite_foreign_records() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "meeting_folders":[{"id":"folder","name":"Research","items":[{"kind":"future","id":"unknown"}]}]
    });
    fs::write(&source, original.to_string()).unwrap();
    let app = bruhs_peel::open_workspace_copy(&source, &copy)
        .expect("newer folder data must not block the workspace");
    let mut ui = Session::new(app, 1280., 900.);
    assert!(ui.node("draft").is_some());
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.node("meeting-folder-unavailable").is_some());
    assert!(!ui.input("meeting-folder-new", Input::Activate));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("New".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["meeting_folders"], original["meeting_folders"]);
    assert_eq!(saved["meeting_notes"][0]["title"], "New");
}

fn meetings_desktop(path: &std::path::Path) -> Session<impl peel::App> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    let files = FileStore::new(|_, _| unreachable!(), |_| false);
    let model = desktop_with_files(
        None,
        path.parent(),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(files).with_desktop_history(path.to_owned()),
        |_| unreachable!(),
    )
    .expect("open disposable desktop workspace");
    let mut ui = Session::new(model, 1220., 780.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("unfinished 🍊".into())));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(3)));
    ui.take_requests();
    ui
}

fn finish_meetings_read(ui: &mut Session<impl peel::App>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(
        jobs.pop()
            .expect("one read")
            .run()
            .expect("current request")
    ));
}

#[test]
fn meetings_history_follows_recent_actions_to_the_right_person() {
    use bruhs_models::{EpochMs, ObservationKind, PersonObservation, PersonProfile};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let now = EpochMs::now().as_millis();
    let mut person = PersonProfile::new("Riley");
    for (kind, age, text) in [
        (ObservationKind::ActionItemOwner, 15, "Too old"),
        (ObservationKind::Topic, 1, "Unrelated"),
        (ObservationKind::ActionItemOwner, 2, "Send report"),
        (ObservationKind::ActionItemOwner, 1, "Book room"),
    ] {
        person.observations.push(PersonObservation {
            at_meeting_id: "orchard".into(),
            kind,
            text: text.into(),
            created_at: now - age * 86_400_000,
        });
    }
    let bytes = serde_json::to_vec(
        &json!({"people_cache":{"records":[PersonProfile::new("Morgan"),person]}}),
    )
    .unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(
        ui.input("meeting-follow-ups", Input::Activate),
        "missing meeting follow ups"
    );
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    assert_eq!(rows.items()[0].label.as_ref(), "Riley");
    assert_eq!(rows.items()[0].detail.as_deref(), Some("Book room"));
    assert_eq!(rows.items()[1].detail.as_deref(), Some("Send report"));
    ui.resize(390., 640.);
    assert!(ui.input("meeting-history", Input::Down));
    assert!(ui.input("meeting-history", Input::Activate));
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), Some("people-profile"));
    let Control::Document { text, .. } = &ui.node("people-profile").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Riley"));
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!()
    };
    assert_eq!(value.as_str(), "unfinished 🍊");
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

fn saved_meeting(id: &str, title: &str, age: i64) -> Value {
    let mut m = bruhs_models::Meeting::new(
        title,
        bruhs_models::EpochMs::new(bruhs_models::EpochMs::now().as_millis() - age * 86_400_000)
            .expect("valid meeting time")
            .as_f64(),
    );
    m.id = id.to_owned();
    m.audio_path = Some("/private/hidden-audio".into());
    let mut data = json!(m);
    data["summary"] = json!({
        "tldr":format!("Overview for {id}"),
        "decisions":[format!("Decision for {id}")],
        "action_items":[{"text":"Make a plan","due_hint":"by Friday"}],
        "topics":[{"title":"The plan", "bullets":["Next step"]}]
    });
    data
}

#[test]
fn meetings_history_decisions_open_the_saved_summary_and_return_to_the_list() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let data = json!({"meeting_cache":{"records":{
        "a":saved_meeting("a","Duplicate", 2),
        "b":saved_meeting("b","Duplicate", 0),
        "c":saved_meeting("c","Archive", 15)},
        "transcripts":{"b":[{"text":"sensitive text"}]}
    }});
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(ui.input("meeting-notes", Input::Activate));
    assert!(ui.input("agenda-search", Input::Edit("retain filter".into())));
    assert!(ui.input("meeting-decisions", Input::Activate));
    finish_meetings_read(&mut ui);
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    assert_eq!(rows.items()[0].label.as_ref(), "Decision for b");
    assert_eq!(rows.items()[1].label.as_ref(), "Decision for a");
    assert!(ui.input("meeting-history", Input::Down));
    assert!(ui.input("meeting-history", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    ui.resize(360., 620.);
    let Control::Document { text, .. } = &ui.node("meeting-summary").unwrap().control else {
        panic!()
    };
    let text = text.text();
    for needle in [
        "Overview for a",
        "Decision for a",
        "Make a plan",
        "by Friday",
        "Next step",
    ] {
        assert!(text.contains(needle), "{text}");
    }
    for needle in ["sensitive text", "hidden-audio", "Decision for b"] {
        assert!(!text.contains(needle));
    }
    assert!(ui.input("meeting-summary", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    assert!(ui.input("meeting-all", Input::Activate));
    finish_meetings_read(&mut ui);
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 3);
    assert_eq!(rows.items()[2].label.as_ref(), "Archive");
    assert!(ui.input("meeting-notes", Input::Activate));
    let Control::Field { value, .. } = &ui.node("agenda-search").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "retain filter");
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn meetings_history_cancels_stale_reads_and_does_not_steal_focus() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    fs::write(&path, b"{}").unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(ui.input("meeting-decisions", Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("meeting-follow-ups", Input::Activate));
    assert!(!ui.complete(stale));
    assert!(ui.input("apps", Input::Activate));
    assert_eq!(ui.take_focus(), Some("apps-list"));
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), None);
    assert!(ui.input("apps-list", Input::Cancel));
    assert!(ui.node("meeting-history-empty").is_some());
    assert!(ui.input("meeting-history-reload", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("agenda-calendar", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("meeting-history-empty").is_none());
}

#[test]
fn meetings_history_refuses_mismatched_and_duplicate_records_and_reloads() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let one = saved_meeting("a", "Visit", 1);
    let mut ui = meetings_desktop(&path);
    for records in [
        format!(r#"{{"b":{one}}}"#),
        format!(r#"{{"a":{one},"a":{one}}}"#),
    ] {
        fs::write(
            &path,
            format!(r#"{{"meeting_cache":{{"records":{records}}}}}"#),
        )
        .unwrap();
        assert!(ui.input("meeting-all", Input::Activate));
        finish_meetings_read(&mut ui);
        assert!(ui.node("meeting-history-error").is_some());
        assert_eq!(ui.take_focus(), Some("meeting-history-reload"));
    }
    fs::write(
        &path,
        serde_json::to_vec(&json!({"meeting_cache":{"records":{"a":one}}})).unwrap(),
    )
    .unwrap();
    assert!(ui.input("meeting-history-reload", Input::Activate));
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-history"));
}

#[test]
fn meetings_history_leaves_the_folder_before_creating_a_note() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    fs::write(&path, b"{}").unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(ui.node("meeting-history-loading").is_some());
    assert!(ui.input("meeting-folder-new", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("Private".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    assert!(ui.node("meeting-folder-rename").is_some());
    assert!(ui.input("meeting-decisions", Input::Activate));
    assert!(ui.node("meeting-folder-rename").is_none());
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(!ui.complete(stale));
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(false));
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.node("agenda-search").is_some());
    assert!(ui.node("meeting-history-loading").is_none());
}
