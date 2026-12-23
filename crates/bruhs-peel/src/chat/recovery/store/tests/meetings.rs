use super::*;
#[path = "recording.rs"]
mod recording;
use bruhs_models::api::{MeetingAudioAccess as Access, MeetingAudioMode as Mode};

fn open_settings(ui: &mut Session<Sidebar>) {
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-meetings", Input::Activate));
}

fn press(ui: &mut Session<Sidebar>, key: peel::Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

#[test]
fn meeting_settings_audio_choices_require_explicit_consent_and_ignore_canceled_replies() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let requests = calls.clone();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), move |model| {
        model.dock.meetings.audio = Some(Arc::new(move |mode| {
            requests.lock().unwrap().push(mode);
            Ok(Access {
                microphone: true,
                system_audio: false,
            })
        }));
    })
    .unwrap();
    open_settings(&mut ui);
    press(&mut ui, "meetings-auto-record");
    assert!(calls.lock().unwrap().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "meetings-auto-record");
    press(&mut ui, "meetings-audio-microphone");
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "meetings-cancel-audio");
    assert!(!ui.complete(old));
    assert!(ui.node("meetings-ask").is_none());
    press(&mut ui, "meetings-auto-record");
    press(&mut ui, "meetings-audio-both");
    step(&mut ui);
    assert!(ui.node("meetings-access-error").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read(&path).unwrap(), FIXTURE);
    press(&mut ui, "meetings-audio-microphone");
    step(&mut ui);
    press(&mut ui, "meetings-attendees-plus");
    press(&mut ui, "meetings-delay-minus");
    press(&mut ui, "meetings-ask");
    press(&mut ui, "meetings-detect");
    assert!(ui.node("meetings-automatic-warning").is_some());
    save(&mut ui);
    let saved = read(&path);
    let p = &saved["meeting_prefs"];
    assert_eq!(p["audio_mode"], "microphone_only");
    assert_eq!(
        p["auto_record"],
        json!({"enabled":true, "min_attendees":3, "stop_delay_secs":55,"prompt_before_starting":false,"audio_driven_enabled":true})
    );
    press(&mut ui, "meetings-auto-record");
    assert!(ui.node("meetings-ask").is_none());
    save(&mut ui);
    press(&mut ui, "meetings-auto-record");
    step(&mut ui);
    save(&mut ui);
    assert_eq!(read(&path)["meeting_prefs"], *p);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            Some(Mode::MicrophoneOnly),
            Some(Mode::MicrophoneAndSystem),
            Some(Mode::MicrophoneOnly),
            None
        ]
    );
}

#[test]
fn meeting_settings_remote_validation_speaker_controls_and_exclusions_survive_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"]["suppressed_events"] = json!(["z-event", "a-event"]);
    state["meeting_prefs"]["diarize"]["future"] = json!({"retain":1});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    press(&mut ui, "meetings-provider");
    assert!(ui.node("meetings-server-warning").is_some());
    assert!(ui.input("meetings-models", Input::Open(1)));
    assert!(ui.node("meetings-model-error").is_some());
    assert!(ui.node("meetings-final-model").is_none());
    assert!(ui.input("meetings-server-model", Input::Edit("demo".into())));
    assert!(ui.node("meetings-model-error").is_none());
    press(&mut ui, "meetings-next-exclusion");
    press(&mut ui, "meetings-remove-exclusion");
    press(&mut ui, "meetings-max-plus");
    press(&mut ui, "meetings-threshold-minus");
    press(&mut ui, "meetings-video");
    press(&mut ui, "meetings-save-notes");
    press(&mut ui, "meetings-link");
    press(&mut ui, "meetings-separate");
    assert!(ui.node("meetings-max").is_none());
    assert!(ui.node("meetings-threshold").is_none());
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let p = &saved["meeting_prefs"];
    assert_eq!(
        p["transcription"],
        json!({"provider":"open_ai_compatible","remote_model":"demo"})
    );
    assert_eq!(p["suppressed_events"], json!(["a-event"]));
    assert_eq!(p["diarize"]["max_speakers"], 7);
    assert_eq!(
        p["diarize"]["cross_meeting_linking_threshold"],
        json!(0.7_f32)
    );
    assert_eq!(p["diarize"]["video_ocr_enabled"], true);
    assert_eq!(p["diarize"]["future"]["retain"], 1);
    assert_eq!(p["personality"]["extract_observations"], false);
    assert_eq!(p["auto_record"], state["meeting_prefs"]["auto_record"]);
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    assert!(ui.node("meetings-server-model").is_some());
    assert!(ui.node("meetings-model-error").is_none());
    assert!(ui.node("meetings-max").is_none());
    assert!(ui.node("meetings-threshold").is_none());
}

#[test]
fn meeting_settings_invalid_or_read_only_stores_never_request_permissions_or_rewrite_prefs() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let owner = window(dir.path(), &path).unwrap();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |model| {
        model.dock.meetings.audio = Some(Arc::new(|_| panic!("read-only")))
    })
    .unwrap();
    open_settings(&mut ui);
    assert!(ui.node("meetings-read-only").is_some());
    assert!(!ui.input("meetings-auto-record", Input::Activate));
    assert!(!ui.input("meetings-provider", Input::Activate));
    assert!(ui.take_requests().is_empty());
    drop(ui);
    drop(owner);
    let mut state = read(&path);
    state["meeting_prefs"]["whisper_model"] = json!("later");
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    assert!(ui.node("meetings-invalid").is_some());
    assert!(ui.dismiss_dialog());
    assert!(ui.input("draft", Input::Edit("fresh".into())));
    save(&mut ui);
    assert_eq!(read(&path)["meeting_prefs"], state["meeting_prefs"]);
}

