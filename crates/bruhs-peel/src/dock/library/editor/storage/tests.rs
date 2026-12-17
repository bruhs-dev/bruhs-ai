use super::*;
use bruhs_os::{state_file::acquire_lock, temp::tempdir};
use serde_json::{json, Value};

fn document(original: Option<&KnowledgeDocument>, next: &KnowledgeDocument) -> Change {
    Change::Document {
        original: original.cloned().map(Arc::new),
        next: next.clone(),
    }
}

fn source(original: Option<&SourceClip>, next: &SourceClip) -> Change {
    Change::Source {
        original: original.cloned().map(Arc::new),
        next: next.clone(),
    }
}

fn load(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn creation_prepends_to_the_selected_collection_and_rotates_exactly_one_backup() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("nested/workspace.json");
    let bak = path.with_file_name("workspace.json.bak");
    let a = KnowledgeDocument::new("First", "Body", 1);
    let b = KnowledgeDocument::new("Second", "Other", 2);
    let clip = SourceClip::new("Web", "https://example.invalid/", "Snippet", 3);
    save(&path, document(None, &a)).unwrap();
    assert!(!bak.exists());
    assert_eq!(load(&path)["threads"], json!([]));
    let first = fs::read(&path).unwrap();
    save(&path, document(None, &b)).unwrap();
    assert_eq!(fs::read(&bak).unwrap(), first);
    let second = fs::read(&path).unwrap();
    save(&path, source(None, &clip)).unwrap();
    assert_eq!(fs::read(&bak).unwrap(), second);
    #[cfg(unix)]
    for file in [&path, &bak] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o077, 0);
    }
    let disk = load(&path);
    assert_eq!(disk["knowledge_documents"], json!([b, a]));
    assert_eq!(disk["source_clips"], json!([clip]));
}

#[test]
fn revision_keeps_unknown_metadata_numbers_history_and_current_unrelated_edits() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut note = KnowledgeDocument::new("Old", "Body", 1);
    note.revise("Before", "History", vec![], 2);
    let mut value = json!(note);
    value["future"] = json!({"large":"HUGE"});
    value["links"] = json!([{"kind":"task","target_id":"a","label":"Task","rank":"HUGE"}]);
    value["citations"] = json!([{"clip_id":"c","future":"HUGE"}]);
    value["attachments"] =
        json!([{"id":"a","file_name":"f","mime_type":"text/plain","size_bytes":3,"future":"HUGE"}]);
    value["versions"][0]["future"] = json!("HUGE");
    let original: KnowledgeDocument = serde_json::from_value(value.clone()).unwrap();
    let mut next = original.clone();
    assert!(next.revise("After", "New text", vec!["Tag".into()], 3));
    let other = KnowledgeDocument::new("Unrelated edit", "Latest", 4);
    let bytes = json!({
        "other":{"nested":[1,"HUGE"]},
        "threads":[{"id":"new-thread"}],
        "knowledge_documents":[other,value]
    })
    .to_string()
    .replace("\"HUGE\"", "123456789012345678901234567890123456789");
    fs::write(&path, &bytes).unwrap();
    save(&path, document(Some(&original), &next)).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("desktop.json.bak")).unwrap(),
        bytes
    );
    let disk = fs::read_to_string(&path).unwrap();
    assert_eq!(
        disk.matches("123456789012345678901234567890123456789")
            .count(),
        8
    );
    let value = load(&path);
    assert_eq!(value["threads"][0]["id"], "new-thread");
    assert_eq!(value["knowledge_documents"][0], json!(other));
    let updated = &value["knowledge_documents"][1];
    assert_eq!(updated["versions"][0]["links"], updated["links"]);
    assert_eq!(updated["versions"][0]["citations"], updated["citations"]);
    assert_eq!(
        serde_json::from_value::<KnowledgeDocument>(updated.clone()).unwrap(),
        next
    );
}

