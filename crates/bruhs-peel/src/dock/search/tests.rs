use super::*;
use bruhs_models::{
    CaptureKind, CaptureRecord, FinanceAccount, Habit, InboxConversation, InboxMessage,
    InboxSource, KnowledgeDocument, LifeContext, MeetingNote, PersonProfile, SourceClip,
};
use peel::{Control, Input, Session, Shortcut};
use serde_json::json;
use std::{fs, path::Path};

fn start(path: &Path) -> Session<Sidebar> {
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.to_owned());
    let mut ui = Session::new(app, 390., 780.);
    ui.take_requests();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(10)));
    assert_eq!(ui.take_focus(), Some(QUERY));
    ui
}

fn complete(ui: &mut Session<Sidebar>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

fn saved(path: &Path) -> Vec<u8> {
    let mut message = InboxConversation::new(InboxSource::Import, "Roadmap", Vec::new(), 2);
    message
        .messages
        .push(InboxMessage::incoming("Sam", "Team outing", 2));
    let mut life = LifeContext::default();
    life.finance
        .accounts
        .push(FinanceAccount::manual("Allowance", 9001, 1));
    life.health.habits.push(Habit::weekly("Stretch", 3));
    let mut linked = CaptureRecord::new(CaptureKind::Note, "Converted", 1).unwrap();
    linked.target_id = Some("other".into());
    let bytes = serde_json::to_vec(&json!({
        "threads":[],
        "credentials":"secrettoken",
        "people_cache":{"records":[PersonProfile::new("Haskell")]},
        "knowledge_documents":[KnowledgeDocument::new("Launch checklist","Confirm delivery",3)],
        "source_clips":[SourceClip::new("Tutorial","https://example.invalid","Meditation",4)],
        "inbox_conversations":[message],
        "captures":[linked,CaptureRecord::new(CaptureKind::Note,"Laundry",1).unwrap(),CaptureRecord::new(CaptureKind::MessageDraft,"Repair estimate",1).unwrap()],
        "life_context":life,
        "meeting_cache":{
            "records":{"m":{"id":"m","title":"Workshop","started_at_ms":1,"status":"ended","audio_path":"hiddenrecording","created_at":1,"updated_at":1}},
            "transcripts":{"m":[{"id":"s","meeting_id":"m","start_ms":1,"end_ms":30,"text":"Escalation policy","confidence":0.9,"partial":false}]}
        }
    })).unwrap();
    fs::write(path, &bytes).unwrap();
    bytes
}

#[test]
fn workspace_search_ranks_typed_local_records_and_never_reads_audio_or_unrelated_fields() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    let catalog = index::read(&path).unwrap();
    for (query, kind) in [
        ("Haskell", Kind::Person),
        ("delivery", Kind::Document),
        ("meditation", Kind::Clip),
        ("Outing", Kind::Conversation),
        ("workshop meeting", Kind::Meeting),
        ("escalation", Kind::Transcript),
        ("stretch", Kind::Health),
        ("allowance", Kind::Finance),
        ("Laundry", Kind::Document),
        ("Repair", Kind::Conversation),
    ] {
        let hits = catalog.index.search(query, 1);
        assert_eq!(
            hits.first().map(|hit| hit.document.kind),
            Some(kind),
            "{query}"
        );
    }
    for hidden in ["secrettoken", "converted", "hiddenrecording", "9001"] {
        assert!(catalog.index.search(hidden, 1).is_empty());
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn workspace_search_opens_typed_documents_clips_people_and_read_only_captures() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    for (query, key, phrase) in [
        ("delivery", "knowledge-detail", "Confirm delivery"),
        ("meditation", "knowledge-detail", "Meditation"),
        ("haskell", "people-profile", "Haskell"),
        ("laundry", "search-detail", "Laundry"),
        ("repair", "search-detail", "Repair estimate"),
        ("outing", "search-detail", "Team outing"),
        ("workshop meeting", "meeting-summary", "Workshop"),
    ] {
        let mut ui = start(&path);
        assert!(ui.input(QUERY, Input::Edit(query.into())));
        complete(&mut ui);
        assert!(ui.input(QUERY, Input::Activate), "{query}");
        if key != "search-detail" {
            complete(&mut ui);
        }
        let Control::Document { text, .. } = &ui.node(key).unwrap().control else {
            panic!()
        };
        assert!(text.text().contains(phrase), "{query}");
        assert!(ui.node("knowledge-edit").is_none());
        if key == "search-detail" {
            assert!(ui.input("search-return", Input::Activate));
            assert_eq!(ui.take_focus(), Some(QUERY));
            assert!(ui.node(LIST).is_some());
        }
        assert!(ui.take_requests().is_empty());
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn workspace_search_suppresses_old_results_after_exit_and_rejects_invalid_sources() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    saved(&path);
    let mut ui = start(&path);
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("search-chat", Input::Activate));
    assert!(ui.shortcut(Shortcut::character('f', true, false), Some("draft")));
    assert!(!ui.complete(stale));
    let doc = KnowledgeDocument::new("Duplicate", "", 1);
    let invalid = json!({"knowledge_documents":[doc,doc]}).to_string();
    fs::write(&path, &invalid).unwrap();
    complete(&mut ui);
    assert!(ui.model().dock.search.pool.failed);
    assert!(ui.input(QUERY, Input::Edit("Duplicate".into())));
    assert!(ui.node(LIST).is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    saved(&path);
    assert!(ui.input("search-refresh", Input::Activate));
    complete(&mut ui);
    assert!(!ui.model().dock.search.pool.failed);
    assert!(ui.input(QUERY, Input::Edit("Laundry".into())));
    assert!(ui.node(LIST).is_some());
    #[cfg(unix)]
    {
        let link = root.path().join("symlink");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(index::read(&link).is_err());
    }
    assert!(index::read(root.path()).is_err());
}

#[test]
fn workspace_search_routes_to_live_records_with_original_edit_permissions() {
    let bytes = serde_json::to_vec(&json!({
        "threads":[{"id":"a","title":"Thread","project_name":"","messages":[{"role":"assistant","content":"Ignored private text","local_only":true},{"role":"assistant","content":"Visible","thinking":"Invisible thought"}]}],
        "projects":[{"id":"p","name":"Workspace"}],
        "work_items":[{"id":"t","title":"Task","project_id":"p","description":"External review","priority":"none","status":"todo","updated_at":1}],
        "calendar_events":[{"id":"e","title":"Lunch","start_at":"2026-06-01T11:00:00","end_at":"2026-06-01T12:00:00","all_day":false}],
        "google_events":[{"id":"g","title":"Invitation","attendees":[{"email":"work@example.invalid","display_name":"Camille"}],"start_at_ms":1800000000000_i64,"end_at_ms":1800003600000_i64,"all_day":false,"created_at":1,"updated_at":1}],
        "meeting_notes":[MeetingNote::new("Meeting".into(),"Agreements".into(),1).unwrap()]
    })).unwrap();
    let mut app = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
    let search = pool::Projection::new(&app).build();
    for query in ["private", "invisible"] {
        assert!(search.search(query, 1).is_empty());
    }
    app.visible = true;
    let mut ui = Session::new(app, 1280., 760.);
    for (query, key) in [
        ("workspace", "task-new"),
        ("external review", "task-detail-title"),
        ("agreements", "agenda-title"),
        ("Lunch", "agenda-title"),
        ("Camille", "agenda-cancel"),
    ] {
        assert!(
            ui.shortcut(Shortcut::character('f', true, false), None),
            "{query}"
        );
        assert!(ui.input(QUERY, Input::Edit(query.into())));
        assert!(ui.input(QUERY, Input::Activate), "{query}");
        assert_eq!(ui.take_focus(), Some(key), "{query}");
        if key.starts_with("agenda-") {
            assert_eq!(ui.node("agenda-save").is_none(), query == "Camille");
            assert!(!ui.shortcut(Shortcut::character('f', true, false), Some(key)));
            assert!(ui.input("agenda-cancel", Input::Activate));
        }
    }
}

#[test]
fn workspace_search_keeps_an_open_scheduling_link_while_saved_hits_arrive() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    saved(&path);
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path);
    Arc::make_mut(&mut app.dock.agenda.preferences)
        .links
        .push(bruhs_models::SchedulingLink::new("Delivery slot", 30));
    let mut ui = Session::new(app, 1280., 760.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character('f', true, false), Some("draft")));
    assert!(ui.input(QUERY, Input::Edit("delivery".into())));
    assert!(ui.input(QUERY, Input::Activate));
    assert_eq!(ui.take_focus(), Some("search-return"));
    complete(&mut ui);
    assert!(ui.node("search-detail").is_some());
    assert!(ui.input("search-return", Input::Activate));
    assert_eq!(ui.model().dock.search.rows.items().len(), 2);
    assert_eq!(ui.take_focus(), Some(QUERY));
}