#[test]
fn meeting_settings_removal_retains_new_calendar_exclusions_saved_by_another_client() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"]["suppressed_events"] = json!(["day-off"]);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    press(&mut ui, "meetings-remove-exclusion");
    state["meeting_prefs"]["suppressed_events"] = json!(["day-off", "private"]);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    save(&mut ui);
    assert_eq!(
        read(&path)["meeting_prefs"]["suppressed_events"],
        json!(["private"]),
        "Removing an old exclusion silently cleared a newer one"
    );
}

#[test]
fn meeting_settings_calendar_steps_clamp_and_commit_on_enter_or_blur() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut state = read(&path);
    state["meeting_prefs"]["auto_record"]["enabled"] = json!(true);
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    open_settings(&mut ui);
    assert!(ui.input("meetings-attendees", Input::Edit("51".into())));
    assert!(ui.input("meetings-attendees", Input::Blur));
    assert!(!ui.input("meetings-attendees-plus", Input::Activate));
    assert!(ui.input("meetings-delay", Input::Edit("604".into())));
    press(&mut ui, "meetings-delay");
    assert!(ui.input("meetings-delay", Input::Down));
    assert!(ui.input("meetings-attendees", Input::Down));
    assert!(ui.input("meetings-attendees", Input::Up));
    save(&mut ui);
    let saved = read(&path);
    let settings = &saved["meeting_prefs"]["auto_record"];
    assert_eq!(settings["min_attendees"], 50);
    assert_eq!(settings["stop_delay_secs"], 600);
}

#[test]
fn meeting_recording_manual_setup_keeps_automatic_recording_off() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let requests = calls.clone();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), move |model| {
        model.dock.meetings.audio = Some(Arc::new(move |mode| {
            requests.lock().unwrap().push(mode);
            Ok(Access {
                microphone: true,
                system_audio: false,
            })
        }));
    })
    .unwrap();
    open_settings(&mut ui);
    assert!(
        ui.input("meetings-setup-audio", Input::Activate),
        "Manual meeting audio requires enabling automatic recording"
    );
    assert!(ui.take_requests().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(calls.lock().unwrap().is_empty());
    press(&mut ui, "meetings-setup-audio");
    press(&mut ui, "meetings-audio-microphone");
    step(&mut ui);
    save(&mut ui);
    assert_eq!(*calls.lock().unwrap(), [Some(Mode::MicrophoneOnly)]);
    let state = read(&path);
    assert_eq!(state["meeting_prefs"]["audio_mode"], "microphone_only");
    assert_eq!(state["meeting_prefs"]["auto_record"]["enabled"], false);
    assert!(ui.node("meetings-ask").is_none());
    assert!(ui.take_requests().is_empty());
}

fn setup_recordings(path: &Path) {
    let mut data = read(path);
    data["meeting_cache"] = json!({"records":{
        "april":{"id":"april","title":"Planning","started_at_ms":1,"created_at":1,"updated_at":1,"status":"ended"},
        "may":{"id":"may","title":"Planning","started_at_ms":2,"created_at":2,"updated_at":2,"status":"ended"}
    },"future":"untouched"});
    data["meeting_notes"] = json!([]);
    data["meeting_folders"] = json!([bruhs_models::MeetingFolder::new("folder", "Garden")]);
    fs::write(path, data.to_string()).unwrap();
}

fn saved_meetings(dir: &Path, path: &Path, writable: bool) -> Session<Sidebar> {
    let mut ui = launch_with(dir, path, None, &Sent::default(), |app| {
        app.dock.library.source = Some(path.to_owned());
        app.dock.library.writable = writable;
    })
    .unwrap();
    ui.take_requests();
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(3)));
    step(&mut ui);
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert!(ui.input("meeting-history", Input::Open(rows.items()[1].id)));
    ui
}

fn begin_linked_note(ui: &mut Session<Sidebar>) {
    press(ui, "meeting-new-linked-note");
    step(ui);
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(ui.input("agenda-title", Input::Edit("Garden".into())));
    assert!(ui.input("agenda-body", Input::Edit("Prepare 🍊".into())));
}

fn edit_saved(ui: &mut Session<Sidebar>) {
    press(ui, "meeting-summary-close");
    press(ui, "meeting-notes");
    press(ui, "agenda-list");
    step(ui);
    if ui.model().local_writable() {
        press(ui, "note-edit");
    }
}

#[test]
fn linked_note_persists_the_exact_recording_and_folder_and_round_trips_the_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    begin_linked_note(&mut ui);
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-keep-editing");
    press(&mut ui, "note-unlink");
    press(&mut ui, "note-restore-link");
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    let key = rows.items()[0].id;
    assert!(ui.input("note-folders", Input::Open(key)));
    press(&mut ui, "agenda-save");
    step(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    save(&mut ui);
    let disk = read(&path);
    let note = &disk["meeting_notes"][0];
    assert_eq!(note["recording_id"], "april");
    assert_eq!(note["body"], "Prepare 🍊");
    assert_eq!(disk["meeting_cache"]["future"], "untouched");
    assert!(disk["meeting_folders"][0]["items"]
        .to_string()
        .contains(note["id"].as_str().unwrap()));
    drop(ui);
    let mut ui = saved_meetings(dir.path(), &path, true);
    edit_saved(&mut ui);
    assert!(ui.input("agenda-title", Input::Edit("Unfinished".into())));
    press(&mut ui, "note-recording");
    step(&mut ui);
    assert!(ui.node("meeting-new-linked-note").is_none());
    press(&mut ui, "meeting-summary-close");
    assert_eq!(ui.take_focus(), Some("note-recording"));
    let Control::Field { value, .. } = &ui.node("agenda-title").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Unfinished");
    press(&mut ui, "note-unlink");
    assert_eq!(read(&path)["meeting_notes"][0]["recording_id"], "april");
    press(&mut ui, "agenda-save");
    save(&mut ui);
    assert_eq!(ui.model().dock.agenda.notes[0].recording_id, None);
    drop(ui);
    let reopened = window(dir.path(), &path).unwrap();
    assert_eq!(
        reopened.model().dock.agenda.notes[0].recording_id,
        None,
        "removed recording link came back on reopen"
    );
    let after = read(&path);
    assert!(after["meeting_notes"][0]["recording_id"].is_null());
    assert_eq!(after["meeting_notes"][0]["title"], "Unfinished");
    assert_eq!(after["meeting_notes"][0]["id"], note["id"]);
    assert_eq!(after["meeting_folders"], disk["meeting_folders"]);
}