#[test]
fn full_history_retains_unknown_fields_on_surviving_versions_and_prunes_only_the_oldest() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace");
    let mut note = KnowledgeDocument::new("First", "Text", 0);
    for n in 1..=50 {
        note.revise(format!("Revision {n}"), "Text", vec![], n);
    }
    let mut stored = json!(note);
    stored["versions"][48]["extra"] = json!("retained");
    stored["versions"][49]["extra"] = json!("pruned");
    fs::write(&path, json!({"knowledge_documents":[stored]}).to_string()).unwrap();
    let mut next = note.clone();
    next.revise("Latest", "Text", vec![], 51);
    save(&path, document(Some(&note), &next)).unwrap();
    let disk = load(&path);
    let saved = &disk["knowledge_documents"][0];
    assert_eq!(saved["versions"][49]["extra"], "retained");
    assert!(!saved.to_string().contains("pruned"));
    assert_eq!(
        serde_json::from_value::<KnowledgeDocument>(saved.clone()).unwrap(),
        next
    );
}

#[test]
fn source_updates_clear_optional_fields_and_merge_against_latest_disk_record() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace");
    let mut clip = SourceClip::new("Old", "https://source.invalid/", "Body", 1);
    clip.published_on = Some("2025-01-01".into());
    let mut next = clip.clone();
    next.published_on = None;
    next.author = "Editor".into();
    next.updated_at_ms = 2;
    let mut value = json!(clip);
    value["extension"] = json!({"number":1});
    let current = json!({"source_clips":[value],"other":[false]})
        .to_string()
        .replace("\"number\":1", "\"number\":1.00000000000000000001");
    fs::write(&path, &current).unwrap();
    save(&path, source(Some(&clip), &next)).unwrap();
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("1.00000000000000000001"));
    let disk = load(&path);
    assert_eq!(disk["other"], json!([false]));
    assert_eq!(
        serde_json::from_value::<SourceClip>(disk["source_clips"][0].clone()).unwrap(),
        next
    );
    let saved = fs::read(&path).unwrap();
    assert!(matches!(
        save(&path, source(Some(&clip), &next)),
        Err(SaveError::Conflict)
    ));
    assert_eq!(fs::read(&path).unwrap(), saved);
    assert_eq!(
        fs::read_to_string(dir.path().join("workspace.bak")).unwrap(),
        current
    );
}

#[test]
fn stale_deleted_changed_identity_and_create_collisions_never_touch_either_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace");
    let bak = dir.path().join("workspace.bak");
    let note = KnowledgeDocument::new("One", "Body", 1);
    let other = KnowledgeDocument::new("Other", "Body", 2);
    let mut next = note.clone();
    next.revise("Edited", "Body", vec![], 3);
    fs::write(&bak, b"retained").unwrap();
    assert!(matches!(
        save(&path, document(Some(&note), &next)),
        Err(SaveError::Conflict)
    ));
    assert!(!path.exists());
    for (records, change) in [
        (json!([next]), document(Some(&note), &next)),
        (json!([other]), document(Some(&note), &next)),
        (json!([note]), document(None, &note)),
        (json!([note]), document(Some(&note), &other)),
        (json!([note, note]), document(Some(&note), &next)),
        (json!([note, other, other]), document(Some(&note), &next)),
    ] {
        let bytes = json!({"knowledge_documents":records}).to_string();
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(save(&path, change), Err(SaveError::Conflict)));
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
        assert_eq!(fs::read(&bak).unwrap(), b"retained");
    }
}

#[test]
fn malformed_or_busy_workspace_and_unsafe_backup_block_all_writes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace");
    let bak = dir.path().join("workspace.bak");
    let note = KnowledgeDocument::new("One", "Body", 1);
    for bytes in [
        "",
        "[]",
        "{}",
        "{",
        "{}{}",
        r#"{"threads":null}"#,
        r#"{"threads":{}}"#,
        r#"{"knowledge_documents":null}"#,
        r#"{"knowledge_documents":[],"knowledge_documents":[]}"#,
        r#"{"other":1,"other":2}"#,
        r#"{"knowledge_documents":[{"id":"incomplete"}]}"#,
    ] {
        fs::write(&path, bytes).unwrap();
        if bytes == "{}" {
            let _lock = acquire_lock(&path).unwrap();
            assert!(matches!(
                save(&path, document(None, &note)),
                Err(SaveError::Busy)
            ));
        } else {
            assert!(save(&path, document(None, &note)).is_err());
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
        assert!(!bak.exists());
    }
    fs::write(&path, b"{}").unwrap();
    fs::create_dir(&bak).unwrap();
    assert!(save(&path, document(None, &note)).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{}");
}

#[cfg(unix)]
#[test]
fn never_follows_or_replaces_primary_or_backup_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace");
    let bak = dir.path().join("workspace.bak");
    let target = dir.path().join("target");
    let note = KnowledgeDocument::new("One", "Body", 1);
    fs::write(&target, b"{}").unwrap();
    symlink(&target, &path).unwrap();
    assert!(save(&path, document(None, &note)).is_err());
    assert!(path.is_symlink());
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"{}").unwrap();
    symlink(&target, &bak).unwrap();
    assert!(save(&path, document(None, &note)).is_err());
    assert!(bak.is_symlink());
    assert_eq!(fs::read(&target).unwrap(), b"{}");
    assert_eq!(fs::read(&path).unwrap(), b"{}");
}