#[test]
#[ignore = "manual large synthetic workspace timings"]
fn workspace_search_latency() {
    use std::time::Instant;
    let threads = (0..400).map(|n| {
        let messages = (0..16).map(|m| {
            let body = if n == 211 && m == 15 {
                "orchard-sentinel".into()
            } else {
                "The route crosses scenic terrain and small villages. ".repeat(40)
            };
            json!({"role":"assistant","content":body})
        }).collect::<Vec<_>>();
        json!({"id":format!("thread{n}"),"title":format!("Report {n}"),"project_name":"","messages":messages})
    }).collect::<Vec<_>>();
    let bytes = serde_json::to_vec(&json!({"threads":threads})).unwrap();
    let app = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
    let mut ui = Session::new(app, 1280., 780.);
    ui.take_requests();
    for (key, query, results) in [
        (Shortcut::character('f', true, false), QUERY, LIST),
        (
            Shortcut::character('k', false, false),
            "command-query",
            "command-results",
        ),
    ] {
        for _ in 0..3 {
            let now = Instant::now();
            assert!(ui.shortcut(key, Some("draft")));
            let opening = now.elapsed();
            let mut peak = std::time::Duration::ZERO;
            for text in ["orchard", "orchard-sentinel"] {
                let start = Instant::now();
                assert!(ui.input(query, Input::Edit(text.into())));
                peak = peak.max(start.elapsed());
                loop {
                    let requests = ui.take_requests();
                    if requests.is_empty() {
                        break;
                    }
                    for job in requests {
                        if let Some(result) = job.run() {
                            let start = Instant::now();
                            ui.complete(result);
                            peak = peak.max(start.elapsed());
                        }
                    }
                }
                assert!(ui.node(results).is_some());
            }
            eprintln!(
                "{query}, {} bytes: open {opening:?}, max UI update {peak:?}, total {:?}",
                bytes.len(),
                now.elapsed()
            );
            assert!(ui.input(query, Input::Cancel));
            if query == QUERY {
                assert!(ui.input(query, Input::Cancel));
            }
        }
    }
}