#[test]
fn linked_note_cancel_drops_late_results_and_a_replaced_recording_cannot_receive_the_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-new-linked-note");
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "note-recording-cancel");
    assert!(!ui.complete(old));
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    begin_linked_note(&mut ui);
    let mut changed = read(&path);
    changed["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(42);
    fs::write(&path, changed.to_string()).unwrap();
    press(&mut ui, "agenda-save");
    step(&mut ui);
    assert!(ui.node("agenda-error").is_some());
    let Control::Editor { value, .. } = &ui.node("agenda-body").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Prepare 🍊");
    assert!(ui.model().dock.agenda.notes.is_empty());
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-discard");
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    press(&mut ui, "meeting-new-linked-note");
    step(&mut ui);
    assert!(ui.node("agenda-title").is_none());
    assert_eq!(read(&path), changed);
}

#[test]
fn linked_note_missing_recording_is_preserved_and_read_only_routes_cannot_modify_it() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([{"id":"local","title":"Local","body":"Draft","recording_id":"missing","created_at":1,"updated_at":2}]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, false);
    assert!(ui.node("meeting-new-linked-note").is_none());
    edit_saved(&mut ui);
    assert!(!ui.input("note-recording", Input::Activate));
    assert!(ui.node("note-unlink").is_none());
    assert!(ui.node("agenda-save").is_none());
    assert!(ui.node("note-content").is_some());
    assert!(ui.node("note-edit").is_none());
    press(&mut ui, "note-back");
    drop(ui);
    assert_eq!(read(&path), data);
    let mut ui = saved_meetings(dir.path(), &path, true);
    edit_saved(&mut ui);
    assert!(!ui.input("note-recording", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Revised".into())));
    press(&mut ui, "agenda-save");
    save(&mut ui);
    assert_eq!(read(&path)["meeting_notes"][0]["recording_id"], "missing");
}

#[test]
fn linked_note_workspace_projection_persists_a_removed_recording_link() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    data["meeting_notes"] = json!([{"id":"local","title":"Local","body":"Draft","recording_id":"missing","created_at":1,"updated_at":2}]);
    data["other"] = json!({"future":true});
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = launch_with(dir.path(), &path, None, &Sent::default(), |app| {
        let note = &mut Arc::make_mut(&mut app.dock.agenda.notes)[0];
        note.recording_id = None;
        note.updated_at = 3;
    })
    .unwrap();
    assert!(ui.input("draft", Input::Edit("Unrelated draft".into())));
    save(&mut ui);
    assert!(ui.model().dock.agenda.notes[0].recording_id.is_none());
    drop(ui);
    let reopened = window(dir.path(), &path).unwrap();
    let note = &reopened.model().dock.agenda.notes[0];
    assert!(
        note.recording_id.is_none(),
        "unlinked meeting note regained its recording after restart"
    );
    assert_eq!(note.body, "Draft");
    assert_eq!(read(&path)["other"], data["other"]);
}

#[test]
fn linked_note_unlink_in_a_workspace_copy_leaves_the_original_untouched() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "meeting_notes":[{"id":"n","title":"Local","body":"Before","recording_id":"old","created_at":1,"updated_at":2}],
        "other":{"keep":true}
    });
    fs::write(&source, original.to_string()).unwrap();
    let mut ui = Session::new(
        crate::workspace_copy::create_copy(&source, &copy).unwrap(),
        1200.,
        720.,
    );
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(3)));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-unlink");
    press(&mut ui, "agenda-save");
    step(&mut ui);
    assert!(ui.model().dock.agenda.notes[0].recording_id.is_none());
    drop(ui);
    let restored =
        crate::snapshot::decode(&fs::read(&copy).unwrap(), bruhs_models::EpochMs::now()).unwrap();
    assert!(restored.dock.agenda.notes[0].recording_id.is_none());
    let saved = read(&copy);
    assert!(saved["meeting_notes"][0]["recording_id"].is_null());
    assert_eq!(saved["meeting_notes"][0]["body"], "Before");
    assert_eq!(saved["other"], original["other"]);
    assert_eq!(read(&source), original);
}

#[test]
fn saved_meeting_detail_is_a_page_and_escape_restores_the_exact_history_row() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    ui.resize(1280., 900.);
    assert!(
        !ui.model().dock.open(),
        "Opening a saved meeting still blocked navigation with a modal"
    );
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    assert!(ui.node("meeting-history").is_none());
    assert!(ui.node("meeting-all").is_some());
    assert!(ui.node("meeting-linked-tasks").is_none());
    let panel = ui.node("meeting-summary").unwrap();
    assert!(panel.bounds.width > 640.);
    assert!(panel.bounds.y < 220.);
    press(&mut ui, "meeting-folder-new");
    press(&mut ui, "meeting-folder-cancel");
    assert_eq!(ui.take_focus(), Some("meeting-folder-new"));
    assert!(
        ui.node("meeting-summary").is_some(),
        "Canceling folder creation dismissed the saved meeting"
    );
    ui.resize(390., 540.);
    assert!(ui.node("meeting-summary-close").is_some());
    assert!(ui.input("meeting-summary", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    let history = ui.node("meeting-history").unwrap();
    let Control::List { rows, .. } = &history.control else {
        panic!()
    };
    assert_eq!(history.selected, Some(rows.items()[1].id));
}

#[test]
fn saved_meeting_detail_routes_the_agenda_sidebar_without_losing_the_saved_recording() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, false);
    ui.resize(1280., 900.);
    assert!(ui.node("meeting-new-linked-note").is_none());
    let before = read(&path);
    assert!(
        ui.input("meeting-notes", Input::Activate),
        "Meeting detail blocked the Notes sidebar destination"
    );
    assert!(ui.node("meeting-summary").is_none());
    assert!(ui.node("meeting-history").is_none());
    press(&mut ui, "meeting-all");
    step(&mut ui);
    assert!(ui.node("meeting-history").is_some());
    assert_eq!(before["meeting_cache"], read(&path)["meeting_cache"]);
}

