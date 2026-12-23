use super::*;
use peel::{Control, Input, Session};
use serde_json::{json, Value};
use std::{fs, sync::atomic::AtomicUsize};

#[derive(Default)]
struct Host {
    calls: AtomicUsize,
    fail: bool,
    conflict: Option<std::path::PathBuf>,
}

impl SpeakerHost for Host {
    fn change(&self, review: &SpeakerReview) -> Result<Meeting, &'static str> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert!(review.before.audio_path.is_none());
        if self.fail {
            return Err("Owner denied the change.");
        }
        if let Some(path) = &self.conflict {
            let mut data = read(path);
            data["meeting_cache"]["records"]["m"]["speakers"][0]["label"] = json!("Another edit");
            write(path, &data);
        }
        let mut after = review.before.as_ref().clone();
        after.updated_at += 1;
        let value = review.corrected();
        match after.speakers.iter_mut().find(|s| s.id == value.id) {
            Some(row) => *row = value,
            None => after.speakers.push(value),
        }
        Ok(after)
    }
}

fn write(path: &Path, data: &Value) {
    fs::write(path, serde_json::to_vec(data).unwrap()).unwrap()
}
fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn fixture(path: &Path) -> Value {
    let person = |id: &str, display: &str| PersonProfile {
        id: id.into(),
        ..PersonProfile::new(display)
    };
    let data = json!({
        "meeting_cache":{"private":"kept","records":{"m":{
            "id":"m","title":"Team","status":"ended","started_at_ms":1,"created_at":1,"updated_at":1,"audio_path":"private-audio",
            "speakers":[{"id":"them_1","label":"Taylor","color":"plum","custom":17},{"id":"me","label":"Me"}],
            "private":{"keep":true}
        }},"transcripts":{"m":[
            {"id":"a","meeting_id":"m","speaker_id":"them_1","start_ms":0,"end_ms":100,"text":"Review changes","confidence":0.8,"partial":false},
            {"id":"b","meeting_id":"m","speaker_id":"me","start_ms":201,"end_ms":502,"text":"Review next steps","confidence":0.8,"partial":false},
            {"id":"c","meeting_id":"m","speaker_id":"them_1","start_ms":600,"end_ms":850,"text":"Next week","confidence":0.8,"partial":false},
            {"id":"d","meeting_id":"m","speaker_id":"them_2","start_ms":990,"end_ms":1020,"text":"Done","confidence":0.8,"partial":false}
        ]}},
        "people_cache":{"records":[person("pat","Pat"),person("lee","Lee"),person("pending","Unconfirmed")],"pending_creates":["pending"]},
        "future":12
    });
    write(path, &data);
    data
}

fn complete(ui: &mut Session<Sidebar>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

fn open(path: &Path, host: Option<Arc<Host>>, writable: bool) -> Session<Sidebar> {
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.to_owned());
    app.dock.library.speaker_host = host.map(|h| h as Arc<dyn SpeakerHost>);
    app.dock.library.writable = writable;
    let mut ui = Session::new(app, 1200., 740.);
    ui.take_requests();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(3)));
    complete(&mut ui);
    assert!(ui.input("meeting-history", Input::Activate));
    assert!(ui.input("meeting-transcript-tab", Input::Activate));
    complete(&mut ui);
    ui
}

fn choose(ui: &mut Session<Sidebar>, index: usize) {
    assert!(ui.input(OPEN, Input::Activate));
    assert_eq!(ui.take_focus(), Some(LIST));
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 3);
    assert!(ui.input(LIST, Input::Open(rows.items()[index].id)));
}