#[test]
fn workspace_search_opens_the_matching_saved_transcript_by_id() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    let cache = &mut data["meeting_cache"];
    let mut other = cache["records"]["m"].clone();
    other["id"] = json!("other");
    other["started_at_ms"] = json!(2);
    cache["records"]["other"] = other;
    cache["transcripts"]["other"] = json!([{"id":"x","meeting_id":"other","start_ms":1,"end_ms":10,"text":"Wrong meeting","confidence":1.0,"partial":false}]);
    cache["transcripts"]["m"] = json!([
        {"id":"a","meeting_id":"m","start_ms":0,"end_ms":10,"text":"🍊 Opening remarks","confidence":1.0,"partial":false},
        {"id":"b","meeting_id":"m","start_ms":61000,"end_ms":62000,"text":"Escalation policy","confidence":0.9,"partial":false},
        {"id":"c","meeting_id":"m","start_ms":63000,"end_ms":64000,"text":"Provisional remarks","confidence":0.9,"partial":true},
        {"id":"d","meeting_id":"m","start_ms":65000,"end_ms":66000,"text":"Closing remarks","confidence":0.9,"partial":false}
    ]);
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    assert!(
        ui.node("meeting-history-loading").is_some(),
        "transcript result opened an isolated excerpt"
    );
    complete(&mut ui);
    complete(&mut ui);
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let body = text.text();
    assert!(
        body.contains("🍊 Opening remarks")
            && body.contains("Escalation policy")
            && body.contains("Closing remarks")
    );
    for wrong in ["Provisional remarks", "Wrong meeting", "hiddenrecording"] {
        assert!(!body.contains(wrong));
    }
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert_eq!(
        body.chars()
            .skip(range.start)
            .take(range.len())
            .collect::<String>(),
        "Escalation policy"
    );
    assert!(ui.input("meeting-find", Input::Edit("remarks".into())));
    assert!(ui.input("meeting-find-next", Input::Activate));
    assert!(ui.input("meeting-summary-tab", Input::Activate));
    assert!(ui.node("meeting-summary").is_some());
    assert!(ui.input("meeting-summary", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn workspace_search_drops_closed_transcripts_and_rejects_a_replaced_recording() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let original = saved(&path);
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("meeting-summary-close", Input::Activate));
    assert!(!ui.complete(stale));
    assert!(ui.node("meeting-transcript").is_none());
    assert!(ui.input("meeting-history", Input::Activate));
    let mut replacement: serde_json::Value = serde_json::from_slice(&original).unwrap();
    replacement["meeting_cache"]["records"]["m"]["started_at_ms"] = json!(300);
    fs::write(&path, serde_json::to_vec(&replacement).unwrap()).unwrap();
    assert!(ui.input("meeting-transcript-tab", Input::Activate));
    complete(&mut ui);
    assert!(ui.node("meeting-transcript-error").is_some());
    assert!(ui.node("meeting-transcript").is_none());
    fs::write(&path, original).unwrap();
    assert!(ui.input("meeting-transcript-tab", Input::Activate));
    complete(&mut ui);
    assert!(ui.node("meeting-transcript").is_some());
    assert!(ui.input("meeting-find", Input::Edit("Workshop".into())));
    let Control::Document { style, .. } = &ui.node("meeting-transcript").unwrap().control else {
        panic!()
    };
    assert!(style.as_ref().unwrap().search_match.is_none());
}