#[test]
fn saved_meeting_detail_files_the_recording_and_reopens_it_from_its_folder() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let before = read(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    assert!(
        ui.input("meeting-file", Input::Activate),
        "No folder action on a saved recording"
    );
    let Control::List { rows, .. } = &ui.node("meeting-file-options").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(false));
    press(&mut ui, "meeting-file-options");
    step(&mut ui);
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(
        saved["meeting_folders"][0]["items"],
        json!([{"kind":"meeting","id":"april"}])
    );
    assert_eq!(saved["meeting_cache"], before["meeting_cache"]);
    assert_eq!(saved["meeting_notes"], before["meeting_notes"]);
    drop(ui);
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-folders");
    step(&mut ui);
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    press(&mut ui, "meeting-history");
    press(&mut ui, "meeting-file");
    let Control::List { rows, .. } = &ui.node("meeting-file-options").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(true));
    press(&mut ui, "meeting-file-options");
    step(&mut ui);
    save(&mut ui);
    assert_eq!(read(&path)["meeting_folders"], before["meeting_folders"]);
    press(&mut ui, "meeting-summary-close");
    assert!(ui.node("meeting-history").is_none());
}

#[test]
fn saved_meeting_detail_refuses_to_file_a_replacement_with_the_same_id() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    assert!(
        ui.input("meeting-file", Input::Activate),
        "No recording identity guard before filing"
    );
    let mut replacement = read(&path);
    replacement["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(100);
    fs::write(&path, replacement.to_string()).unwrap();
    press(&mut ui, "meeting-file-options");
    step(&mut ui);
    assert!(ui.node("meeting-summary").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(read(&path), replacement);
    assert!(ui.model().dock.agenda.meeting_folders[0].items.is_empty());
}

#[test]
fn saved_meeting_detail_removing_the_last_note_from_a_folder_persists_after_restart() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    let mut note =
        bruhs_models::MeetingNote::new("Plan".into(), "Keep this note".into(), 1).unwrap();
    note.recording_id = Some("april".into());
    data["meeting_notes"] = json!([note]);
    data["meeting_folders"][0]["items"] = json!([{"kind":"note","id":note.id}]);
    data["meeting_folders"][0]["future"] = json!("preserved");
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    edit_saved(&mut ui);
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(true));
    assert!(ui.input("note-folders", Input::Open(rows.items()[0].id)));
    press(&mut ui, "agenda-save");
    save(&mut ui);
    assert!(ui.model().dock.agenda.meeting_folders[0].items.is_empty());
    drop(ui);
    let reopened = window(dir.path(), &path).unwrap();
    assert!(
        reopened.model().dock.agenda.meeting_folders[0]
            .items
            .is_empty(),
        "The last removed meeting folder member came back on restart"
    );
    let after = read(&path);
    assert_eq!(after["meeting_folders"][0]["future"], "preserved");
    assert_eq!(after["meeting_notes"][0]["recording_id"], "april");
    assert_eq!(after["meeting_cache"], data["meeting_cache"]);
}

#[test]
fn saved_meeting_detail_folder_edits_never_replace_concurrent_membership_changes() {
    let before = json!([{"id":"folder","name":"Garden","items":[{"kind":"note","id":"same"}]}]);
    let after = json!([{"id":"folder","name":"Garden","items":[{"kind":"note","id":"same"},{"kind":"meeting","id":"same"}]}]);
    let model = |value| {
        let mut model = view::View::default();
        model.root.insert("meeting_folders".into(), value);
        model
    };
    let base = model(before.clone());
    let next = model(after);
    let doc = |items| json!({"threads":[],"meeting_folders":items}).to_string();
    let mut future = before.clone();
    future[0]["items"][0]["extra"] = json!("kept");
    let merged = diff::apply(&doc(future), &base, &next).unwrap();
    let data: Value = serde_json::from_str(&merged).unwrap();
    let items = &data["meeting_folders"][0]["items"];
    assert_eq!(
        items[0]["extra"], "kept",
        "Filing a recording erased metadata on a same-ID note"
    );
    assert_eq!(items[1]["kind"], "meeting");
    let mut changed = before;
    changed[0]["items"][0]["id"] = json!("another-note");
    assert!(
        diff::apply(&doc(changed), &base, &next).is_err(),
        "Concurrent folder changes were overwritten"
    );
}

#[test]
fn saved_meeting_detail_canceling_new_folder_validation_ignores_late_results() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    let before = read(&path);
    assert!(
        ui.input("meeting-file", Input::Activate),
        "Cannot create a folder from a recording"
    );
    assert!(ui.input("meeting-file-name", Input::Edit("  Plan  ".into())));
    press(&mut ui, "meeting-file-create");
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("meeting-file-cancel", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("meeting-file"));
    assert!(!ui.complete(late));
    assert!(ui.take_requests().is_empty());
    assert_eq!(before, read(&path));
    press(&mut ui, "meeting-file");
    assert!(ui.input("meeting-file-name", Input::Edit("  Plan  ".into())));
    press(&mut ui, "meeting-file-create");
    step(&mut ui);
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["meeting_folders"][1]["name"], "Plan");
    assert_eq!(
        saved["meeting_folders"][1]["items"],
        json!([{"kind":"meeting","id":"april"}])
    );
    assert_eq!(saved["meeting_cache"], before["meeting_cache"]);
}

