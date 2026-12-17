use super::*;
use bruhs_os::temp::tempdir;
use serde_json::{json, Value};

fn edit(doc: &KnowledgeDocument, links: Vec<KnowledgeLink>) -> Change {
    Change::Revise {
        original: Arc::new(doc.clone()),
        revision: Revision::Links(links),
        now: 30,
    }
}

fn link(doc: &KnowledgeDocument) -> KnowledgeLink {
    KnowledgeLink {
        kind: KnowledgeLinkKind::Document,
        target_id: doc.id.clone(),
        label: doc.title.clone(),
    }
}

fn refused(path: &Path, data: &Value, change: Change) {
    let bytes = serde_json::to_vec(data).unwrap();
    fs::write(path, &bytes).unwrap();
    assert!(matches!(save(path, change), Err(SaveError::Conflict)));
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert!(!path.with_file_name("workspace.json.bak").exists());
}

#[test]
fn added_document_and_retained_missing_task_can_share_an_id_without_losing_raw_fields() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let target = KnowledgeDocument::new("Roadmap", "Current body", 2);
    let mut doc = KnowledgeDocument::new("Draft", "Earlier text", 10);
    doc.revise("Plan", "Current text", vec!["plan".into()], 20);
    let mut data = json!({"threads":[],"knowledge_documents":[doc,target]});
    let current = &mut data["knowledge_documents"][0];
    current["future"] = json!({"status":"preserve"});
    current["links"] = json!([
        {"kind":"task","target_id":target.id,"label":"Old label","future":{"exact":"LONG"}},
        {"kind":"meeting","target_id":"retired","label":"Old meeting","extension":1}
    ]);
    current["citations"] = json!([{"clip_id":"old","locator":"p. 3","future":"kept"}]);
    current["versions"][0]["extra"] = json!([true, 1]);
    let doc: KnowledgeDocument = serde_json::from_value(current.clone()).unwrap();
    let bytes = data
        .to_string()
        .replace("\"LONG\"", "123456789012345678901234567890");
    fs::write(&path, &bytes).unwrap();
    let new_link = link(&target);
    save(
        &path,
        edit(&doc, vec![new_link.clone(), doc.links[0].clone()]),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("workspace.json.bak")).unwrap(),
        bytes
    );
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(saved.matches("123456789012345678901234567890").count(), 2);
    let workspace: Value = serde_json::from_str(&saved).unwrap();
    let next = &workspace["knowledge_documents"][0];
    let original: Value = serde_json::from_str(&bytes).unwrap();
    let previous = &original["knowledge_documents"][0];
    assert_eq!(next["links"], json!([new_link, previous["links"][0]]));
    assert_eq!(next["citations"], previous["citations"]);
    assert_eq!(next["future"], previous["future"]);
    assert_eq!(next["updated_at_ms"], 30);
    assert_eq!(next["versions"][0]["links"], previous["links"]);
    assert_eq!(next["versions"][0]["citations"], previous["citations"]);
    assert_eq!(next["versions"][0]["recorded_at_ms"], 20);
    assert_eq!(next["versions"][1], previous["versions"][0]);
    assert_eq!(workspace["knowledge_documents"][1], json!(target));
}

#[test]
fn additions_require_the_live_kind_id_and_exact_title_and_cannot_link_to_self() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let doc = KnowledgeDocument::new("Plan", "Body", 10);
    let target = KnowledgeDocument::new("Original", "Target", 12);
    let state = json!({"threads":[],"knowledge_documents":[doc,target]});
    let add = link(&target);
    let mut kind = add.clone();
    kind.kind = KnowledgeLinkKind::Task;
    let mut wrong = add.clone();
    wrong.label = "Different title".into();
    let mut blank = add.clone();
    blank.target_id = " ".into();
    for selected in [
        vec![link(&doc)],
        vec![kind],
        vec![wrong],
        vec![blank],
        vec![add.clone(), add.clone()],
        vec![
            add.clone(),
            link(&KnowledgeDocument::new("Gone", "Text", 10)),
        ],
    ] {
        refused(&path, &state, edit(&doc, selected));
    }
    let mut renamed = target.clone();
    renamed.title = "Renamed".into();
    let mut changed = doc.clone();
    changed.body_markdown = "Newer edit".into();
    for records in [
        json!([doc]),
        json!([doc, renamed]),
        json!([doc, target, target]),
        json!([changed, target]),
    ] {
        refused(
            &path,
            &json!({"threads":[],"knowledge_documents":records}),
            edit(&doc, vec![add.clone()]),
        );
    }
}

#[test]
fn removals_keep_dangling_links_but_reject_relabeling_noops_and_ambiguity() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut doc = KnowledgeDocument::new("Plan", "Body", 10);
    let retained = link(&KnowledgeDocument::new("Missing", "Body", 1));
    let removed = link(&KnowledgeDocument::new("Dropped", "Body", 1));
    doc.links = vec![retained.clone(), removed];
    let state = json!({"threads":[],"knowledge_documents":[doc]});
    let mut relabeled = retained.clone();
    relabeled.label = "Replacement".into();
    refused(&path, &state, edit(&doc, vec![relabeled.clone()]));
    refused(&path, &state, edit(&doc, doc.links.clone()));
    refused(
        &path,
        &state,
        edit(&doc, vec![retained.clone(), retained.clone()]),
    );
    let mut ambiguous = doc.clone();
    ambiguous.links.push(relabeled);
    refused(
        &path,
        &json!({"threads":[],"knowledge_documents":[ambiguous]}),
        edit(&ambiguous, vec![]),
    );
    fs::write(&path, state.to_string()).unwrap();
    save(&path, edit(&doc, vec![retained.clone()])).unwrap();
    let disk: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(disk["knowledge_documents"][0]["links"], json!([retained]));
    assert_eq!(
        disk["knowledge_documents"][0]["versions"][0]["links"],
        json!(doc.links)
    );
}
