use super::*;
use crate::meeting_actions::{Failure, Host};
use bruhs_models::{
    logic::meeting_actions::{Action, Checkpoint},
    LocalFocus, LocalFocusObservation, Meeting, SummaryGenerationRequest,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

#[derive(Default)]
struct Owner {
    path: PathBuf,
    calls: Mutex<Vec<String>>,
    decisions: Vec<String>,
    fail: AtomicBool,
    replace: AtomicBool,
    foreign: Option<SummaryGenerationRequest>,
}
impl Owner {
    fn record(&self, meeting: &Meeting, name: &str) {
        assert_eq!(meeting.id, "april");
        assert_eq!(meeting.started_at_ms, 1.);
        assert!(meeting.audio_path.is_none());
        self.calls.lock().unwrap().push(name.into());
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}
impl Host for Owner {
    fn delete_recording(&self, m: &Meeting) -> Result<(), &'static str> {
        self.record(m, "delete");
        if self.fail.load(Ordering::SeqCst) {
            return Err("Delete refused.");
        }
        if self.replace.load(Ordering::SeqCst) {
            let mut changed = read(&self.path);
            changed["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(777);
            fs::write(&self.path, changed.to_string()).unwrap();
        }
        Ok(())
    }
    fn local_focus(&self, m: &Meeting) -> Result<Vec<LocalFocusObservation>, &'static str> {
        self.record(m, "focus");
        Ok((1..=12)
            .rev()
            .map(|i| LocalFocusObservation {
                id: i.to_string(),
                meeting_id: if self.fail.load(Ordering::SeqCst) {
                    "may".into()
                } else {
                    m.id.clone()
                },
                observed_at_ms: i,
                focus: LocalFocus::Available {
                    app_name: format!("Orchard {i}."),
                    bundle_id: Some("private.id".into()),
                },
            })
            .collect())
    }
    fn chat(&self, m: &Meeting) -> Result<Meeting, &'static str> {
        self.record(m, "chat");
        if self.fail.load(Ordering::SeqCst) {
            return Err("Not connected.");
        }
        let mut updated = m.clone();
        updated.thread_id = Some("bound".into());
        updated.updated_at += 1;
        Ok(updated)
    }
    fn pending(&self, m: &Meeting) -> Result<Option<SummaryGenerationRequest>, &'static str> {
        self.record(m, "check");
        Ok(self.foreign.clone())
    }
    fn perform(
        &self,
        m: &Meeting,
        action: Action,
        c: &Checkpoint,
        model: Option<String>,
    ) -> Result<Meeting, Failure> {
        let mut data = read(&self.path);
        if self.foreign.is_none() {
            assert_eq!(data["meeting_actions"]["april"], json!(c));
        } else {
            assert!(data["meeting_actions"]["april"].is_null());
        }
        let mut updated = m.clone();
        updated.updated_at += 1;
        match action {
            Action::Generate { extract, replace } => {
                assert_eq!(model.as_deref(), Some("fixture-summary"));
                assert_eq!(extract, !m.skip_observations);
                let request = c.generation.as_ref().unwrap();
                assert_eq!(request.extract_observations, extract);
                assert_eq!(request.replace_observations, replace);
                self.record(m, if replace { "replace" } else { "generate" });
            }
            Action::LoadLatest => self.record(m, "get"),
            Action::CancelGeneration => {
                self.record(m, "cancel");
                assert!(c.generation.is_some());
                if let Some(foreign) = &self.foreign {
                    assert_eq!(c.generation.as_ref(), Some(foreign));
                }
            }
            Action::SetSkip(skip) => {
                self.record(m, "skip");
                updated.skip_observations = skip;
            }
        }
        if self.fail.load(Ordering::SeqCst) {
            return Err(Failure {
                expected: None,
                message: "Interrupted.",
            });
        }
        if self.replace.load(Ordering::SeqCst) {
            data["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(9999);
            fs::write(&self.path, data.to_string()).unwrap();
        }
        if matches!(action, Action::Generate { .. } | Action::LoadLatest) {
            updated.summary=Some(serde_json::from_value(json!({"tldr":"Water the orchard","topics":[],"decisions":self.decisions,"action_items":[]})).unwrap());
        }
        Ok(updated)
    }
}

