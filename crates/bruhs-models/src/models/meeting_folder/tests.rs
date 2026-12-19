use super::*;

#[test]
fn an_item_toggles_in_and_out_and_sits_in_several_folders() {
    let mut design = MeetingFolder::new("a", "Design");
    let mut launch = MeetingFolder::new("b", "Launch");
    let standup = MeetingFolderItem::Meeting("m1".into());
    assert!(design.toggle(standup.clone()));
    assert!(launch.toggle(standup.clone()));
    assert!(design.contains(&standup) && launch.contains(&standup));
    assert!(
        !design.toggle(standup.clone()),
        "a second press takes it out"
    );
    assert!(!design.contains(&standup));
    assert!(launch.contains(&standup));
}

#[test]
fn meetings_and_notes_list_apart_and_only_live_items_count() {
    let mut folder = MeetingFolder::new("a", "Design");
    folder.toggle(MeetingFolderItem::Meeting("m1".into()));
    folder.toggle(MeetingFolderItem::Note("n1".into()));
    folder.toggle(MeetingFolderItem::Meeting("gone".into()));
    assert_eq!(folder.meeting_ids().collect::<Vec<_>>(), ["m1", "gone"]);
    assert_eq!(folder.note_ids().collect::<Vec<_>>(), ["n1"]);
    assert_eq!(folder.live_count(|id| id == "m1", |_| true), 2);
}

#[test]
fn a_name_is_trimmed_capped_and_never_blank() {
    assert_eq!(folder_name("  Design  ").as_deref(), Some("Design"));
    assert_eq!(folder_name("   "), None);
    let long = "x".repeat(FOLDER_NAME_MAX_CHARS + 20);
    assert_eq!(
        folder_name(&long).map(|name| name.chars().count()),
        Some(FOLDER_NAME_MAX_CHARS)
    );
}

#[test]
fn a_deleted_item_leaves_every_folder() {
    let note = MeetingFolderItem::Note("n1".into());
    let mut folders = vec![MeetingFolder::new("a", "A"), MeetingFolder::new("b", "B")];
    for folder in &mut folders {
        folder.toggle(note.clone());
    }
    forget_folder_item(&mut folders, &note);
    assert!(folders.iter().all(|folder| folder.items.is_empty()));
}

#[test]
fn folders_round_trip_and_an_empty_one_omits_its_items() {
    let mut folder = MeetingFolder::new("a", "Design");
    let empty = serde_json::to_string(&folder).expect("json");
    assert_eq!(empty, r#"{"id":"a","name":"Design"}"#);
    folder.toggle(MeetingFolderItem::Note("n1".into()));
    let json = serde_json::to_string(&folder).expect("json");
    assert_eq!(
        json,
        r#"{"id":"a","name":"Design","items":[{"kind":"note","id":"n1"}]}"#
    );
    assert_eq!(
        serde_json::from_str::<MeetingFolder>(&json).expect("parse"),
        folder
    );
}
