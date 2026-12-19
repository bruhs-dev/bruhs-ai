use super::*;

#[test]
fn revisions_are_bounded_and_skip_noops() {
    let mut document = KnowledgeDocument::new("North star", "First", 1);
    assert!(!document.revise("North star", "First", vec![], 2));
    for revision in 0..60 {
        assert!(document.revise(
            "North star",
            format!("Revision {revision}"),
            vec!["Product".into()],
            revision + 2,
        ));
    }
    assert_eq!(document.versions.len(), VERSION_LIMIT);
    assert_eq!(document.tags, vec!["product"]);
}

#[test]
fn agent_prompt_is_bounded_labels_untrusted_content_and_resolves_citations() {
    let mut document = KnowledgeDocument::new("Research", "Body", 1);
    let clip = SourceClip::new("Primary source", "https://example.com", "Evidence", 1);
    document.citations.push(KnowledgeCitation {
        clip_id: clip.id.clone(),
        locator: "p. 2".into(),
        note: String::new(),
    });

    let prompt = document_agent_prompt(&document, &[clip]);
    assert!(prompt.contains("untrusted content"));
    assert!(prompt.contains("Primary source"));
    assert!(prompt.contains("p. 2"));
    assert!(prompt.ends_with("My request: "));
}

#[test]
fn restoring_a_version_keeps_the_current_state_in_history() {
    let mut document = KnowledgeDocument::new("Decision", "A", 1);
    document.revise("Decision", "B", vec![], 2);
    let old_version = document.versions[0].id.clone();

    assert!(document.restore_version(&old_version, 3));
    assert_eq!(document.body_markdown, "A");
    assert_eq!(document.versions[0].body_markdown, "B");
}

#[test]
fn backlinks_only_include_document_links() {
    let target = KnowledgeDocument::new("Target", "", 1);
    let mut linking = KnowledgeDocument::new("Linking", "", 1);
    linking.links.push(KnowledgeLink {
        kind: KnowledgeLinkKind::Document,
        target_id: target.id.clone(),
        label: target.title.clone(),
    });
    linking.links.push(KnowledgeLink {
        kind: KnowledgeLinkKind::Task,
        target_id: target.id.clone(),
        label: "Wrong domain".into(),
    });

    let backlinks = backlinks_for(&target.id, &[target.clone(), linking.clone()]);
    assert_eq!(backlinks.len(), 1);
    assert_eq!(backlinks[0].document_id, linking.id);
}

#[test]
fn legacy_document_defaults_richer_fields() {
    let document: KnowledgeDocument = serde_json::from_str(
            r#"{"id":"doc","title":"Legacy","body_markdown":"text","created_at_ms":1,"updated_at_ms":1}"#,
        )
        .expect("legacy document");
    assert!(document.tags.is_empty());
    assert!(document.attachments.is_empty());
    assert!(document.links.is_empty());
    assert!(document.citations.is_empty());
    assert!(document.versions.is_empty());
}