fn setup(dir: &Path) -> Owner {
    let path = fixture(dir);
    setup_recordings(&path);
    let mut data = read(&path);
    data["meeting_cache"]["records"]["april"]["audio_path"] = json!("hidden");
    data["meeting_cache"]["records"]["april"]["future"] = json!(11);
    data["meeting_prefs"] = json!({"personality":{"extract_observations":true}});
    data["task_models"] = json!({"summary":"fixture-summary"});
    fs::write(&path, data.to_string()).unwrap();
    Owner {
        path,
        ..Default::default()
    }
}

fn open_detail(dir: &Path, owner: &Arc<Owner>, sent: &Sent) -> Session<Sidebar> {
    let mut ui = launch_with(dir, &owner.path, None, sent, |app| {
        app.dock.library.source = Some(owner.path.clone());
        app.dock.library.writable = true;
        app.dock.library.meeting_host = Some(owner.clone());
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
    step(&mut ui);
    if ui.node("meeting-unresolved").is_none() || ui.node("meeting-load").is_some() {
        step(&mut ui);
    }
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    ui
}
#[test]
fn meeting_owner_preserves_drafts_opens_only_confirmed_chats_and_never_sends() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let sent = Sent::default();
    let mut ui = open_detail(dir.path(), &owner, &sent);
    let previous = ui.model().current.clone();
    let draft = ui.model().threads[&previous].draft.clone();
    let count = ui.model().threads.len();
    owner.fail.store(true, Ordering::SeqCst);
    press(&mut ui, "meeting-chat");
    assert!(!ui.input("meeting-chat", Input::Activate));
    step(&mut ui);
    assert_eq!(ui.model().threads.len(), count);
    assert_eq!(
        ui.node("meeting-message").unwrap().control.name(),
        "Not connected."
    );
    owner.fail.store(false, Ordering::SeqCst);
    press(&mut ui, "meeting-chat");
    step(&mut ui);
    assert_eq!(ui.take_focus(), Some("draft"));
    let thread = &ui.model().threads[&ui.model().current];
    assert_eq!(thread.title, "Planning");
    assert!(thread.draft.is_empty());
    assert!(thread.project.is_none());
    assert_eq!(ui.model().threads[&previous].draft, draft);
    assert_eq!(ui.model().threads.len(), count + 1);
    assert_eq!(owner.calls(), ["focus", "chat", "chat"]);
    assert!(sent.borrow().is_empty());
    save(&mut ui);
    let current = ui.model().current.clone();
    drop(ui);
    let saved = read(&owner.path);
    assert_eq!(
        saved["meeting_cache"]["records"]["april"]["thread_id"],
        "bound"
    );
    let ui = window(dir.path(), &owner.path).unwrap();
    assert_eq!(ui.model().threads[&current].title, "Planning");
}

#[test]
fn meeting_owner_restart_checks_or_cancels_the_same_request_without_replay() {
    for cancel in [true, false] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let owner = Arc::new(setup(dir.path()));
        let mut ui = open_detail(dir.path(), &owner, &Sent::default());
        owner.fail.store(true, Ordering::SeqCst);
        press(&mut ui, "meeting-generate");
        assert!(ui.node("meeting-generate").is_none());
        step(&mut ui);
        assert!(ui.node("meeting-unresolved").is_some());
        let intent = read(&owner.path)["meeting_actions"]["april"].clone();
        assert!(intent["token"].is_string());
        drop(ui);
        let mut ui = open_detail(dir.path(), &owner, &Sent::default());
        assert!(ui.node("meeting-generate").is_none());
        assert!(ui.node("meeting-focus-error").is_some());
        assert!(ui.node("meeting-focus-history").is_none());
        press(&mut ui, "meeting-load");
        step(&mut ui);
        assert_eq!(read(&owner.path)["meeting_actions"]["april"], intent);
        owner.fail.store(false, Ordering::SeqCst);
        press(
            &mut ui,
            if cancel {
                "meeting-cancel-generation"
            } else {
                "meeting-load"
            },
        );
        step(&mut ui);
        assert!(ui.node("meeting-unresolved").is_none());
        assert_eq!(
            owner.calls(),
            [
                "focus",
                "generate",
                "focus",
                "get",
                if cancel { "cancel" } else { "get" }
            ]
        );
        let saved = read(&owner.path);
        assert_eq!(saved["meeting_actions"], json!({}));
        assert_eq!(
            saved["meeting_cache"]["records"]["april"]["summary"].is_null(),
            cancel
        );
        assert_eq!(
            saved["meeting_cache"]["records"]["april"]["audio_path"],
            "hidden"
        );
        assert_eq!(saved["meeting_cache"]["records"]["april"]["future"], 11);
    }
}