fn revision(note: &KnowledgeDocument, revision: Revision) -> Change {
    Change::Revise {
        original: Arc::new(note.clone()),
        revision,
        now: 30,
    }
}

#[test]
fn restore_resolves_only_current_people_links_and_preserves_exact_history() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let mut doc = KnowledgeDocument::new("First", "before", 10);
    doc.revise("Latest", "after", vec![], 20);
    let mut data = json!({"threads":[],"knowledge_documents":[doc],"people_cache":{"merge_archives":{
        "old":{"target_id":"middle"},"middle":{"target_id":"final"}
    }}});
    let head = &mut data["knowledge_documents"][0];
    head["attachments"] =
        json!([{"id":"file","file_name":"pear.txt","mime_type":"text/plain","size_bytes":3}]);
    head["links"] = json!([{"kind":"task","target_id":"task","label":"Pack","unknown":"retained"}]);
    head["versions"][0]["links"] =
        json!([{"kind":"person","target_id":"old","label":"Pip","future":42}]);
    head["versions"][0]["citations"] =
        json!([{"clip_id":"missing","locator":"p.10","extra":"keep"}]);
    let note: KnowledgeDocument = serde_json::from_value(head.clone()).unwrap();
    let restore = || revision(&note, Revision::Restore(note.versions[0].id.clone()));
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    save(&path, restore()).unwrap();
    let current = &load(&path)["knowledge_documents"][0];
    let original = &data["knowledge_documents"][0];
    assert_eq!(current["title"], "First");
    assert_eq!(current["body_markdown"], "before");
    assert_eq!(current["links"][0]["target_id"], "final");
    assert_eq!(current["links"][0]["future"], 42);
    assert_eq!(current["citations"], original["versions"][0]["citations"]);
    assert_eq!(current["versions"][0]["links"], original["links"]);
    assert_eq!(current["versions"][1], original["versions"][0]);
    assert_eq!(current["attachments"], original["attachments"]);
    assert!(matches!(save(&path, restore()), Err(SaveError::Conflict)));
    data["people_cache"]["merge_archives"]["middle"]["target_id"] = json!("old");
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(save(&path, restore()), Err(SaveError::Conflict)));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn citation_save_rechecks_added_sources_and_retains_unrecognized_fields() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let mut data =
        json!({"threads":[],"knowledge_documents":[KnowledgeDocument::new("Doc","text",10)]});
    data["knowledge_documents"][0]["citations"] =
        json!([{"clip_id":"gone","locator":"p.8","extra":true}]);
    let doc: KnowledgeDocument =
        serde_json::from_value(data["knowledge_documents"][0].clone()).unwrap();
    let source = SourceClip::new("Local", "https://local.invalid", "text", 1);
    let mut next = doc.citations.clone();
    next.push(bruhs_models::KnowledgeCitation {
        clip_id: source.id.clone(),
        locator: String::new(),
        note: String::new(),
    });
    let add = || revision(&doc, Revision::Citations(next.clone()));
    let initial = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &initial).unwrap();
    assert!(matches!(save(&path, add()), Err(SaveError::Conflict)));
    assert_eq!(fs::read(&path).unwrap(), initial);
    data["source_clips"] = json!([source]);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    save(&path, add()).unwrap();
    let latest = &load(&path)["knowledge_documents"][0];
    assert_eq!(latest["citations"][0]["extra"], true);
    assert_eq!(
        latest["versions"][0]["citations"],
        data["knowledge_documents"][0]["citations"]
    );
    assert_eq!(latest["citations"][1]["clip_id"], source.id);
}