#[test]
fn speaker_rename_updates_each_passage_keeps_unicode_find_and_round_trips_the_link() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("store");
    let old = fixture(&path);
    let host = Arc::new(Host::default());
    let mut ui = open(&path, Some(host.clone()), true);
    assert!(ui.input("meeting-find", Input::Edit("Review".into())));
    assert!(ui.input("meeting-find-next", Input::Activate));
    choose(&mut ui, 0);
    assert!(ui.input(NAME, Input::Edit("  Josë 🍊  ".into())));
    assert!(!ui.input(LINK, Input::Activate));
    assert!(ui.input(NAME, Input::Activate));
    assert!(ui.node("speaker-saving").is_some());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("speaker-saving").is_some());
    complete(&mut ui);
    assert_eq!(ui.take_focus(), Some(OPEN));
    assert_eq!(
        ui.node("meeting-find-count").unwrap().control.name(),
        "2 of 2"
    );
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let body = text.text();
    assert_eq!(body.matches("Josë 🍊").count(), 2);
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert_eq!(
        body.chars().skip(range.start).take(11).collect::<String>(),
        "Review next"
    );
    let before = read(&path);
    assert_eq!(
        before["meeting_cache"]["records"]["m"]["speakers"][0]["label"],
        "Josë 🍊"
    );
    ui.resize(390., 640.);
    choose(&mut ui, 0);
    assert!(ui.input(LINK, Input::Activate));
    complete(&mut ui);
    let Control::List { rows, .. } = &ui.node(PEOPLE).unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    let stale = rows.items()[0].id;
    assert!(ui.input(SEARCH, Input::Edit("pat".into())));
    assert!(!ui.input(PEOPLE, Input::Open(stale)));
    assert!(ui.input(PEOPLE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(BACK));
    assert_eq!(host.calls.load(Ordering::SeqCst), 1);
    assert!(ui.input("speaker-confirm", Input::Activate));
    complete(&mut ui);
    assert_eq!(host.calls.load(Ordering::SeqCst), 2);
    let data = read(&path);
    let mut expected = old;
    let m = &mut expected["meeting_cache"]["records"]["m"];
    m["updated_at"] = json!(3);
    m["speakers"][0]["label"] = json!("Pat");
    m["speakers"][0]["person_id"] = json!("pat");
    assert_eq!(data, expected);
    drop(ui);
    let mut ui = open(&path, Some(host), true);
    assert!(ui.input(OPEN, Input::Activate));
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    assert!(rows.items()[0].label.contains("Pat"));
    assert!(rows.items()[0].label.contains("Linked"));
}