#[test]
fn saved_meeting_actions_keep_the_verified_transcript_readable_from_summary() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_cache"]["transcripts"] = json!({"april":[
        {"id":"later","meeting_id":"april","start_ms":300,"end_ms":320,"text":"Provisional","confidence":0.8,"partial":true},
        {"id":"opening","meeting_id":"april","start_ms":100,"end_ms":200,"text":"Check irrigation 🍊","confidence":0.9,"partial":false}
    ]});
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, false);
    press(&mut ui, "meeting-open-transcript");
    step(&mut ui);
    press(&mut ui, "meeting-summary-tab");
    assert!(
        ui.node("meeting-transcript-preview").is_some(),
        "Returning to Summary hid the verified transcript"
    );
    let Control::Document { text, .. } = &ui.node("meeting-transcript-preview").unwrap().control
    else {
        panic!()
    };
    assert!(text.text().contains("Check irrigation 🍊"));
    assert!(!text.text().contains("Provisional"));
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    press(&mut ui, "meeting-open-transcript");
    assert_eq!(ui.take_focus(), Some("meeting-find"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn saved_meeting_actions_show_unresolved_intent_after_restart_without_running_it() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    let request = bruhs_models::SummaryGenerationRequest::new("april".into(), false, false);
    data["meeting_actions"] = json!({"april":{"token":request.request_id,"minimum_version":1,"expected":null,"generation":request}});
    fs::write(&path, data.to_string()).unwrap();
    for _ in 0..2 {
        let mut ui = saved_meetings(dir.path(), &path, true);
        assert!(
            ui.node("meeting-unresolved").is_some(),
            "Saved meeting request disappeared on restart"
        );
        assert!(ui.node("meeting-generate").is_none());
        assert!(ui.take_requests().is_empty());
        press(&mut ui, "meeting-summary-close");
        press(&mut ui, "meeting-all");
        step(&mut ui);
        press(&mut ui, "meeting-history");
        assert!(ui.node("meeting-unresolved").is_none());
        assert!(ui.take_requests().is_empty());
        drop(ui);
        assert_eq!(read(&path)["meeting_actions"], data["meeting_actions"]);
    }
}

#[test]
fn saved_meeting_actions_never_offer_sampling_for_a_saved_recording() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    assert!(
        ui.node("meeting-local-focus").is_some(),
        "Saved meeting omitted local app context privacy status"
    );
    assert!(ui.node("meeting-local-focus-toggle").is_none());
    assert!(ui.take_requests().is_empty());
}

#[path = "meeting_actions.rs"]
mod actions;

#[test]
fn saved_note_detail_round_trips_the_second_same_title_note_by_id_and_preserves_failed_edits() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Other","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    assert!(
        !ui.model().dock.open() && ui.node("note-content").is_some(),
        "Opening a saved note still went straight to a modal editor"
    );
    assert_eq!(ui.take_focus(), Some("note-content"));
    assert!(ui.node("note-recording").is_none());
    press(&mut ui, "note-edit");
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value == "Six trees")
    );
    assert!(ui.input("agenda-title", Input::Edit("".into())));
    assert!(ui.input("agenda-body", Input::Edit("  New trees 🍊\n\n".into())));
    press(&mut ui, "agenda-save");
    assert!(ui.node("agenda-error").is_some());
    assert!(ui.input("agenda-body", Input::Cancel));
    press(&mut ui, "note-keep-editing");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value == "  New trees 🍊\n\n")
    );
    assert!(ui.input("agenda-title", Input::Edit("Plan".into())));
    press(&mut ui, "agenda-save");
    assert!(ui.node("agenda-body").is_some());
    press(&mut ui, "agenda-cancel");
    assert_eq!(ui.take_focus(), Some("note-content"));
    save(&mut ui);
    ui.resize(390., 510.);
    assert!(ui.input("note-content", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("agenda-list"));
    let list = ui.node("agenda-list").unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!()
    };
    assert_eq!(list.selected, Some(rows.items()[1].id));
    drop(ui);
    let saved = read(&path);
    assert_eq!(saved["meeting_cache"], data["meeting_cache"]);
    assert_eq!(saved["meeting_notes"][0], data["meeting_notes"][0]);
    assert_eq!(saved["meeting_notes"][1]["id"], "april");
    assert_eq!(saved["meeting_notes"][1]["created_at"], 3);
    assert_eq!(saved["meeting_notes"][1]["body"], "  New trees 🍊\n\n");
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-search", Input::Edit("New trees".into())));
    press(&mut ui, "agenda-list");
    assert!(ui.node("note-recording").is_none());
    press(&mut ui, "note-edit");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value == "  New trees 🍊\n\n")
    );
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-back");
    assert!(
        matches!(&ui.node("agenda-search").unwrap().control, Control::Field {value,..} if value == "New trees")
    );
}

#[test]
fn saved_note_detail_unlinked_read_only_note_never_offers_a_write() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] =
        json!([{"id":"may","title":"Plan","body":"Read only","created_at":1,"updated_at":2}]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, false);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    press(&mut ui, "agenda-list");
    assert!(
        ui.node("agenda-save").is_none(),
        "A read-only unlinked note offered Save"
    );
    assert!(ui.node("note-edit").is_none());
    assert!(ui.node("note-recording").is_none());
    assert!(ui.node("note-content").is_some());
    press(&mut ui, "note-back");
    assert_eq!(ui.take_focus(), Some("agenda-list"));
    assert_eq!(read(&path), data);
}

