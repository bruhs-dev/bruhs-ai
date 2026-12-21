use super::*;
use serde_json::json;
use std::fs;

fn read_knowledge(path: &Path) -> Documents {
    let Content::Knowledge(contents) = read(path, Page::Knowledge).unwrap() else {
        panic!("wrong library page");
    };
    contents
}

fn read_people(path: &Path) -> Vec<Arc<PersonProfile>> {
    let Content::People(people, ..) = read(path, Page::People).unwrap() else {
        panic!("wrong library page");
    };
    people
}

#[test]
fn missing_or_legacy_workspaces_show_empty_sections_without_writing() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    for bytes in [
        None,
        Some("{}"),
        Some(r#"{"threads":[],"people_cache":{}}"#),
    ] {
        if let Some(data) = bytes {
            fs::write(&path, data).unwrap();
        }
        let library = read_knowledge(&path);
        assert!(library.documents.is_empty() && library.sources.is_empty());
        assert!(library.document_index.matching("").is_empty());
        assert!(library.source_index.matching("").is_empty());
        assert!(read_people(&path).is_empty());
        assert_eq!(fs::read_to_string(&path).ok().as_deref(), bytes);
    }
    assert!(read(&path, Page::Chat).is_err());
}

#[test]
fn knowledge_keeps_records_and_builds_both_search_indexes_without_reading_people() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let first = KnowledgeDocument::new("First", "Résumé notes", 1);
    let second = KnowledgeDocument::new("Later", "More notes", 3);
    let mut source = SourceClip::new("Reference", "https://source.invalid/item", "Extract", 2);
    source.id.clone_from(&first.id);
    source.tags = vec!["Archive".into()];
    let bytes = serde_json::to_vec(&json!({
        "knowledge_documents":[first,second],
        "source_clips":[source],
        "people_cache":{"records":[{"id":"bad"}]},
        "threads":false,
    }))
    .unwrap();
    fs::write(&path, &bytes).unwrap();
    let library = read_knowledge(&path);
    let docs = &library.document_index;
    assert_eq!(docs.page(&docs.matching("notes"), 0)[0].id, second.id);
    assert_eq!(docs.page(&docs.matching("RÉSUMÉ"), 0)[0].id, first.id);
    let sources = &library.source_index;
    assert_eq!(
        sources.page(&sources.matching("#archive"), 0)[0].id,
        source.id
    );
    assert_eq!(sources.matching("source.invalid"), vec![0]);
    assert_eq!(library.documents, vec![first, second]);
    assert_eq!(library.sources, vec![source]);
    assert!(read(&path, Page::People).is_err());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn people_preserve_order_aliases_and_tracking_without_including_merge_archives() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut person = PersonProfile::new("Robin");
    person.tracked = false;
    person.aliases.push("Rob".into());
    let bytes = serde_json::to_vec(&json!({
        "knowledge_documents":false,
        "source_clips":[null],
        "people_cache":{
            "records":[person,{"id":"older","display_name":"Robin","created_at":1,"updated_at":2}],
            "pending_creates":["older"],
            "merge_archives":{"retired":{"source":PersonProfile::new("Retired")}}
        }
    }))
    .unwrap();
    fs::write(&path, &bytes).unwrap();
    let records = read_people(&path);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].as_ref(), &person);
    assert_eq!(records[1].id, "older");
    assert!(records[1].tracked);
    assert!(read(&path, Page::Knowledge).is_err());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn malformed_and_ambiguous_records_fail_the_requested_page_as_a_whole() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let doc = KnowledgeDocument::new("Title", "Text", 1);
    let clip = SourceClip::new("Title", "https://source.invalid/", "Text", 1);
    let person = PersonProfile::new("Person");
    for (page, name, mut record) in [
        (Page::Knowledge, "knowledge_documents", json!(doc)),
        (Page::Knowledge, "source_clips", json!(clip)),
        (Page::People, "records", json!(person)),
    ] {
        let mut invalid = vec![json!([record, record]), json!([record,{"id":"broken"}])];
        record["id"] = json!("  ");
        invalid.push(json!([record]));
        for records in invalid {
            let value = if page == Page::People {
                json!({"people_cache":{"records":records}})
            } else {
                json!({(name): records})
            };
            let bytes = serde_json::to_vec(&value).unwrap();
            fs::write(&path, &bytes).unwrap();
            assert!(read(&path, page).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
    for (page, data) in [
        (Page::Knowledge, r#"{"source_clips":[],"source_clips":[]}"#),
        (Page::Knowledge, r#"{"knowledge_documents":null}"#),
        (Page::People, r#"{"people_cache":[]}"#),
        (
            Page::People,
            r#"{"people_cache":{"records":[],"records":[]}}"#,
        ),
        (
            Page::People,
            r#"{"people_cache":{"records":[["p","Name",[],null,[],true,0,1]]}}"#,
        ),
    ] {
        fs::write(&path, data).unwrap();
        assert!(read(&path, page).is_err());
    }
}

#[test]
fn malformed_json_and_non_regular_sources_do_not_count_as_empty() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    for page in [Page::People, Page::Knowledge] {
        assert!(read(dir.path(), page).is_err());
        for bad in ["", "{", "null", "[]", "{} {}"] {
            fs::write(&path, bad).unwrap();
            assert!(read(&path, page).is_err());
        }
    }
    #[cfg(unix)]
    {
        fs::write(&path, "{}").unwrap();
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        assert!(read(&alias, Page::People).is_err());
        assert!(read(&alias, Page::Knowledge).is_err());
    }
}
