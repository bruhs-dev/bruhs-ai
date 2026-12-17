use super::*;
use bruhs_models::RelationshipItemKind;
use bruhs_os::temp::tempdir;
use serde_json::{json, Value};

fn workspace() -> Value {
    json!({
        "threads": [{"untouched":true}],
        "people_cache": {"records": [{"id":"p","display_name":"Contact","created_at":1,"updated_at":2}]},
        "relationships": [
            {"person_id":"other","updated_at_ms":1,"extra":"untouched"},
            {
                "person_id":"p", "company":"First", "updated_at_ms":2,
                "last_contacted_at_ms":1, "future":{"opaque":true},
                "items":[
                    {"id":"a","kind":"note","text":"Original","created_at_ms":1,"source_record_id":"meeting","future":42},
                    {"id":"b","kind":"interaction","text":"Second","created_at_ms":2,"future":43}
                ]
            }
        ]
    })
}

fn original() -> RelationshipProfile {
    serde_json::from_value(workspace()["relationships"][1].clone()).unwrap()
}

fn change(before: Option<&RelationshipProfile>, next: &RelationshipProfile) -> Change {
    Change::Relationship {
        before: before.cloned().map(Arc::new),
        next: Box::new(next.clone()),
    }
}

fn apply(
    data: &Value,
    before: Option<&RelationshipProfile>,
    next: &RelationshipProfile,
) -> Result<Value, SaveError> {
    let bytes = super::super::patch(&serde_json::to_vec(data).unwrap(), &change(before, next))?;
    Ok(serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn private_details_merge_against_newer_fields_and_activities() {
    let before = original();
    let mut next = before.clone();
    next.company = " Revised ".into();
    next.email = " person@example.invalid ".into();
    next.notes = " notes ".into();
    next.updated_at_ms = 8;
    let mut data = workspace();
    let row = &mut data["relationships"][1];
    row["role"] = json!("Newer");
    row["location"] = json!("Office");
    row["phone"] = json!("555");
    row["items"][0]["text"] = json!("Concurrent");
    row["updated_at_ms"] = json!(20);
    row["last_contacted_at_ms"] = json!(19);
    let actual = apply(&data, Some(&before), &next).unwrap();
    let row = &mut data["relationships"][1];
    row["company"] = json!("Revised");
    row["email"] = json!("person@example.invalid");
    row["notes"] = json!("notes");
    assert_eq!(actual, data);
}

#[test]
fn activity_keeps_latest_details_and_unknown_fields_on_retained_items() {
    let before = original();
    let mut next = before.clone();
    next.toggle_item("a", 5);
    next.items[1].text = "Edit".into();
    next.add_item(
        RelationshipItem::new(RelationshipItemKind::Note, "Fresh", 6),
        6,
    );
    let mut data = workspace();
    data["relationships"][1]["company"] = json!("Updated");
    data["relationships"][1]["last_contacted_at_ms"] = json!(4);
    let actual = apply(&data, Some(&before), &next).unwrap();
    let row = &actual["relationships"][1];
    assert_eq!(row["future"], json!({"opaque":true}));
    assert_eq!(row["company"], "Updated");
    assert_eq!(row["last_contacted_at_ms"], 4);
    assert_eq!(row["updated_at_ms"], 6);
    assert_eq!(row["items"][0]["text"], "Fresh");
    assert_eq!(row["items"][1]["completed_at_ms"], 5);
    assert_eq!(row["items"][1]["source_record_id"], "meeting");
    assert_eq!(row["items"][1]["future"], 42);
    assert_eq!(row["items"][2]["text"], "Edit");
    assert_eq!(row["items"][2]["future"], 43);
    let mut removed = next.clone();
    removed.remove_item("a", 8);
    let actual = apply(&actual, Some(&next), &removed).unwrap();
    assert_eq!(actual["relationships"][1]["items"][1]["future"], 43);
}

#[test]
fn initial_save_creates_a_profile_or_merges_into_a_concurrent_one() {
    let mut data = workspace();
    data.as_object_mut().unwrap().remove("relationships");
    let mut next = RelationshipProfile::new("p", 6);
    next.phone = "123".into();
    next.last_contacted_at_ms = Some(123);
    let actual = apply(&data, None, &next).unwrap();
    next.last_contacted_at_ms = None;
    assert_eq!(actual["relationships"], json!([next]));
    let actual = apply(&workspace(), None, &next).unwrap();
    let row = &actual["relationships"][1];
    assert_eq!(row["phone"], "123");
    assert_eq!(row["company"], "First");
    assert_eq!(row["items"], workspace()["relationships"][1]["items"]);
}

#[test]
fn stale_or_ambiguous_identities_never_recreate_or_redirect_a_contact() {
    let before = original();
    let mut next = before.clone();
    next.role = "Member".into();
    for cache in [
        json!({}),
        json!({"records":[{"id":"other"}]}),
        json!({"records":[{"id":"p"},{"id":"p"}]}),
        json!({"records":[{"id":"p"}],"merge_archives":{"p":{"target_id":"other"}}}),
        json!({"records":[{"id":"p"},{"id":" "}]}),
        json!({"records":[{"id":"p"}],"merge_archives":[]}),
    ] {
        let mut data = workspace();
        data["people_cache"] = cache;
        assert!(matches!(
            apply(&data, Some(&before), &next),
            Err(SaveError::Conflict)
        ));
    }
    let mut data = workspace();
    data["relationships"][0]["person_id"] = json!("p");
    assert!(apply(&data, Some(&before), &next).is_err());
    data["relationships"] = json!([]);
    assert!(apply(&data, Some(&before), &next).is_err());
    let mut mismatched = before;
    mismatched.person_id = "other".into();
    assert!(apply(&workspace(), Some(&mismatched), &next).is_err());
}

#[test]
fn activity_conflicts_on_changed_items_and_invalid_item_identities() {
    let before = original();
    let mut next = before.clone();
    next.remove_item("b", 7);
    let mut data = workspace();
    data["relationships"][1]["items"][1]["text"] = json!("Newer");
    assert!(apply(&data, Some(&before), &next).is_err());
    data["relationships"][1]["items"][1]["id"] = json!("a");
    assert!(apply(&data, Some(&before), &next).is_err());
    next.items.push(next.items[0].clone());
    assert!(apply(&workspace(), Some(&before), &next).is_err());
    next.items.pop();
    next.items[0].source_record_id = None;
    assert!(apply(&workspace(), Some(&before), &next).is_err());
}

#[test]
fn conflicting_edits_leave_workspace_and_existing_backup_intact() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let backup = dir.path().join("desktop.json.bak");
    let before = original();
    let mut next = before.clone();
    next.company = "Local".into();
    let mut data = workspace();
    data["relationships"][1]["company"] = json!("Different");
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    fs::write(&backup, b"last good backup").unwrap();
    assert!(matches!(
        save(&path, change(Some(&before), &next)),
        Err(SaveError::Conflict)
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read(&backup).unwrap(), b"last good backup");
    next.company = "Different".into();
    next.location = "Room".into();
    save(&path, change(Some(&before), &next)).unwrap();
    assert_eq!(fs::read(&backup).unwrap(), bytes);
    let actual: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(actual["relationships"][1]["location"], "Room");
}