#[test]
fn saved_meeting_search_creates_a_note_linked_to_the_selected_recording_and_returns_to_it() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    let mut other = data["meeting_cache"]["records"]["m"].clone();
    other["id"] = json!("other");
    other["started_at_ms"] = json!(99);
    data["meeting_cache"]["records"]["other"] = other;
    fs::write(&path, data.to_string()).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path);
    app.dock.library.writable = true;
    let mut ui = Session::new(app, 390., 780.);
    ui.take_requests();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(10)));
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    complete(&mut ui);
    assert!(ui.node("meeting-transcript").is_some());
    assert!(
        ui.input("meeting-new-linked-note", Input::Activate),
        "saved recording cannot start a linked note"
    );
    complete(&mut ui);
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert!(ui.input("agenda-title", Input::Edit("Policy review".into())));
    assert!(ui.input("agenda-body", Input::Edit("Next step 🍊".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    complete(&mut ui);
    let notes = &ui.model().dock.agenda.notes;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].recording_id.as_deref(), Some("m"));
    assert_eq!(notes[0].body, "Next step 🍊");
    assert!(ui.node("meeting-transcript").is_some());
}

#[test]
fn saved_transcript_resolves_speakers_without_moving_the_find_highlight() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    data["meeting_cache"]["records"]["m"]["speakers"] = json!([
        {"id":"them_1","label":"Zoë 🍊","person_id":"private-identifier"}
    ]);
    data["meeting_cache"]["transcripts"]["m"] = json!([
        {"id":"a","meeting_id":"m","speaker_id":"me","start_ms":0,"end_ms":10,"text":"Opening remarks","confidence":0.8,"partial":false},
        {"id":"b","meeting_id":"m","speaker_id":"them_1","start_ms":61000,"end_ms":62000,"text":"Escalation policy","confidence":0.9,"partial":false},
        {"id":"c","meeting_id":"m","speaker_id":"them_2","start_ms":63000,"end_ms":64000,"text":"Closing remarks","confidence":0.9,"partial":false}
    ]);
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    complete(&mut ui);
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let body = text.text();
    assert!(
        body.contains("Zoë 🍊"),
        "saved transcript omitted the speaker’s reviewed label"
    );
    assert!(body.contains("Me") && body.contains("Speaker 2"));
    assert!(!body.contains("private-identifier"));
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert_eq!(
        body.chars()
            .skip(range.start)
            .take(range.len())
            .collect::<String>(),
        "Escalation policy"
    );
    assert!(ui.node("meeting-speakers").is_none());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn workspace_search_transcript_reveals_the_selected_occurrence_even_for_identical_text() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    data["meeting_cache"]["transcripts"]["m"] = json!([
        {"id":"first","meeting_id":"m","start_ms":1000,"end_ms":2000,"text":"🍊 Escalation policy","confidence":1.0,"partial":false},
        {"id":"later","meeting_id":"m","start_ms":65000,"end_ms":66000,"text":"🍊 Escalation policy","confidence":1.0,"partial":false}
    ]);
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    let later = rows.items()[1].clone();
    assert!(ui.input(LIST, Input::Open(later.id)));
    complete(&mut ui);
    complete(&mut ui);
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert!(
        text.text()
            .chars()
            .take(range.start)
            .collect::<String>()
            .ends_with("1:05  "),
        "Selected transcript result jumped to the first repeated phrase"
    );
    assert!(later.detail.as_deref().unwrap().contains("1:05"));
    assert_eq!(ui.take_focus(), Some("meeting-find"));
    assert!(ui.input("meeting-find-previous", Input::Activate));
    assert!(ui.take_announcements().iter().any(|s| s.contains("1 of 2")));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn workspace_search_transcript_refuses_a_reused_id_or_passage_after_indexing() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    for replacement in ["recording", "segment", "timestamp", "wording"] {
        let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
        let mut ui = start(&path);
        assert!(ui.input(QUERY, Input::Edit("escalation".into())));
        complete(&mut ui);
        let cache = &mut data["meeting_cache"];
        match replacement {
            "recording" => cache["records"]["m"]["started_at_ms"] = json!(777),
            "segment" => cache["transcripts"]["m"][0]["id"] = json!("other"),
            "timestamp" => cache["transcripts"]["m"][0]["start_ms"] = json!(2),
            _ => cache["transcripts"]["m"][0]["text"] = json!("Escalation policy changed"),
        }
        fs::write(&path, data.to_string()).unwrap();
        assert!(ui.input(QUERY, Input::Activate));
        complete(&mut ui);
        if ui.node("meeting-transcript-loading").is_some() {
            complete(&mut ui);
        }
        assert!(
            ui.node("meeting-transcript").is_none(),
            "Stale transcript hit opened a replacement passage"
        );
        if replacement == "recording" {
            assert_eq!(ui.take_focus(), Some("meeting-history"));
        } else {
            assert!(ui.node("meeting-transcript-error").is_some());
            assert!(ui.input("meeting-transcript-tab", Input::Activate));
            complete(&mut ui);
            let Control::Document { style, .. } = &ui.node("meeting-transcript").unwrap().control
            else {
                panic!()
            };
            assert!(style.as_ref().unwrap().search_match.is_none());
        }
    }
}