#[test]
fn meeting_owner_verifies_focus_rows_and_updates_extraction_without_replacing_the_recording() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let Control::Document { text, .. } = &ui.node("meeting-focus-history").unwrap().control else {
        panic!()
    };
    let view = text.text();
    assert!(view.contains("Latest 10 of 12"));
    assert!(
        view.contains("Orchard 12.")
            && !view.contains("Orchard 2.")
            && !view.contains("private.id")
    );
    ui.resize(390., 560.);
    for key in ["meeting-generate", "meeting-extract", "meeting-skip"] {
        if key != "meeting-generate" {
            press(&mut ui, "meeting-more");
            assert_eq!(ui.take_focus(), Some("meeting-check"));
        }
        press(&mut ui, key);
        step(&mut ui);
    }
    let Control::Document { text, .. } = &ui.node("meeting-summary").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Water the orchard"));
    press(&mut ui, "meeting-more");
    assert!(ui.node("meeting-extract").is_none());
    press(&mut ui, "meeting-generate");
    step(&mut ui);
    let data = read(&owner.path);
    assert_eq!(
        data["meeting_cache"]["records"]["april"]["skip_observations"],
        true
    );
    assert_eq!(
        owner.calls(),
        ["focus", "generate", "replace", "skip", "generate"]
    );
}

#[test]
fn meeting_owner_rejects_replacements_before_contact_and_before_result_commit() {
    for early in [true, false] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let owner = Arc::new(setup(dir.path()));
        let mut ui = open_detail(dir.path(), &owner, &Sent::default());
        press(&mut ui, "meeting-generate");
        if early {
            let mut data = read(&owner.path);
            data["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(9999);
            fs::write(&owner.path, data.to_string()).unwrap();
        } else {
            owner.replace.store(true, Ordering::SeqCst);
        }
        step(&mut ui);
        assert_eq!(owner.calls().len(), if early { 1 } else { 2 });
        let saved = read(&owner.path);
        assert_eq!(
            saved["meeting_cache"]["records"]["april"]["started_at_ms"],
            9999
        );
        assert!(saved["meeting_cache"]["records"]["april"]["summary"].is_null());
        assert_eq!(saved["meeting_actions"]["april"].is_null(), early);
    }
}

#[test]
fn meeting_owner_foreign_generation_only_cancels_after_explicit_confirmation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(Owner {
        foreign: Some(SummaryGenerationRequest {
            request_id: "foreign-review".into(),
            ..SummaryGenerationRequest::new("april".into(), true, false)
        }),
        ..setup(dir.path())
    });
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let initial = fs::read(&owner.path).unwrap();
    press(&mut ui, "meeting-more");
    press(&mut ui, "meeting-check");
    step(&mut ui);
    assert!(
        ui.node("meeting-generate").is_none(),
        "Unresolved server request with a non-UUID token was ignored"
    );
    assert_eq!(initial, fs::read(&owner.path).unwrap());
    assert_eq!(owner.calls(), ["focus", "check"]);
    press(&mut ui, "meeting-cancel-generation");
    step(&mut ui);
    assert_eq!(owner.calls(), ["focus", "check", "cancel"]);
    assert!(ui.node("meeting-generate").is_some());
}

#[test]
fn meeting_owner_late_chat_cannot_navigate_after_reopening_the_same_history_row() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let initial = ui.model().current.clone();
    press(&mut ui, "meeting-chat");
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    press(&mut ui, "meeting-summary-close");
    press(&mut ui, "meeting-history");
    step(&mut ui);
    step(&mut ui);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
    step(&mut ui);
    step(&mut ui);
    assert!(ui.node("meeting-summary").is_some());
    assert_eq!(ui.model().current, initial);
    assert_eq!(
        read(&owner.path)["meeting_cache"]["records"]["april"]["thread_id"],
        "bound"
    );
}