#[test]
fn speaker_edits_require_a_writable_owner_and_saved_final_recording() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("store");
    let mut data = fixture(&path);
    let host = Arc::new(Host::default());
    for (service, writable) in [(None, true), (Some(host.clone()), false)] {
        let mut ui = open(&path, service, writable);
        assert!(ui.node(OPEN).is_none());
        ui.dispatch(event(Edit::Open));
        assert!(ui.node(LIST).is_none());
    }
    let mut ui = open(&path, Some(host.clone()), true);
    choose(&mut ui, 1);
    assert!(ui.node(LINK).is_none());
    assert!(ui.input(NAME, Input::Edit("Unsaved".into())));
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("meeting-transcript").is_some());
    choose(&mut ui, 2);
    assert!(ui.node(NAME).is_none());
    assert!(ui.input(LINK, Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.dismiss_dialog());
    assert!(!ui.complete(stale));
    assert_eq!(read(&path), data);
    data["meeting_cache"]["records"]["m"]["status"] = json!("live");
    write(&path, &data);
    let ui = open(&path, Some(host.clone()), true);
    assert!(ui.node(OPEN).is_none());
    assert_eq!(host.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn speaker_guard_rechecks_people_and_recording_before_write_and_rejects_partial_success() {
    for case in ["meeting", "segment", "profile", "pending", "denied", "race"] {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let path = temp.path().join("store");
        let mut data = fixture(&path);
        let host = Arc::new(Host {
            fail: case == "denied",
            conflict: (case == "race").then(|| path.clone()),
            ..Default::default()
        });
        let mut ui = open(&path, Some(host.clone()), true);
        choose(&mut ui, 0);
        assert!(ui.input(LINK, Input::Activate));
        complete(&mut ui);
        assert!(ui.input(SEARCH, Input::Edit("pat".into())));
        assert!(ui.input(PEOPLE, Input::Activate));
        match case {
            "meeting" => data["meeting_cache"]["records"]["m"]["started_at_ms"] = json!(99),
            "segment" => data["meeting_cache"]["transcripts"]["m"][0]["speaker_id"] = json!("me"),
            "profile" => data["people_cache"]["records"][0]["display_name"] = json!("Changed"),
            "pending" => data["people_cache"]["pending_creates"] = json!(["pat"]),
            _ => {}
        }
        write(&path, &data);
        assert!(ui.input("speaker-confirm", Input::Activate));
        complete(&mut ui);
        assert!(ui.node("speaker-error").is_some(), "{case}");
        assert_eq!(
            host.calls.load(Ordering::SeqCst),
            usize::from(matches!(case, "race" | "denied"))
        );
        if case == "race" {
            data["meeting_cache"]["records"]["m"]["speakers"][0]["label"] = json!("Another edit")
        }
        assert_eq!(read(&path), data);
    }
}

#[test]
fn speaker_runs_keep_every_timestamp_and_place_confidence_outside_the_search_result() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("store");
    let mut data = fixture(&path);
    let parts = &mut data["meeting_cache"]["transcripts"]["m"];
    parts[0]["speaker_confidence"] = json!(0.75);
    parts[1]["speaker_id"] = json!("them_1");
    parts[1]["speaker_confidence"] = json!(0.85);
    write(&path, &data);
    let mut ui = open(&path, None, false);
    assert!(ui.input("meeting-find", Input::Edit("next steps".into())));
    let Control::Document { text, style, .. } = &ui.node("meeting-transcript").unwrap().control
    else {
        panic!()
    };
    let body = text.text();
    assert_eq!(body.matches("Taylor").count(), 1);
    assert_eq!(body.matches("0:00").count(), 4);
    assert!(body.contains("75% speaker match"));
    assert!(!body.contains("85% speaker match"));
    let range = style.as_ref().unwrap().search_match.clone().unwrap();
    assert_eq!(
        body.chars()
            .skip(range.start)
            .take(range.len())
            .collect::<String>(),
        "next steps"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn transcript_passage_wraps_exact_speaker_segment_after_unicode_search_and_rename() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut data = fixture(&path);
    data["meeting_cache"]["records"]["m"]["title"] = json!("🍊 Team");
    data["meeting_cache"]["transcripts"]["m"][0]["text"] = json!("🍊 Review changes first");
    data["meeting_cache"]["transcripts"]["m"][0]["speaker_confidence"] = json!(0.75);
    write(&path, &data);
    let mut ui = open(&path, Some(Arc::new(Host::default())), true);
    assert!(ui.input("meeting-find", Input::Edit("changes".into())));
    let verify = |ui: &Session<Sidebar>, who: &str| {
        let Control::Document { style, text, .. } = &ui.node("meeting-transcript").unwrap().control
        else {
            panic!()
        };
        let style = style.as_ref().unwrap();
        let span = style.search_passage.as_ref().unwrap();
        let units: Vec<_> = text.text().encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&units[span.range.clone()]).unwrap(),
            "0:00  🍊 Review changes first  ·  75% speaker match"
        );
        let matched = style.search_match.as_ref().unwrap();
        assert_eq!(
            text.text()
                .chars()
                .skip(matched.start)
                .take(matched.len())
                .collect::<String>(),
            "changes"
        );
        assert_eq!(
            ui.node("meeting-find-position").unwrap().control.name(),
            format!("0:00 · {who}")
        );
    };
    verify(&ui, "Taylor");
    choose(&mut ui, 0);
    assert!(ui.input(NAME, Input::Edit("Ren 🍊".into())));
    assert!(ui.input(NAME, Input::Activate));
    complete(&mut ui);
    ui.resize(390., 570.);
    verify(&ui, "Ren 🍊");
    assert!(ui.input("meeting-find-clear", Input::Activate));
    let Control::Document { style, .. } = &ui.node("meeting-transcript").unwrap().control else {
        panic!()
    };
    assert!(style.as_ref().unwrap().search_passage.is_none());
}