#[test]
fn workspace_search_command_palette_distinguishes_a_second_timestamp_and_keeps_the_draft() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    let mut copy = data["meeting_cache"]["transcripts"]["m"][0].clone();
    copy["id"] = json!("later");
    copy["start_ms"] = json!(90000);
    copy["end_ms"] = json!(91000);
    data["meeting_cache"]["transcripts"]["m"]
        .as_array_mut()
        .unwrap()
        .push(copy);
    fs::write(&path, data.to_string()).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path);
    let mut ui = Session::new(app, 1160., 820.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("Preserve draft".into())));
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("escalation policy".into())));
    complete(&mut ui);
    let Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!()
    };
    let later = rows
        .items()
        .iter()
        .find(|row| {
            row.detail
                .as_deref()
                .is_some_and(|text| text.contains("1:30"))
        })
        .unwrap()
        .id;
    assert!(ui.input("command-results", Input::Open(later)));
    complete(&mut ui);
    complete(&mut ui);
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert!(text
        .text()
        .chars()
        .take(range.start)
        .collect::<String>()
        .ends_with("1:30  "));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Preserve draft"
    );
}

#[test]
fn workspace_search_decision_refetches_unique_evidence_without_a_service_or_writes() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    data["meeting_cache"]["records"]["m"]["summary"] = json!({"tldr":"Decisions about escalation","decisions":["Call the next person"],"action_items":[],"topics":[]});
    data["meeting_cache"]["transcripts"]["m"][0]["text"] = json!("Call the next person in line");
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("workshop meeting".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    complete(&mut ui);
    assert!(ui.node("meeting-decision-sources").is_some());
    assert!(ui.node("meeting-chat").is_none());
    let mut duplicate = data["meeting_cache"]["transcripts"]["m"][0].clone();
    duplicate["id"] = json!("repeated");
    data["meeting_cache"]["transcripts"]["m"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(ui.input("meeting-decision-sources", Input::Activate));
    complete(&mut ui);
    assert!(ui.node("meeting-transcript-error").is_some());
    assert!(ui.node("meeting-transcript").is_none());
    assert!(ui.input("meeting-summary-tab", Input::Activate));
    assert!(ui.node("meeting-decision-sources").is_none());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[cfg(target_os = "macos")]
#[test]
fn workspace_search_schedule_record_opens_calendar_with_current_buffers_and_returns_to_query() {
    let mut app = Sidebar::fixture();
    let mut link = bruhs_models::SchedulingLink::new("Orchard inspections", 45);
    link.enabled = false;
    link.buffer_before_minutes = 12;
    link.buffer_after_minutes = 27;
    Arc::make_mut(&mut app.dock.agenda.preferences)
        .links
        .push(link.clone());
    let mut ui = Session::new(app, 390., 600.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character('f', true, false), Some("draft")));
    assert!(ui.input(QUERY, Input::Edit("Orchard inspections".into())));
    assert!(ui.input(QUERY, Input::Activate));
    assert!(
        ui.model().dock.page == Page::Calendar,
        "Scheduling link stayed in the search excerpt"
    );
    assert_eq!(ui.take_focus(), Some("search-return"));
    let Control::Document { text, .. } = &ui.node("search-detail").unwrap().control else {
        panic!()
    };
    for phrase in [
        "#/book/orchard-inspections",
        "45 minutes",
        "12 minutes",
        "27 minutes",
        "4 hours",
        "30 days",
        "Disabled",
        &link.id,
    ] {
        assert!(text.text().contains(phrase), "{phrase}");
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert!(ui.input(QUERY, Input::Activate));
    assert!(ui.input("record-overview", Input::Activate));
    assert!(ui.node("search-detail").is_none());
    assert!(ui.model().dock.page == Page::Calendar);
    assert_eq!(ui.take_focus(), Some("agenda-new"));
    assert!(ui.model().dock.agenda.preferences.links.contains(&link));
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn workspace_search_life_record_reloads_for_owner_and_keeps_amounts_out_of_the_index() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("Allowance".into())));
    complete(&mut ui);
    assert!(!ui.model().dock.search.hits[0]
        .document
        .body
        .contains("90.01"));
    assert!(ui.input(QUERY, Input::Activate));
    assert!(
        ui.model().dock.page == Page::Life,
        "Account result did not open in Life"
    );
    complete(&mut ui);
    let Control::Document { text, .. } = &ui.node("search-detail").unwrap().control else {
        panic!()
    };
    for phrase in ["Allowance", "Balance", "$90.01 USD", "Updated", "Record ID"] {
        assert!(text.text().contains(phrase), "{phrase}");
    }
    assert!(ui.input("search-return", Input::Activate));
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(ui.input(QUERY, Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert!(!ui.complete(stale));
    assert!(ui.node("search-detail").is_none());
    let mut changed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    changed["life_context"]["finance"]["accounts"][0]["name"] = json!("Another person");
    fs::write(&path, changed.to_string()).unwrap();
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    let Control::Document { text, .. } = &ui.node("search-detail").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("unavailable"));
    assert!(!text.text().contains("90.01"));
    assert!(!text.text().contains("Another person"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert_eq!(fs::read_to_string(&path).unwrap(), changed.to_string());
}

#[cfg(target_os = "macos")]
#[test]
fn workspace_search_palette_habit_opens_health_without_changing_grants_or_chat() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    app.dock.library.writable = true;
    let mut ui = Session::new(app, 1280., 810.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("Unsent".into())));
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Stretch".into())));
    complete(&mut ui);
    assert!(ui.input("command-query", Input::Activate));
    assert!(
        ui.model().dock.page == Page::Life,
        "Habit opened a command preview without its Life details"
    );
    complete(&mut ui);
    assert_eq!(ui.take_focus(), Some("record-overview"));
    let Control::Document { text, .. } = &ui.node("search-detail").unwrap().control else {
        panic!()
    };
    for phrase in [
        "Habit",
        "Stretch",
        "3 days per week",
        "Completed days",
        "Active",
    ] {
        assert!(text.text().contains(phrase), "{phrase}");
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("life-refresh"));
    assert!(ui.node("life-habit").is_some());
    assert!(ui.input("life-chat", Input::Activate));
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="Unsent")
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn workspace_search_life_hides_previous_finances_before_revealing_a_health_record() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    let mut ui = Session::new(app, 1280., 810.);
    ui.take_requests();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(7)));
    complete(&mut ui);
    assert!(ui.input("life-account", Input::Activate));
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("life-account")));
    assert!(ui.input("command-query", Input::Edit("Stretch".into())));
    complete(&mut ui);
    assert!(ui.input("command-query", Input::Activate));
    assert!(
        matches!(peel::App::dialog_backdrop(ui.model()), Some((_, 255))),
        "Health details left previous financial records visible"
    );
    complete(&mut ui);
    assert!(matches!(
        peel::App::dialog_backdrop(ui.model()),
        Some((_, 255))
    ));
    assert!(ui.dismiss_dialog());
    assert!(peel::App::dialog_backdrop(ui.model()).is_none());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[cfg(target_os = "macos")]
