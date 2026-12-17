use super::*;

fn choices(text: &str) -> Result<Vec<KnowledgeLink>, SaveError> {
    candidates(&object(text)?, "current")
}

#[test]
fn knowledge_targets_use_desktop_keys_group_order_and_stable_identities() {
    let links = choices(
        r#"{
        "knowledge_documents":[
            {"id":"current","title":"Skip"},
            {"id":"z","title":"Draft 🍊","body_markdown":false,"versions":"unread"},
            {"id":"a","title":"Draft 🍊"}
        ],
        "work_items":[
            {"id":"current","title":"Task","status":"done","project_id":"z"},
            {"id":"z","title":"Next","description":{"private":true}}
        ],
        "projects":[{"id":"current","name":"Studio","title":false}],
        "meeting_cache":{
            "records":{
                "z":{"id":"z","title":"Late","started_at_ms":24.5,"ended_at_ms":null},
                "b":{"id":"b","title":"Beta","started_at_ms":12},
                "a":{"id":"a","title":"Alpha","started_at_ms":12,"ended_at_ms":13}
            },
            "transcripts":"unread",
            "fragments":false
        },
        "people_cache":{
            "records":[
                {"id":"z","display_name":"Zoë","voice_embedding":"unread"},
                {"id":"a","display_name":"Ada","observations":{"private":true}}
            ],
            "merge_archives":{"former":{"target_id":"a"}},
            "pending_creates":["z"]
        },
        "source_clips":[{"id":"ignored","title":"Only a citation"}],
        "meeting_notes":[{"id":"ignored","title":"Only a note"}],
        "threads":"unread"
    }"#,
    )
    .unwrap();
    let got: Vec<_> = links
        .iter()
        .map(|link| (link.kind, link.target_id.as_str(), link.label.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            (Kind::Document, "z", "Draft 🍊"),
            (Kind::Document, "a", "Draft 🍊"),
            (Kind::Task, "current", "Task"),
            (Kind::Task, "z", "Next"),
            (Kind::Project, "current", "Studio"),
            (Kind::Meeting, "z", "Late"),
            (Kind::Meeting, "a", "Alpha"),
            (Kind::Meeting, "b", "Beta"),
            (Kind::Person, "z", "Zoë"),
            (Kind::Person, "a", "Ada"),
        ]
    );
}

#[test]
fn knowledge_targets_allow_absent_collections_and_empty_legacy_snapshots() {
    for text in [
        "{}",
        r#"{"people_cache":{}}"#,
        r#"{"meeting_cache":{"records":{},"transcripts":{}}}"#,
        r#"{"knowledge_documents":[{"id":"current","title":"Self"}]}"#,
    ] {
        assert!(choices(text).unwrap().is_empty());
    }
}

#[test]
fn knowledge_targets_reject_ambiguous_live_or_retired_identities() {
    for text in [
        r#"{"knowledge_documents":[{"id":"current","title":"Old"},{"id":"current","title":"Renamed"}]}"#,
        r#"{"work_items":[{"id":"x","title":"A"},{"id":"x","title":"B"}]}"#,
        r#"{"projects":[{"id":"x","name":"A"},{"id":"x","name":"A"}]}"#,
        r#"{"projects":[{"id":"x","id":"y","name":"Ambiguous"}]}"#,
        r#"{"meeting_cache":{"records":{"x":{"id":"y","title":"A","started_at_ms":0}}}}"#,
        r#"{"meeting_cache":{"records":{"x":{},"x":{}}}}"#,
        r#"{"people_cache":{"records":[{"id":"z","display_name":"Z"},{"id":"z","display_name":"Z"}]}}"#,
        r#"{"people_cache":{"records":[{"id":"old","display_name":"Old"}],"merge_archives":{"old":{"target_id":"new"}}}}"#,
        r#"{"projects":[{"id":" ","name":"Missing"}]}"#,
    ] {
        assert!(matches!(choices(text), Err(SaveError::Conflict)), "{text}");
    }
}

#[test]
fn knowledge_targets_reject_bad_shapes_and_wrong_field_types() {
    for text in [
        r#"{"knowledge_documents":{}}"#,
        r#"{"work_items":[["x","Task"]]}"#,
        r#"{"work_items":[{"id":7,"title":"Task"}]}"#,
        r#"{"projects":[{"id":"x","title":"Wrong field"}]}"#,
        r#"{"projects":[{"id":"x","name":null}]}"#,
        r#"{"meeting_cache":{"records":[]}}"#,
        r#"{"meeting_cache":{"records":{"x":{"id":"x","title":"A","started_at_ms":"yesterday"}}}}"#,
        r#"{"meeting_cache":{"records":{"x":{"id":"x","title":"A","started_at_ms":8,"ended_at_ms":7}}}}"#,
        r#"{"people_cache":null}"#,
        r#"{"people_cache":{"records":[{"id":"x","name":"Wrong field"}]}}"#,
    ] {
        assert!(matches!(choices(text), Err(SaveError::Conflict)), "{text}");
    }
}
