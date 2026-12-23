use super::{
    creation::{capture, replace, row_name, type_field},
    local_inbox,
    mac::{control, draft, enter, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSTableView, NSTextField, NSTextView, NSWindow};
use objc2_foundation::{NSRange, NSSize};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use bruhs_models::{Meeting, PersonProfile};
use bruhs_peel::{SpeakerChange, SpeakerHost, SpeakerReview};

struct Fixture;
impl SpeakerHost for Fixture {
    fn change(&self, review: &SpeakerReview) -> Result<Meeting, &'static str> {
        assert!(review.valid());
        assert_eq!(review.before.id, "april");
        assert_eq!(review.speaker_id, "them_1");
        let mut after = review.before.as_ref().clone();
        let sp = &mut after.speakers[0];
        match &review.change {
            SpeakerChange::Rename(name) => {
                assert_eq!(name, "Morgan 🍊");
                sp.label.clone_from(name);
            }
            SpeakerChange::Link(person) => {
                assert_eq!(person.id, "morgan");
                sp.person_id = Some(person.id.clone());
                sp.label.clone_from(&person.display_name);
            }
        }
        after.updated_at += 1;
        Ok(after)
    }
}

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        if step >= 20 {
            return Some(self.check_search(w, step));
        }
        let ready = [
            "draft",
            "search-results",
            "meeting-transcript",
            "speaker-list",
            "speaker-name",
            "speaker-list",
            "speaker-name",
            "meeting-transcript",
            "speaker-list",
            "speaker-link",
            "speaker-search",
            "speaker-people",
            "speaker-confirmation",
            "meeting-transcript",
            "speaker-list",
            "meeting-transcript",
            "meeting-history",
            "meeting-summary",
            "meeting-transcript",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let snap = |name| capture(w, &self.dir, name);
        let text = |key| {
            control(w, key)
                .downcast::<NSTextView>()
                .expect("document")
                .string()
                .to_string()
        };
        let table = |key| control(w, key).downcast::<NSTableView>().expect("table");
        let select = |key| {
            let list = table(key);
            assert!(w.makeFirstResponder(Some(&list)));
            enter(w)
        };
        let saved = || {
            let data: serde_json::Value = serde_json::from_slice(
                &fs::read(self.root.path().join("desktop.json")).expect("read workspace"),
            )
            .expect("workspace");
            let speaker = &data["meeting_cache"]["records"]["april"]["speakers"][0];
            assert_eq!(speaker["custom"], "preserved");
            speaker.clone()
        };
        match step {
            0 => {
                let editor = draft(w);
                assert!(w.makeFirstResponder(Some(&editor)));
                replace(&editor, "Keep this draft");
                assert!(shortcut(w, "f", 3, true));
                local_inbox::type_field(w, "search-query", "trellis");
            }
            1 => {
                let results = table("search-results");
                if results.numberOfRows() < 2 {
                    return Some(step);
                }
                assert_eq!(results.numberOfRows(), 2);
                assert!(w.makeFirstResponder(Some(&results)));
                results.selectRowIndexes_byExtendingSelection(
                    &objc2_foundation::NSIndexSet::indexSetWithIndex(1),
                    false,
                );
                assert!(row_name(&results, 1).contains("1:05"));
                snap("timestamp-results");
                enter(w);
            }
            2 => {
                assert_eq!(text("meeting-transcript").matches("Speaker 1").count(), 2);
                let view = control(w, "meeting-transcript")
                    .downcast::<NSTextView>()
                    .expect("saved transcript");
                let body = view.string().to_string();
                let (before, _) = body
                    .rsplit_once("Yes. We should order the trellis")
                    .expect("selected repeated passage");
                assert!(before.ends_with("1:05  "));
                assert_eq!(view.selectedRange().location, before.encode_utf16().count());
                snap("transcript");
                w.setContentSize(NSSize::new(390., 570.));
                return Some(20);
            }
            3 => {
                let list = table("speaker-list");
                assert_eq!(list.numberOfRows(), 2);
                assert!(w.firstResponder().as_deref() == Some(&*list));
                assert!(row_name(&list, 0).contains("Speaker 1"));
                snap("speakers");
                enter(w);
            }
            4 => {
                type_field(w, "speaker-name", "Speaker name", "Canceled");
                super::mac::send_key(
                    w,
                    "\u{1b}",
                    53,
                    objc2_app_kit::NSEventModifierFlags::empty(),
                );
            }
            5 => {
                assert_eq!(saved()["label"], "Speaker 1");
                select("speaker-list");
            }
            6 => {
                type_field(w, "speaker-name", "Speaker name", "Morgan 🍊");
                snap("rename");
                enter(w);
            }
            7 => {
                assert_eq!(saved()["label"], "Morgan 🍊");
                assert_eq!(text("meeting-transcript").matches("Morgan 🍊").count(), 2);
                snap("renamed");
                press(w, "meeting-speakers");
            }
            8 => select("speaker-list"),
            9 => press(w, "speaker-link"),
            10 => type_field(w, "speaker-search", "Find a person", "Carter"),
            11 => {
                let list = table("speaker-people");
                assert_eq!(list.numberOfRows(), 1);
                assert!(row_name(&list, 0).contains("Morgan Carter"));
                snap("filtered");
                enter(w);
            }
            12 => {
                assert!(saved()["person_id"].is_null());
                assert!(text("speaker-confirmation").contains("Morgan Carter"));
                assert_eq!(
                    control(w, "speaker-confirm")
                        .accessibilityLabel()
                        .expect("confirm label")
                        .to_string(),
                    "Link to Morgan Carter"
                );
                snap("review");
                press(w, "speaker-confirm");
            }
            13 => {
                assert_eq!(saved()["person_id"], "morgan");
                assert_eq!(
                    text("meeting-transcript").matches("Morgan Carter").count(),
                    2
                );
                snap("linked");
                press(w, "meeting-speakers");
            }
            14 => {
                assert!(row_name(&table("speaker-list"), 0).contains("Linked"));
                snap("contacts");
                press(w, "speaker-back");
            }
            15 => press(w, "meeting-summary-close"),
            16 => select("meeting-history"),
            17 => press(w, "meeting-transcript-tab"),
            18 => {
                assert_eq!(
                    text("meeting-transcript").matches("Morgan Carter").count(),
                    2
                );
                snap("reopened");
                press(w, "meeting-summary-close");
                assert!(shortcut(w, "k", 40, false));
                type_field(w, "command-query", "Search commands and threads", "Threads");
                enter(w);
            }
            19 => {
                assert_eq!(draft(w).string().to_string(), "Keep this draft");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn check_search(&self, w: &NSWindow, step: usize) -> usize {
        let found = |name: &str| {
            let heading = control(w, "meeting-transcript-heading")
                .downcast::<NSTextField>()
                .expect("Transcript heading");
            let required = heading.intrinsicContentSize().width;
            let available = heading.visibleRect().size.width;
            assert!(
                required > 0. && required <= available,
                "Transcript heading needs {required} points, only {available} visible"
            );
            let position = control(w, "meeting-find-position");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*position)
                    .expect("result time")
                    .to_string(),
                name
            );
            assert!(position.visibleRect().size.width >= 110.);
        };
        let view = control(w, "meeting-transcript")
            .downcast::<NSTextView>()
            .expect("transcript");
        let search = control(w, "meeting-find")
            .downcast::<NSTextField>()
            .expect("find field");
        let snap = |name| capture(w, &self.dir, name);
        let manual = NSRange::new(0, 7);
        match step {
            20 => {
                found("2 of 2, 1:05 · Me");
                snap("located-narrow");
                assert!(w.makeFirstResponder(Some(&view)));
                view.setSelectedRange(manual);
                snap("manual-selection-narrow");
                w.setContentSize(NSSize::new(1280., 820.));
            }
            21 => {
                found("2 of 2, 1:05 · Me");
                assert_eq!(view.selectedRange(), manual);
                snap("manual-selection");
                press(w, "meeting-transcript-tab");
            }
            22 => {
                assert!(find_control(w, "meeting-find-position").is_none());
                assert_eq!(view.selectedRange(), manual);
                assert!(search.currentEditor().is_some());
                assert_eq!(search.stringValue().to_string(), "");
                snap("cleared");
                local_inbox::type_field(w, "meeting-find", "trellis");
            }
            23 => {
                found("1 of 2, 0:05 · Me");
                snap("first");
                enter(w);
            }
            24 => {
                found("2 of 2, 1:05 · Me");
                let body = view.string().to_string();
                let (prefix, _) = body.rsplit_once("trellis").expect("second trellis");
                assert_eq!(
                    view.selectedRange(),
                    NSRange::new(prefix.encode_utf16().count(), 7)
                );
                snap("second");
                press(w, "meeting-find-previous");
            }
            25 => {
                found("1 of 2, 0:05 · Me");
                assert!(search.currentEditor().is_some());
                super::mac::send_key(
                    w,
                    "\u{f701}",
                    125,
                    objc2_app_kit::NSEventModifierFlags::empty(),
                );
            }
            26 => {
                found("2 of 2, 1:05 · Me");
                let clear = control(w, "meeting-find-clear");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*clear)
                        .expect("clear label")
                        .to_string(),
                    "Clear transcript search"
                );
                press(w, "meeting-find-clear");
            }
            27 => {
                assert!(find_control(w, "meeting-find-position").is_none());
                assert!(search.currentEditor().is_some());
                println!("AppKit Meeting timestamp, selection and keyboard checks passed");
                press(w, "meeting-speakers");
                return 3;
            }
            _ => unreachable!(),
        }
        step + 1
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Meeting speakers stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(120)).expect("step interval"),
                    move || self.drive(next),
                )
                .expect("schedule speakers");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Meeting speakers passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop.json");
    let project = root.path().join("Orchard");
    fs::create_dir_all(&project)?;
    fs::create_dir_all(&dir)?;
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "threads":[],"people_cache":{"records":[
                PersonProfile{id:"morgan".into(),..PersonProfile::new("Morgan Carter")},
                PersonProfile{id:"ren".into(),..PersonProfile::new("Ren Lee")}
            ]},"meeting_cache":{"private":"kept","records":{
                "april":{"id":"april","title":"Orchard planning","started_at_ms":1775664000000.0,"created_at":1,"updated_at":1,"status":"ended","speakers":[
                    {"id":"them_1","label":"Speaker 1","custom":"preserved"},{"id":"me","label":"Me"}
                ]}
            },"transcripts":{"april":[
                {"id":"a","meeting_id":"april","speaker_id":"them_1","start_ms":0,"end_ms":3000,"text":"Can we plant the new apple trees in April?","confidence":0.98,"speaker_confidence":0.78,"partial":false},
                {"id":"b","meeting_id":"april","speaker_id":"me","start_ms":5000,"end_ms":9400,"text":"Yes. We should order the trellis before Friday.","confidence":0.96,"partial":false},
                {"id":"repeat","meeting_id":"april","speaker_id":"me","start_ms":65000,"end_ms":69000,"text":"Yes. We should order the trellis before Friday.","confidence":0.96,"partial":false},
                {"id":"c","meeting_id":"april","speaker_id":"them_1","start_ms":72000,"end_ms":76000,"text":"I’ll check the delivery schedule this afternoon.","confidence":0.99,"partial":false}
            ]}}
        }))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path)
        .with_speakers(Fixture);
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            root,
            dir,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 820, model)
}
