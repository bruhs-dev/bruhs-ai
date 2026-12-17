use super::*;
use bruhs_models::AttachmentMeta;
use bruhs_os::temp::tempdir;
use serde_json::{json, Value};

fn remove_doc(document: &KnowledgeDocument) -> Change {
    Change::Delete {
        original: Original::Document(Arc::new(document.clone())),
        now: 30,
    }
}

fn remove_clip(source: &SourceClip) -> Change {
    Change::Delete {
        original: Original::Source(Arc::new(source.clone())),
        now: 30,
    }
}

fn declined(path: &Path, data: &Value, change: Change) {
    let backup = path.with_file_name("workspace.json.bak");
    fs::write(&backup, b"previous backup").unwrap();
    let bytes = serde_json::to_vec(data).unwrap();
    fs::write(path, &bytes).unwrap();
    assert!(matches!(save(path, change), Err(SaveError::Conflict)));
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read(backup).unwrap(), b"previous backup");
}

fn attachment() -> AttachmentMeta {
    AttachmentMeta {
        id: format!("{}.txt", bruhs_models::Uuid::new_v4()),
        file_name: "proof.txt".into(),
        mime_type: "text/plain".into(),
        size_bytes: 10,
    }
}

#[test]
fn document_removal_preserves_other_records_and_exact_backup_and_rejects_replay() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut removed = KnowledgeDocument::new("Old", "Body", 1);
    removed.attachments.push(attachment());
    let mut retained = json!(KnowledgeDocument::new("Other", "Unrelated edit", 4));
    retained["extra"] = json!({"amount":"DECIMAL"});
    retained["links"] = json!([{"kind":"document","target_id":removed.id,"label":"Old"}]);
    let bytes = json!({
        "threads":[], "knowledge_documents":[removed,retained], "future":"DECIMAL",
        "source_clips":[SourceClip::new("Clip","https://source.invalid/","Excerpt",5)]
    })
    .to_string()
    .replace("\"DECIMAL\"", "0.123456789012345678901234567890");
    fs::write(&path, &bytes).unwrap();
    save(&path, remove_doc(&removed)).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(saved.matches("0.123456789012345678901234567890").count(), 2);
    let mut expected: Value = serde_json::from_str(&bytes).unwrap();
    expected["knowledge_documents"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(), expected);
    assert!(matches!(
        save(&path, remove_doc(&removed)),
        Err(SaveError::Conflict)
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    assert_eq!(
        fs::read_to_string(dir.path().join("workspace.json.bak")).unwrap(),
        bytes
    );
}

#[test]
fn shared_payloads_stale_documents_and_ambiguous_identities_block_deletion() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut doc = KnowledgeDocument::new("Note", "Original", 2);
    let file = attachment();
    doc.attachments.push(file.clone());
    let mut other = KnowledgeDocument::new("Other", "Body", 3);
    other.attachments.push(file);
    let mut changed = doc.clone();
    changed.body_markdown = "Newer".into();
    let mut alias = other.clone();
    alias.attachments[0].id.make_ascii_uppercase();
    let mut invalid = doc.clone();
    invalid.attachments[0].id = "../wrong-file".into();
    declined(
        &path,
        &json!({"knowledge_documents":[invalid]}),
        remove_doc(&invalid),
    );
    for records in [
        json!([other, doc]),
        json!([doc, alias]),
        json!([changed]),
        json!([doc, doc]),
        json!([doc,{"id":"broken"}]),
        json!([]),
        json!(null),
    ] {
        declined(
            &path,
            &json!({"knowledge_documents":records}),
            remove_doc(&doc),
        );
    }
}

#[test]
fn source_removal_checkpoints_each_live_citing_document_once_preserving_raw_metadata() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let source = SourceClip::new("Old", "https://old.invalid/", "Earlier", 1);
    let other = SourceClip::new("Keep", "https://keep.invalid/", "Excerpt", 4);
    let mut first = KnowledgeDocument::new("Old title", "Prior", 1);
    first.revise("Latest", "Current", vec![], 15);
    let mut first = json!(first);
    first["citations"] = json!([
        {"clip_id":source.id,"locator":"p. 1","extra":false},
        {"clip_id":other.id,"locator":"p. 2","new":{"amount":"BIG"}},
        {"clip_id":source.id,"locator":"p. 3","note":"Also here"}
    ]);
    first["links"] = json!([{"kind":"task","target_id":"t","label":"Task","ext":true}]);
    first["versions"][0]["old_detail"] = json!(true);
    first["future"] = json!({"state":"keep"});
    let mut second = json!(KnowledgeDocument::new("Another", "Body", 20));
    second["citations"] = json!([{"clip_id":source.id}]);
    let mut historical = first.clone();
    historical["id"] = json!("unaffected");
    historical["versions"][0]["citations"] = first["citations"].clone();
    historical["citations"] = json!([]);
    let bytes = json!({
        "threads":[],"source_clips":[other,source],
        "knowledge_documents":[first,second,historical],
        "new_field":{"value":"BIG"}
    })
    .to_string()
    .replace("\"BIG\"", "123456789012345678901234567890");
    fs::write(&path, &bytes).unwrap();
    save(&path, remove_clip(&source)).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("workspace.json.bak")).unwrap(),
        bytes
    );
    assert_eq!(saved.matches("123456789012345678901234567890").count(), 4);
    let disk: Value = serde_json::from_str(&saved).unwrap();
    let previous: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(disk["source_clips"], json!([other]));
    let docs = &disk["knowledge_documents"];
    let old = &previous["knowledge_documents"];
    assert_eq!(docs[0]["citations"], json!([old[0]["citations"][1]]));
    assert_eq!(docs[1]["citations"], json!([]));
    for i in [0usize, 1] {
        assert_eq!(docs[i]["updated_at_ms"], 30);
        let history = docs[i]["versions"].as_array().unwrap();
        assert_eq!(
            history.len(),
            old[i]["versions"].as_array().unwrap().len() + 1
        );
        assert_eq!(history[0]["citations"], old[i]["citations"]);
        assert_eq!(history[0]["recorded_at_ms"], old[i]["updated_at_ms"]);
    }
    assert_eq!(docs[0]["links"], old[0]["links"]);
    assert_eq!(docs[0]["future"], old[0]["future"]);
    assert_eq!(docs[0]["versions"][1], old[0]["versions"][0]);
    assert_eq!(docs[2], old[2]);
}

#[test]
fn invalid_sources_and_malformed_document_collections_never_partially_apply() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let source = SourceClip::new("Source", "https://source.invalid/", "Original", 1);
    let mut changed = source.clone();
    changed.excerpt = "Newer".into();
    let mut doc = json!(KnowledgeDocument::new("Document", "Body", 2));
    doc["citations"] = json!([{"clip_id":source.id}]);
    let mut blank = doc.clone();
    blank["id"] = json!("   ");
    for clips in [
        json!([changed]),
        json!([source, source]),
        json!([]),
        json!(null),
    ] {
        declined(
            &path,
            &json!({"source_clips":clips,"knowledge_documents":[doc]}),
            remove_clip(&source),
        );
    }
    for docs in [
        json!([doc, doc]),
        json!([doc, blank]),
        json!([doc, {}]),
        json!(null),
    ] {
        declined(
            &path,
            &json!({"source_clips":[source],"knowledge_documents":docs}),
            remove_clip(&source),
        );
    }
    fs::write(&path, json!({"source_clips":[source]}).to_string()).unwrap();
    save(&path, remove_clip(&source)).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved, json!({"source_clips":[]}));
}