#[test]
fn saved_note_detail_cancel_keeps_standalone_draft_until_explicit_discard() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    press(&mut ui, "agenda-new");
    assert!(ui.input("agenda-body", Input::Edit("Don't lose this".into())));
    assert!(ui.dismiss_dialog());
    assert!(
        ui.node("note-keep-editing").is_some(),
        "Cancel silently discarded a standalone meeting note"
    );
    press(&mut ui, "note-keep-editing");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value == "Don't lose this")
    );
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-discard");
    assert!(ui.node("agenda-body").is_none());
    assert_eq!(read(&path)["meeting_notes"], json!([]));
}

#[test]
fn saved_note_detail_store_rejects_stale_targets_and_preserves_unrelated_changes() {
    let model = |notes| {
        let mut view = view::View::default();
        view.root.insert("meeting_notes".into(), notes);
        view
    };
    let old = json!({"id":"edited","title":"Plan","body":"Before","created_at":1,"updated_at":2,"recording_id":null});
    let other = json!({"id":"other","title":"Plan","body":"Other","created_at":1,"updated_at":2,"recording_id":null});
    let mut next = old.clone();
    next["body"] = json!("After");
    next["updated_at"] = json!(3);
    let mut concurrent = old.clone();
    concurrent["body"] = json!("Concurrent");
    let before = model(json!([old, other]));
    let after = model(json!([next, other]));
    let merge = |notes| {
        diff::apply(
            &json!({"threads":[],"meeting_notes":notes}).to_string(),
            &before,
            &after,
        )
    };
    assert!(
        merge(json!([concurrent, other])).is_err(),
        "The note checkpoint overwrote a newer edit with the same timestamp"
    );
    let mut relinked = old.clone();
    relinked["recording_id"] = json!("another recording");
    assert!(merge(json!([relinked, other])).is_err());
    assert!(merge(json!([other])).is_err());
    assert!(merge(json!([old, old, other])).is_err());
    assert!(merge(Value::Null).is_err());
    let mut unrelated = other.clone();
    unrelated["body"] = json!("Another edit");
    unrelated["future"] = json!({"keep":1});
    let mut with_extra = old.clone();
    with_extra["opaque"] = json!("preserved");
    with_extra.as_object_mut().unwrap().remove("recording_id");
    let result: Value =
        serde_json::from_str(&merge(json!([unrelated, with_extra])).unwrap()).unwrap();
    let notes = result["meeting_notes"].as_array().unwrap();
    assert!(notes.contains(&unrelated));
    let changed = notes.iter().find(|n| n["id"] == "edited").unwrap();
    assert_eq!(changed["opaque"], "preserved");
    assert_eq!(changed["body"], "After");
    let result: Value = serde_json::from_str(&merge(json!([old])).unwrap()).unwrap();
    assert_eq!(result["meeting_notes"].as_array().unwrap().len(), 1);
    assert!(merge(json!([next, other])).is_ok());
}

#[test]
fn saved_note_detail_failed_checkpoint_keeps_the_same_identity_and_allows_retry() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut original = read(&path);
    original["meeting_notes"] =
        json!([{"id":"may","title":"Plan","body":"Before","created_at":1,"updated_at":2}]);
    fs::write(&path, original.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-body", Input::Edit("Local draft".into())));
    let mut remote = original.clone();
    remote["meeting_notes"][0]["body"] = json!("Remote draft");
    fs::write(&path, remote.to_string()).unwrap();
    press(&mut ui, "agenda-save");
    save(&mut ui);
    assert!(ui.node("retry-save").is_some());
    assert!(ui.node("note-sync-warning").is_some());
    assert!(ui.node("note-save-status").is_none());
    assert_eq!(read(&path), remote);
    assert!(ui.node("agenda-body").is_some());
    press(&mut ui, "note-edit");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value=="Local draft")
    );
    press(&mut ui, "agenda-cancel");
    fs::write(&path, original.to_string()).unwrap();
    press(&mut ui, "retry-save");
    save(&mut ui);
    assert!(ui.node("retry-save").is_none());
    let saved = read(&path);
    assert_eq!(saved["meeting_notes"][0]["body"], "Local draft");
    assert_eq!(saved["meeting_notes"][0]["id"], "may");
    assert_eq!(saved["meeting_notes"].as_array().unwrap().len(), 1);
    assert_eq!(saved["meeting_cache"], original["meeting_cache"]);
}