#[test]
fn meeting_transcript_result_announces_the_matching_time_and_speaker_for_repeated_words() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data: serde_json::Value = serde_json::from_slice(&saved(&path)).unwrap();
    data["meeting_cache"]["records"]["m"]["speakers"] =
        json!([{"id":"them_1","label":"Taylor 🍊"},{"id":"me","label":"Me"}]);
    data["meeting_cache"]["transcripts"]["m"] = json!([
        {"id":"first","meeting_id":"m","speaker_id":"them_1","start_ms":1000,"end_ms":2000,"text":"🍊 Escalation policy","confidence":1.0,"partial":false},
        {"id":"later","meeting_id":"m","speaker_id":"me","start_ms":65000,"end_ms":66000,"text":"🍊 Escalation policy","confidence":1.0,"partial":false}
    ]);
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    assert!(ui.input(LIST, Input::Open(rows.items()[1].id)));
    complete(&mut ui);
    complete(&mut ui);
    let position = ui
        .node("meeting-find-position")
        .expect("Transcript search omits the matched timestamp and speaker");
    assert_eq!(position.control.name(), "1:05 · Me");
    assert_eq!(ui.take_focus(), Some("meeting-find"));
    let announced = ui.take_announcements();
    assert!(announced
        .iter()
        .any(|s| s.contains("2 of 2") && s.contains("1:05") && s.contains("Me")));
    assert!(ui.input("meeting-find", Input::Activate));
    assert_eq!(
        ui.node("meeting-find-position").unwrap().control.name(),
        "0:01 · Taylor 🍊"
    );
    assert!(ui
        .take_announcements()
        .iter()
        .any(|s| s.contains("1 of 2") && s.contains("0:01")));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[cfg(target_os = "macos")]