#[test]
fn meeting_owner_read_only_workspace_never_loads_context_or_exposes_mutations() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = launch_with(dir.path(), &owner.path, None, &Sent::default(), |app| {
        app.dock.library.source = Some(owner.path.clone());
        app.dock.library.writable = false;
        app.dock.library.meeting_host = Some(owner.clone());
    })
    .unwrap();
    ui.take_requests();
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(3)));
    step(&mut ui);
    press(&mut ui, "meeting-history");
    for key in [
        "meeting-generate",
        "meeting-chat",
        "meeting-more",
        "meeting-local-focus-toggle",
    ] {
        assert!(ui.node(key).is_none());
    }
    assert!(ui.take_requests().is_empty());
    assert!(owner.calls().is_empty());
}

#[test]
fn meeting_owner_bounds_summary_preview_and_checks_identity_again_before_full_transcript() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut data = read(&owner.path);
    data["meeting_cache"]["transcripts"] = json!({"april":[{"id":"opening","meeting_id":"april","text":"🍊".repeat(12_000),"partial":false,"start_ms":100,"end_ms":200,"confidence":0.9}]});
    fs::write(&owner.path, data.to_string()).unwrap();
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let Control::Document { text, .. } = &ui.node("meeting-transcript-preview").unwrap().control
    else {
        panic!()
    };
    assert!(
        text.byte_len() <= 8192,
        "Summary rendered the entire large transcript a second time"
    );
    data["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(333);
    fs::write(&owner.path, data.to_string()).unwrap();
    press(&mut ui, "meeting-open-transcript");
    step(&mut ui);
    assert!(ui.node("meeting-transcript-error").is_some());
    assert!(ui.node("meeting-transcript").is_none());
}

#[test]
fn meeting_owner_failed_intent_commit_sends_nothing_until_explicit_retry() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let initial = fs::read(&owner.path).unwrap();
    let lock = bruhs_os::state_file::acquire_lock(&owner.path).unwrap();
    press(&mut ui, "meeting-generate");
    step(&mut ui);
    drop(lock);
    assert_eq!(owner.calls(), ["focus"]);
    assert_eq!(fs::read(&owner.path).unwrap(), initial);
    assert!(ui.take_requests().is_empty());
    assert!(ui
        .node("meeting-message")
        .unwrap()
        .control
        .name()
        .contains("Nothing was sent"));
    press(&mut ui, "meeting-generate");
    step(&mut ui);
    assert_eq!(owner.calls(), ["focus", "generate"]);
}

#[test]
fn meeting_owner_invalid_checkpoint_and_changed_opt_out_never_generate() {
    for changed in [false, true] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let owner = Arc::new(setup(dir.path()));
        let mut data = read(&owner.path);
        if !changed {
            data["meeting_actions"] =
                json!({"april":{"token":"invalid","minimum_version":1,"expected":null}});
            fs::write(&owner.path, data.to_string()).unwrap();
        }
        let mut ui = open_detail(dir.path(), &owner, &Sent::default());
        if changed {
            press(&mut ui, "meeting-generate");
            data["meeting_prefs"]["personality"]["extract_observations"] = json!(false);
            fs::write(&owner.path, data.to_string()).unwrap();
            step(&mut ui);
        } else {
            assert!(ui.node("meeting-unresolved").is_some());
            assert!(ui.node("meeting-generate").is_none());
            assert!(ui.node("meeting-cancel-generation").is_none());
        }
        assert!(owner.calls().iter().all(|s| s == "focus"));
        assert_eq!(read(&owner.path), data);
    }
}

#[test]
fn meeting_owner_late_chat_respects_command_palette_focus() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let old = ui.model().current.clone();
    press(&mut ui, "meeting-chat");
    let request = ui.take_requests().pop().unwrap();
    assert!(ui.shortcut(
        peel::Shortcut::character('k', false, false),
        Some("meeting-summary")
    ));
    assert!(ui.node("command-query").is_some());
    assert!(ui.complete(request.run().unwrap()));
    assert_eq!(
        ui.model().current,
        old,
        "Delayed chat changed the current thread behind the command palette"
    );
    assert!(ui.node("command-query").is_some());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("meeting-summary").is_some());
}