#[test]
fn saved_note_detail_previews_only_its_link_and_returns_to_the_note_before_editing() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([{"id":"may","title":"Plan","body":"Before","created_at":1,"updated_at":2,"recording_id":"april"}]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    press(&mut ui, "agenda-list");
    step(&mut ui);
    press(&mut ui, "note-recording");
    step(&mut ui);
    assert!(ui.node("meeting-summary").is_some());
    assert!(ui.node("meeting-new-linked-note").is_none());
    press(&mut ui, "meeting-summary-close");
    assert_eq!(ui.take_focus(), Some("note-recording"));
    press(&mut ui, "note-file");
    assert_eq!(ui.take_focus(), Some("note-folders"));
    press(&mut ui, "agenda-cancel");
    data["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(37);
    fs::write(&path, data.to_string()).unwrap();
    press(&mut ui, "note-recording");
    step(&mut ui);
    assert!(ui.node("meeting-summary").is_none());
    assert!(ui.node("note-unavailable").is_some());
    assert!(ui.node("note-content").is_some());
    assert!(!ui.input("note-recording", Input::Activate));
    assert_eq!(read(&path), data);
}

#[test]
fn saved_note_detail_resumes_title_body_and_folders_after_navigation_without_overwriting_a_peer() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Before","created_at":1,"updated_at":2}
    ]);
    data["meeting_folders"] = json!([]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-file");
    assert!(ui.input("meeting-folder-name", Input::Edit("Orchard".into())));
    press(&mut ui, "meeting-folder-save");
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(
        saved["meeting_folders"][0]["items"],
        json!([{"kind":"note","id":"april"}])
    );
    assert!(ui.node("note-content").is_some());
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-title", Input::Edit("Draft 2".into())));
    assert!(ui.input("agenda-body", Input::Edit("After".into())));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-pause");
    assert_eq!(ui.take_focus(), Some("note-resume"));
    press(&mut ui, "meeting-all");
    step(&mut ui);
    press(&mut ui, "meeting-notes");
    press(&mut ui, "agenda-list");
    assert!(ui.node("note-edit").is_none());
    assert_eq!(read(&path), saved);
    press(&mut ui, "note-resume");
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control,Control::Field {value,..} if value=="Draft 2")
    );
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control,Control::Editor {value,..} if value=="After")
    );
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(false));
    press(&mut ui, "agenda-save");
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["meeting_notes"][0], data["meeting_notes"][0]);
    assert_eq!(saved["meeting_notes"][1]["id"], "april");
    assert_eq!(saved["meeting_notes"][1]["body"], "After");
    let folder: bruhs_models::MeetingFolder =
        serde_json::from_value(saved["meeting_folders"][0].clone()).unwrap();
    assert!(folder.items.is_empty());
    assert_eq!(saved["meeting_cache"], data["meeting_cache"]);
}

#[test]
fn saved_note_detail_read_only_source_keeps_new_note_preview_local() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let original = read(&path);
    let mut ui = saved_meetings(dir.path(), &path, false);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    press(&mut ui, "agenda-new");
    assert!(ui.node("note-folders").is_some());
    assert!(ui.node("agenda-save").is_none());
    assert!(ui.node("note-read-only").is_some());
    assert!(ui.input("agenda-body", Input::Edit("Scratch".into())));
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-discard");
    drop(ui);
    assert_eq!(read(&path), original);
}

#[test]
fn saved_note_inline_editor_leaves_the_saved_copy_visible_and_selectable() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(
        !ui.model().dock.open() && ui.node("note-content").is_some(),
        "Editing a saved note still opened a modal sheet"
    );
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    ui.resize(1280., 980.);
    let body = ui.node("agenda-body").unwrap().bounds;
    assert_eq!(body.height, 220.);
    assert!(ui.node("note-title").unwrap().bounds.y > body.y + body.height);
    assert!(ui.input("agenda-body", Input::Edit("In progress".into())));
    ui.resize(390., 480.);
    assert!(ui.node("note-content").is_some());
    assert_eq!(read(&path), data);
    assert!(ui.input("agenda-body", Input::Cancel));
    press(&mut ui, "note-discard");
    assert!(ui.node("agenda-body").is_none());
    assert_eq!(ui.take_focus(), Some("note-content"));
}

#[test]
fn saved_note_inline_back_retains_edits_and_filing_only_for_the_original_note() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-title", Input::Edit("Planting".into())));
    assert!(ui.input("agenda-body", Input::Edit(" 🍊\n".into())));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert!(
        ui.input("note-back", Input::Activate) && ui.node("agenda-list").is_some(),
        "Back could not retain the inline draft while returning to notes"
    );
    assert_eq!(ui.take_focus(), Some("agenda-list"));
    assert!(ui.input("agenda-list", Input::Up));
    press(&mut ui, "agenda-list");
    assert!(ui.node("agenda-body").is_none());
    assert!(ui.node("note-resume").is_some());
    press(&mut ui, "note-back");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control,Control::Field {value,..} if value=="Planting")
    );
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control,Control::Editor {value,..} if value==" 🍊\n")
    );
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(true));
    assert_eq!(read(&path), data);
    press(&mut ui, "agenda-save");
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["meeting_notes"][0], data["meeting_notes"][0]);
    assert_eq!(saved["meeting_notes"][1]["body"], " 🍊\n");
    assert_eq!(saved["meeting_folders"][0]["items"][0]["id"], "april");
}

#[test]
fn saved_note_inline_stale_save_does_not_submit_a_different_note() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    let Control::Button { action, .. } = &ui.node("agenda-save").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-back");
    assert!(ui.input("agenda-list", Input::Up));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-body", Input::Edit("New edit".into())));
    ui.dispatch(stale);
    assert!(
        ui.node("agenda-body").is_some(),
        "A stale Save submitted the other note"
    );
    assert_eq!(read(&path), data);
    press(&mut ui, "agenda-save");
    save(&mut ui);
    let saved = read(&path);
    assert_eq!(saved["meeting_notes"][0]["body"], "New edit");
    assert_eq!(saved["meeting_notes"][1], data["meeting_notes"][1]);
}

#[test]
fn saved_note_inline_folder_creation_and_history_do_not_checkpoint_the_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    data["meeting_folders"] = json!([]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-body", Input::Edit("Unsent changes".into())));
    let Control::Button { action, .. } = &ui.node("agenda-save").unwrap().control else {
        panic!()
    };
    let delayed_save = action.clone();
    press(&mut ui, "note-file");
    ui.dispatch(delayed_save);
    assert_eq!(ui.model().dock.agenda.notes[1].body, "Six trees");
    assert!(ui.input("meeting-folder-name", Input::Edit("Garden".into())));
    press(&mut ui, "meeting-folder-save");
    save(&mut ui);
    assert_eq!(ui.take_focus(), Some("note-file"));
    let filed = read(&path);
    assert_eq!(filed["meeting_notes"], data["meeting_notes"]);
    assert_eq!(filed["meeting_folders"][0]["items"][0]["id"], "april");
    press(&mut ui, "meeting-all");
    step(&mut ui);
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value=="Unsent changes")
    );
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(true));
    let delete = &ui.node("agenda-delete").unwrap().control;
    assert_eq!(delete.accessibility_label(), Some("Delete meeting note"));
    press(&mut ui, "agenda-delete");
    press(&mut ui, "agenda-cancel");
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor {value,..} if value=="Unsent changes")
    );
    assert_eq!(read(&path), filed);
}