#[test]
fn meeting_transcript_explicit_section_jump_clears_the_located_passage() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    complete(&mut ui);
    assert!(ui.input("meeting-transcript-tab", Input::Activate));
    let Control::Document { style, .. } = &ui.node("meeting-transcript").unwrap().control else {
        panic!()
    };
    assert!(
        style.as_ref().unwrap().search_match.is_none(),
        "Jumping to Transcript leaves the old passage selected"
    );
    assert_eq!(ui.take_focus(), Some("meeting-find"));
    assert!(ui.node("meeting-find-position").is_none());
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[cfg(target_os = "macos")]
#[test]
fn meeting_transcript_clear_keeps_the_recording_open_and_its_text_selectable() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = saved(&path);
    let mut ui = start(&path);
    assert!(ui.input(QUERY, Input::Edit("escalation".into())));
    complete(&mut ui);
    assert!(ui.input(QUERY, Input::Activate));
    complete(&mut ui);
    complete(&mut ui);
    assert!(ui.input("meeting-find", Input::Edit("unknown phrase".into())));
    assert_eq!(
        ui.node("meeting-find-count").unwrap().control.name(),
        "No matches"
    );
    assert!(
        ui.input("meeting-find-clear", Input::Activate),
        "Transcript search has no clear action"
    );
    assert_eq!(ui.take_focus(), Some("meeting-find"));
    assert!(ui.input("meeting-find", Input::Edit("policy".into())));
    assert!(ui.input("meeting-find", Input::Cancel));
    assert_eq!(ui.node("meeting-find-count").unwrap().control.name(), "");
    let Control::Document { style, text, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    assert!(style.as_ref().unwrap().search_match.is_none());
    assert!(text.text().contains("Escalation policy"));
    assert!(ui.input("meeting-summary-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn search_filters_report_the_selected_one_and_stay_reachable() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    saved(&path);
    let mut ui = start(&path);
    complete(&mut ui);
    for width in [390., 1200.] {
        ui.resize(width, 780.);
        for key in [
            "search-filter-tasks",
            "search-filter-life",
            "search-filter-all",
        ] {
            assert!(ui.input(key, Input::Activate));
            assert_eq!(ui.take_focus(), Some(QUERY));
            let on: Vec<_> = ui
                .nodes()
                .iter()
                .filter(|n| n.key.starts_with("search-filter-"))
                .filter(|n| n.control.toggled() == Some(true))
                .map(|n| n.key)
                .collect();
            assert_eq!(on, [key], "selected search filter");
        }
    }
}

#[test]
fn search_sidebar_rows_match_the_inbox_and_the_title_is_centered() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    saved(&path);
    let mut ui = start(&path);
    complete(&mut ui);
    ui.resize(1200., 780.);
    let rows: Vec<_> = ui
        .nodes()
        .iter()
        .filter(|n| n.key.starts_with("search-filter-"))
        .map(|n| n.bounds)
        .collect();
    assert_eq!(rows.len(), 9);
    assert!(
        rows.iter().all(|r| (r.x, r.height) == (8., 30.)),
        "sidebar rows: {rows:?}"
    );
    assert!(rows.windows(2).all(|r| r[1].y - r[0].y == 34.));
    crate::appearance::tests::check_page_title(&ui.node("search-title").unwrap().control);
    let title = ui.node("search-title").unwrap().bounds;
    let chat = ui.node("search-chat").unwrap().bounds;
    assert!(title.height < chat.height, "title fills the bar: {title:?}");
    assert_eq!(title.y * 2. + title.height, chat.y * 2. + chat.height);
}