#[test]
fn meeting_owner_stale_failure_cannot_replace_a_reloaded_history_entry() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    press(&mut ui, "meeting-chat");
    let request = ui.take_requests().pop().unwrap();
    press(&mut ui, "meeting-summary-close");
    let mut data = read(&owner.path);
    data["meeting_cache"]["records"]["april"]["title"] = json!("Latest title");
    fs::write(&owner.path, data.to_string()).unwrap();
    press(&mut ui, "meeting-history-reload");
    step(&mut ui);
    assert!(ui.complete(request.run().unwrap()));
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert!(ui.input("meeting-history", Input::Open(rows.items()[1].id)));
    let Control::Document { text, .. } = &ui.node("meeting-summary").unwrap().control else {
        panic!()
    };
    assert!(
        text.text().contains("Latest title"),
        "Old action restored an out-of-date meeting after reload"
    );
}

#[test]
fn meeting_owner_decision_timestamp_reveals_only_an_unambiguous_final_excerpt() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut data = read(&owner.path);
    let cache = &mut data["meeting_cache"];
    cache["records"]["april"]["summary"] = json!({"tldr":"Watering plan","decisions":["water this field on Friday","Three tiny words","Shared plan for today","This proposal is provisional"],"action_items":[],"topics":[]});
    cache["transcripts"] = json!({"april":[
        {"id":"intro","meeting_id":"april","text":"Shared plan for today. Three tiny words.","partial":false,"start_ms":100,"end_ms":200,"confidence":0.9},
        {"id":"tentative","meeting_id":"april","text":"This proposal is provisional","partial":true,"start_ms":500,"end_ms":600,"confidence":0.9},
        {"id":"decision","meeting_id":"april","text":"Shared plan for today. 🍊 Water this field on Friday.","partial":false,"start_ms":65000,"end_ms":66000,"confidence":0.9}
    ]});
    fs::write(&owner.path, data.to_string()).unwrap();
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let Control::List { rows, .. } = &ui
        .node("meeting-decision-sources")
        .expect("Summary decisions have no timestamp links to their transcript")
        .control
    else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    assert!(rows.items()[0].label.contains("1:05"));
    press(&mut ui, "meeting-decision-sources");
    step(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-transcript"));
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert_eq!(
        text.text()
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect::<String>(),
        "Water this field on Friday"
    );
    press(&mut ui, "meeting-summary-tab");
    assert_eq!(ui.take_focus(), Some("meeting-decision-sources"));
    assert_eq!(read(&owner.path), data);
}

#[test]
fn meeting_owner_return_to_summary_finds_a_new_decision_generated_during_transcript_review() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(Owner {
        decisions: vec!["Water this field on Friday".into()],
        ..setup(dir.path())
    });
    let mut data = read(&owner.path);
    data["meeting_cache"]["transcripts"] = json!({"april":[{"id":"decision","meeting_id":"april","text":"Water this field on Friday.","partial":false,"start_ms":65000,"end_ms":66000,"confidence":0.9}]});
    fs::write(&owner.path, data.to_string()).unwrap();
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    press(&mut ui, "meeting-generate");
    let generate = ui.take_requests().pop().unwrap();
    press(&mut ui, "meeting-transcript-tab");
    step(&mut ui);
    assert!(ui.node("meeting-transcript").is_some());
    assert!(ui.complete(generate.run().unwrap()));
    assert!(ui.node("meeting-transcript").is_some());
    press(&mut ui, "meeting-summary-tab");
    for job in ui.take_requests() {
        assert!(ui.complete(job.run().unwrap()));
    }
    assert!(
        ui.node("meeting-decision-sources").is_some(),
        "A completed summary lost its timestamp while reading the transcript"
    );
}

#[test]
fn meeting_owner_delete_requires_confirmation_and_escape_restores_the_recording() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let before = read(&owner.path);
    let calls = owner.calls();
    assert!(ui.node("meeting-delete").is_none());
    press(&mut ui, "meeting-more");
    assert!(
        ui.input("meeting-delete", Input::Activate),
        "More actions omitted Delete meeting"
    );
    assert_eq!(ui.take_focus(), Some("meeting-delete-cancel"));
    assert!(ui.node("meeting-delete-confirm").is_some());
    assert!(!ui.input("meeting-generate", Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("meeting-delete-cancel", Input::Cancel));
    assert!(ui.node("meeting-delete-confirm").is_none());
    assert_eq!(ui.take_focus(), Some("meeting-delete"));
    assert_eq!(owner.calls(), calls);
    assert_eq!(read(&owner.path), before);
}

