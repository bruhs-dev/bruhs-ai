use super::super::creation::row_name;
use super::*;
use objc2_foundation::NSSize;

pub(super) fn seed(saved: &mut serde_json::Value) {
    let (meetings, owner) = records();
    saved["people_cache"]["records"][1] = serde_json::json!(owner);
    let records = meetings
        .into_iter()
        .map(|m| (m.id.clone(), serde_json::json!(m)))
        .collect::<serde_json::Map<_, _>>();
    saved["meeting_cache"] = serde_json::json!({"records":records,"transcripts":{}});
}

fn records() -> (Vec<bruhs_models::Meeting>, bruhs_models::PersonProfile) {
    let now = bruhs_models::EpochMs::now().as_millis();
    let start = now - now.rem_euclid(86_400_000) - 7_200_000;
    let meetings = serde_json::json!([
        {"id":"design","title":"Design review","started_at_ms":start+4_200_000,"created_at":start,"updated_at":start,"status":"live"},
        {"id":"earlier","title":"Roadmap","started_at_ms":start+3_600_000,"ended_at_ms":start+3_645_000,"created_at":start,"updated_at":start,"status":"failed"},
        {"id":"review","title":"Roadmap","started_at_ms":start,"ended_at_ms":start+1_800_000,"created_at":start,"updated_at":start,"status":"ended",
         "thread_id":"private-id","audio_path":"/fixture/never-display",
         "summary":{"tldr":"Plan agreed for the orchard release. Detail for the meeting only.",
         "decisions":["Ship on Friday after the design team reviews the permission prompts and confirms the fallback for offline devices."],
         "action_items":[{"text":"Invite reviewers"},{"text":"Prepare release notes"}],"topics":[]}}
    ]);
    let mut person = bruhs_models::PersonProfile::new("Dana");
    person.observations.push(bruhs_models::PersonObservation {
        at_meeting_id: "review".into(),
        kind: bruhs_models::ObservationKind::ActionItemOwner,
        text: "Invite reviewers from the design and engineering teams to check the fallback experience on Thursday.".into(),
        created_at: start,
    });
    (
        serde_json::from_value(meetings).expect("saved meeting fixture"),
        person,
    )
}

fn capture_history(name: &str) {
    if let Some(dir) = std::env::var_os("BRUHS_APPKIT_HISTORY_CAPTURES") {
        super::super::mac::save_window(&test_window(), &std::path::Path::new(&dir).join(name));
    }
}

fn capture_sizes(name: &str) {
    let window = test_window();
    window.setContentSize(NSSize::new(1180., 820.));
    capture_history(&format!("{name}.png"));
    window.setContentSize(NSSize::new(390., 570.));
    capture_history(&format!("{name}-narrow.png"));
    window.setContentSize(NSSize::new(1180., 820.));
}

pub(super) fn check_all() {
    let window = test_window();
    let list = control(&window, "meeting-history")
        .downcast::<NSTableView>()
        .expect("saved meetings list");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    assert_eq!(list.numberOfRows(), 3);
    assert_eq!(list.selectedRow(), 0);
    capture_sizes("all");
    let list = control(&window, "meeting-history")
        .downcast::<NSTableView>()
        .expect("resized recordings");
    let [live, failed, ended] = [0, 1, 2].map(|i| {
        let name = row_name(&list, i);
        println!("Meeting {i} AX {name} bounds {:?}", list.rectOfRow(i));
        name
    });
    assert!(live.contains("Live") && live.contains("Design review"));
    assert!(failed.contains("Failed") && failed.contains("45s") && !failed.contains("Plan agreed"));
    for expected in [
        "Roadmap",
        "Ended",
        "30m 0s",
        "2 action items",
        "has a chat",
        "Plan agreed for the orchard release.",
    ] {
        assert!(ended.contains(expected), "{ended}");
    }
    for hidden in [
        "private-id",
        "never-display",
        "Detail for the meeting only.",
    ] {
        assert!(!ended.contains(hidden), "{ended}");
    }
    assert!(list.rectOfRow(2).size.height > list.rectOfRow(1).size.height);
    assert!(window.makeFirstResponder(Some(&*list)));
    for index in 1..=2 {
        send_key(&window, "\u{f701}", 125, Mod::Function);
        assert_eq!(list.selectedRow(), index);
    }
    enter(&window);
    let summary = control(&window, "meeting-summary")
        .downcast::<NSTextView>()
        .expect("meeting summary");
    assert!(window.firstResponder().as_deref() == Some(&*summary));
    assert!(summary
        .string()
        .to_string()
        .contains("Detail for the meeting only."));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    let list = control(&window, "meeting-history")
        .downcast::<NSTableView>()
        .expect("recordings on return");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    assert_eq!(list.selectedRow(), 2);
    assert_eq!(row_name(&list, 2), ended);
    press(&window, "meeting-decisions");
}

pub(super) fn check_follow_up() {
    capture_sizes("follow-ups");
    open_recent();
}

fn open_recent() {
    let window = test_window();
    let list = control(&window, "meeting-history")
        .downcast::<NSTableView>()
        .expect("meeting results");
    assert_eq!(list.numberOfRows(), 1);
    assert_eq!(list.selectedRow(), 0);
    assert!(window.firstResponder().as_deref() == Some(&*list));
    let name = row_name(&list, 0);
    println!("Recent AX {name} bounds {:?}", list.rectOfRow(0));
    assert!(name.contains("fallback"));
    enter(&window);
}

pub(super) fn check_decision() {
    capture_sizes("decisions");
    open_recent();
    let window = test_window();
    let summary = control(&window, "meeting-summary")
        .downcast::<NSTextView>()
        .expect("meeting summary");
    assert!(window.firstResponder().as_deref() == Some(&*summary));
    let text = summary.string().to_string();
    capture_history("summary.png");
    assert!(text.contains("Roadmap") && text.contains("Ship on Friday"));
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(find_control(&window, "meeting-summary").is_none());
    let list = control(&window, "meeting-history");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    press(&window, "meeting-follow-ups");
}

pub(super) fn check_owner() {
    let window = test_window();
    let profile = control(&window, "people-profile")
        .downcast::<NSTextView>()
        .expect("follow up owner");
    assert!(profile.string().to_string().contains("Dana"));
    assert!(window.firstResponder().as_deref() == Some(&*profile));
    press(&window, "library-chat");
    let editor = draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(editor.string().to_string(), "untouched draft");
}