#[test]
fn saved_note_repeat_updates_the_saved_copy_and_stays_open_for_the_next_revision() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    let Control::Button { action, .. } = &ui.node("agenda-save").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("agenda-title", Input::Edit("Planting".into())));
    assert!(ui.input("agenda-body", Input::Edit("First 🍊".into())));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    press(&mut ui, "agenda-save");
    assert!(
        ui.node("agenda-body").is_some(),
        "Save closed the inline meeting note editor"
    );
    let Control::Document { text, .. } = &ui.node("note-content").unwrap().control else {
        panic!()
    };
    assert_eq!(text.text(), "First 🍊");
    let runs = text.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].style.size, 14);
    assert_eq!(runs[0].paragraph.unwrap().line_height, 21);
    assert_eq!(ui.node("note-title").unwrap().control.name(), "Planting");
    assert!(ui.node("note-save-status").is_some());
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(true));
    save(&mut ui);
    let first = read(&path);
    assert_eq!(first["meeting_notes"][1]["body"], "First 🍊");
    assert!(ui.input("agenda-body", Input::Edit("Second\n🍊".into())));
    assert!(ui.node("note-save-status").is_none());
    ui.dispatch(stale);
    assert_eq!(ui.model().dock.agenda.notes[1].body, "First 🍊");
    press(&mut ui, "agenda-save");
    assert!(ui.node("agenda-error").is_none());
    save(&mut ui);
    let second = read(&path);
    assert_eq!(second["meeting_notes"][0], data["meeting_notes"][0]);
    assert_eq!(second["meeting_notes"][1]["body"], "Second\n🍊");
    assert_eq!(second["meeting_notes"][1]["created_at"], 3);
    assert_eq!(second["meeting_folders"], first["meeting_folders"]);
    assert!(ui.input("agenda-body", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("note-content"));
    assert!(ui.node("agenda-body").is_none());
    assert!(ui.node("note-discard").is_none());
}

#[test]
fn saved_note_repeat_old_confirmation_cannot_delete_a_different_note() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    press(&mut ui, "agenda-delete");
    let Control::Button { action, .. } = &ui.node("agenda-confirm").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-back");
    assert!(ui.input("agenda-list", Input::Up));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    press(&mut ui, "agenda-delete");
    ui.dispatch(stale);
    assert!(
        ui.node("agenda-confirm").is_some() && ui.model().dock.agenda.notes.len() == 2,
        "An old Delete confirmation removed a different note"
    );
    assert_eq!(read(&path), data);
    press(&mut ui, "agenda-confirm");
    save(&mut ui);
    assert_eq!(
        read(&path)["meeting_notes"],
        json!([data["meeting_notes"][1]])
    );
}

#[test]
fn saved_note_repeat_old_discard_cannot_remove_a_later_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-body", Input::Edit("First".into())));
    press(&mut ui, "agenda-cancel");
    let Control::Button { action, .. } = &ui.node("note-discard").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    press(&mut ui, "note-keep-editing");
    assert!(ui.input("agenda-body", Input::Edit("Later".into())));
    press(&mut ui, "agenda-cancel");
    ui.dispatch(stale);
    assert!(
        ui.node("note-keep-editing").is_some(),
        "An earlier discard prompt destroyed later edits"
    );
    press(&mut ui, "note-keep-editing");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control,Control::Editor {value,..} if value=="Later")
    );
    assert_eq!(read(&path), data);
}

#[test]
fn saved_note_followup_sync_conflict_preserves_local_revisions_and_a_new_unsaved_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_notes"] = json!([
        {"id":"other","title":"Plan","body":"Sibling","created_at":1,"updated_at":2},
        {"id":"april","title":"Plan","body":"Six trees","created_at":3,"updated_at":4}
    ]);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, true);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-notes");
    assert!(ui.input("agenda-list", Input::Down));
    press(&mut ui, "agenda-list");
    press(&mut ui, "note-edit");
    assert!(ui.input("agenda-body", Input::Edit("First revision".into())));
    press(&mut ui, "agenda-save");
    save(&mut ui);
    let first = read(&path);
    let mut peer = first.clone();
    peer["meeting_notes"][1]["body"] = json!("Remote edit");
    fs::write(&path, peer.to_string()).unwrap();
    assert!(ui.input("agenda-body", Input::Edit("Second revision".into())));
    press(&mut ui, "agenda-save");
    save(&mut ui);
    assert!(ui.node("note-sync-warning").is_some());
    assert!(ui.node("note-save-status").is_none());
    assert_eq!(read(&path), peer);
    assert!(ui.input("agenda-body", Input::Edit("Third draft".into())));
    fs::write(&path, first.to_string()).unwrap();
    press(&mut ui, "retry-save");
    save(&mut ui);
    let retried = read(&path);
    assert_eq!(retried["meeting_notes"][1]["body"], "Second revision");
    assert_eq!(retried["meeting_notes"][0], data["meeting_notes"][0]);
    assert!(ui.node("note-sync-warning").is_none());
    assert!(ui.node("note-save-status").is_none());
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control,Control::Editor {value,..} if value=="Third draft")
    );
    press(&mut ui, "agenda-cancel");
    press(&mut ui, "note-discard");
    assert_eq!(ui.take_focus(), Some("note-content"));
    let Control::Document { text, .. } = &ui.node("note-content").unwrap().control else {
        panic!()
    };
    assert_eq!(text.text(), "Second revision");
    assert_eq!(read(&path), retried);
}
