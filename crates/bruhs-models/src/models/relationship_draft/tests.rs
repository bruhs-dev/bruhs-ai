use super::*;

fn fields(company: &str, notes: &str) -> RelationshipFields {
    [
        company.into(),
        "".into(),
        "".into(),
        "".into(),
        "".into(),
        notes.into(),
    ]
}

#[test]
fn clean_and_whitespace_only_edits_are_not_pending() {
    let mut draft = EditorDraft::new(fields("Original", "Notes"));
    assert!(!draft.dirty());
    draft.fields[0] = " Original ".into();
    draft.item_text = " \n ".into();
    assert!(!draft.dirty());
}

#[test]
fn snapshot_keeps_exact_text_and_item_controls_without_submitting() {
    let mut draft = EditorDraft::new(fields("Original", "Notes"));
    draft.fields[5] = "  Private\ntext 💬  ".into();
    draft.item_text = " Unsubmitted reminder ".into();
    draft.item_kind = RelationshipItemKind::Reminder;
    draft.due_tomorrow = true;
    assert!(draft.dirty());
    let retained = draft.clone();
    assert_eq!(retained, draft);
    assert_eq!(retained.fields[5], "  Private\ntext 💬  ");
    assert_eq!(retained.baseline[5], "Notes");
}

#[test]
fn unrelated_newer_fields_survive_an_explicit_details_save() {
    let mut draft = EditorDraft::new(fields("Original", "Notes"));
    draft.fields[5] = " My edit ".into();
    let current = fields("New company", "Notes");
    assert_eq!(
        draft.details_to_save(current.clone()),
        Some(fields("New company", "My edit"))
    );
    draft.reconcile(current);
    assert_eq!(draft.fields, fields("New company", " My edit "));
    assert!(draft.dirty());
}

#[test]
fn same_field_conflict_retains_local_text_and_original_baseline() {
    let mut draft = EditorDraft::new(fields("Original", "Notes"));
    draft.fields[5] = "My edit".into();
    let current = fields("Original", "External edit");
    draft.reconcile(current.clone());
    assert_eq!(draft.fields[5], "My edit");
    assert_eq!(draft.baseline[5], "Notes");
    assert_eq!(draft.details_to_save(current), None);
    assert!(draft.dirty());
}

#[test]
fn acknowledged_details_do_not_clear_an_unsubmitted_item() {
    let mut draft = EditorDraft::new(fields("Original", "Notes"));
    draft.fields[5] = "My edit".into();
    draft.item_text = "Keep this reminder".into();
    draft.reconcile(fields("Original", "My edit"));
    assert!(draft.dirty());
    assert_eq!(draft.item_text, "Keep this reminder");
    draft.item_text.clear();
    assert!(!draft.dirty());
}

#[test]
fn private_recovery_names_fields_and_keeps_the_original_comparison() {
    let mut draft = EditorDraft::new(fields("Original", "Notes"));
    draft.fields[5] = "Private edit".into();
    let recovery = serde_json::to_value(draft).unwrap();
    assert_eq!(recovery["fields"]["notes"], "Private edit");
    assert_eq!(recovery["baseline"]["notes"], "Notes");
    assert_eq!(recovery["fields"]["company"], "Original");
}

#[test]
fn drafts_keep_only_unsaved_edits_and_list_the_first_ones() {
    let mut drafts = RelationshipDrafts::default();
    let clean = EditorDraft::new(fields("Original", "Notes"));
    assert!(!drafts.keep("ada".into(), clean.clone()));
    let mut edited = clean.clone();
    edited.fields[5] = "Edit".into();
    assert!(drafts.keep("ada".into(), edited.clone()));
    assert!(!drafts.keep("ada".into(), edited));
    assert!(drafts.contains("ada"));
    assert!(drafts.keep("ada".into(), clean), "a clean draft drops it");
    assert!(drafts.is_empty());

    for index in 0..30 {
        let mut draft = EditorDraft::new(fields("", ""));
        draft.item_text = format!("Item {index}");
        drafts.keep(format!("p{index:02}"), draft);
    }
    assert_eq!(drafts.len(), 30);
    assert_eq!(drafts.listed_ids().len(), DRAFT_LIST_LIMIT);
    assert_eq!(drafts.listed_ids()[0], "p00");
    let recovery: serde_json::Value = serde_json::from_str(&drafts.recovery_json()).unwrap();
    assert_eq!(recovery.as_object().map(serde_json::Map::len), Some(30));
    assert!(drafts.discard("p00"));
    assert!(!drafts.discard("p00"));
}