#[test]
fn meeting_owner_delete_refusal_preserves_the_workspace_then_success_cleans_only_derived_records() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut data = read(&owner.path);
    let cache = &mut data["meeting_cache"];
    cache["transcripts"] = json!({"april":[],"may":[]});
    cache["fragments"] = json!({"april":[],"may":[]});
    data["meeting_folders"][0]["items"] =
        json!([{"kind":"meeting","id":"april"},{"kind":"meeting","id":"may","extra":123}]);
    data["meeting_folders"][0]["future"] = json!(true);
    data["meeting_notes"] = json!([{"id":"note","title":"Stay","body":"Keep","recording_id":"april","created_at":1,"updated_at":1}]);
    data["work_items"] = json!([{"id":"task","title":"Keep task","status":"todo","priority":"low","updated_at":1,"source":{"kind":"meeting","meeting_id":"april","title":"Planning"}}]);
    data["people_cache"] = json!({"records":[{"id":"aa","future":42,"observations":[{"at_meeting_id":"april","text":"gone"},{"at_meeting_id":"may","text":"keep","future":42}]}]});
    fs::write(&owner.path, data.to_string()).unwrap();
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    let before = read(&owner.path);
    owner.fail.store(true, Ordering::SeqCst);
    press(&mut ui, "meeting-more");
    press(&mut ui, "meeting-delete");
    press(&mut ui, "meeting-delete-confirm");
    assert!(!ui.input("meeting-delete-confirm", Input::Activate));
    step(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-delete"));
    assert_eq!(before, read(&owner.path));
    assert!(ui.node("meeting-summary").is_some());
    owner.fail.store(false, Ordering::SeqCst);
    ui.resize(390., 490.);
    press(&mut ui, "meeting-delete");
    press(&mut ui, "meeting-delete-confirm");
    step(&mut ui);
    for _ in 0..4 {
        for job in ui.take_requests() {
            assert!(ui.complete(job.run().unwrap()));
        }
    }
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    assert!(ui.node("meeting-summary").is_none());
    let saved = read(&owner.path);
    for slot in ["records", "transcripts", "fragments"] {
        assert!(saved["meeting_cache"][slot].get("april").is_none());
        assert_eq!(
            saved["meeting_cache"][slot]["may"],
            before["meeting_cache"][slot]["may"]
        );
    }
    for slot in ["meeting_notes", "work_items"] {
        assert_eq!(saved[slot], before[slot]);
    }
    assert_eq!(
        saved["people_cache"]["records"][0]["observations"],
        json!([{"at_meeting_id":"may","text":"keep","future":42}])
    );
    assert_eq!(saved["people_cache"]["records"][0]["future"], 42);
    assert_eq!(saved["meeting_cache"]["future"], "untouched");
    assert_eq!(saved["meeting_folders"][0]["future"], true);
    assert_eq!(
        saved["meeting_folders"][0]["items"],
        json!([{"kind":"meeting","id":"may","extra":123}])
    );
    assert_eq!(owner.calls(), ["focus", "delete", "delete"]);
}

#[test]
fn meeting_owner_delete_refuses_replacement_before_dispatch_or_during_commit() {
    for after in [false, true] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let owner = Arc::new(setup(dir.path()));
        let mut ui = open_detail(dir.path(), &owner, &Sent::default());
        press(&mut ui, "meeting-more");
        press(&mut ui, "meeting-delete");
        if after {
            owner.replace.store(true, Ordering::SeqCst);
        } else {
            let mut changed = read(&owner.path);
            changed["meeting_cache"]["records"]["april"]["started_at_ms"] = json!(777);
            fs::write(&owner.path, changed.to_string()).unwrap();
        }
        press(&mut ui, "meeting-delete-confirm");
        step(&mut ui);
        assert_eq!(ui.take_focus(), Some("meeting-delete"));
        assert_eq!(owner.calls().len(), if after { 2 } else { 1 });
        assert_eq!(
            read(&owner.path)["meeting_cache"]["records"]["april"]["started_at_ms"],
            777
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn meeting_history_distinguishes_same_title_recordings_without_opening_them() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut data = read(&path);
    let april = &mut data["meeting_cache"]["records"]["april"];
    april["thread_id"] = json!("private-id");
    april["ended_at_ms"] = json!(1800001);
    april["summary"] = json!({"tldr":"Water the orchard. Hidden sentence.","topics":[],"decisions":[],"action_items":[{"text":"Buy seeds"}]});
    data["meeting_cache"]["records"]["may"]["status"] = json!("failed");
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = saved_meetings(dir.path(), &path, false);
    press(&mut ui, "meeting-summary-close");
    let list = ui.node("meeting-history").unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!()
    };
    let a = rows.items()[1].display_text(" ");
    let other = rows.items()[0].display_text(" ");
    assert!(
        a.contains("Water the orchard.") && !a.contains("Hidden sentence."),
        "The meeting list omits the summary preview"
    );
    assert!(
        a.contains("Ended")
            && a.contains("30m 0s")
            && a.contains("1 action item")
            && a.contains("has a chat"),
        "{a}"
    );
    assert!(!a.contains("private-id"));
    assert!(other.contains("Failed") && !other.contains("orchard"));
    assert_eq!(rows.items()[0].label, rows.items()[1].label);
    assert_eq!(list.selected, Some(rows.items()[1].id));
    assert_eq!(read(&path), data);
}

#[cfg(target_os = "macos")]
#[test]
fn meeting_history_updates_the_original_row_after_generating_a_summary() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = Arc::new(setup(dir.path()));
    let mut ui = open_detail(dir.path(), &owner, &Sent::default());
    press(&mut ui, "meeting-generate");
    step(&mut ui);
    assert_eq!(owner.calls(), ["focus", "generate"]);
    press(&mut ui, "meeting-summary-close");
    let list = ui.node("meeting-history").unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!()
    };
    assert!(
        rows.items()[1]
            .display_text(" ")
            .contains("Water the orchard"),
        "Returning to the meeting list lost the newly saved summary"
    );
    assert!(!rows.items()[0]
        .display_text(" ")
        .contains("Water the orchard"));
    assert_eq!(list.selected, Some(rows.items()[1].id));
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    assert_eq!(owner.calls(), ["focus", "generate"]);
}

#[cfg(target_os = "macos")]
#[test]
fn compact_meeting_header_keeps_threads_clear_of_window_buttons_and_returns_to_the_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    setup_recordings(&path);
    let mut ui = saved_meetings(dir.path(), &path, true);
    let current = ui.model().current.clone();
    let key = ui.model().threads[&current].key;
    let draft = ui.model().threads[&current].draft.clone();
    press(&mut ui, "meeting-summary-close");
    for (width, full) in [
        (390., false),
        (354., false),
        (320., false),
        (540., false),
        (390., true),
        (390., false),
    ] {
        ui.resize_window(width, 570., full);
        let back = ui.node("back").unwrap();
        let Control::Button { icon, .. } = &back.control else {
            panic!()
        };
        let rect = back.bounds;
        assert!(
            icon.is_some() || rect.width >= 82.,
            "Threads is drawn in a clipped compact button at {width} points: {rect:?}"
        );
        assert!(
            full || rect.x >= 88.,
            "Threads crosses the window controls: {rect:?}"
        );
        assert!(rect.width >= 28. && rect.height >= 24.);
        assert_eq!(back.control.name(), "Threads");
        if width >= 540. || full {
            assert!(icon.is_none());
        }
        let heading = ui.node("agenda-heading-page").unwrap().bounds;
        let new = ui.node("agenda-new").unwrap().bounds;
        assert!(heading.x >= rect.x + rect.width && heading.width >= 60.);
        assert!(new.x >= heading.x + heading.width && new.x + new.width <= width);
        assert!(new.width >= 78., "New note clipped: {new:?}");
    }
    assert!(ui.input("back", Input::Activate));
    assert_eq!(ui.node("threads").unwrap().selected, Some(key));
    assert!(ui.input("threads", Input::Open(key)));
    assert_eq!(ui.model().current, current);
    assert_eq!(ui.model().threads[&current].draft, draft);
}
