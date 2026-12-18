use super::*;

#[test]
fn task_delivery_requests_cannot_substitute_a_path_or_source_snapshot() {
    let request = serde_json::json!({
        "forge":"git_hub", "action":{"type":"comment","number":42,"body":"Owner review"},
        "timeout_seconds":5
    });
    assert!(serde_json::from_value::<TaskPrepareRequest>(request.clone()).is_ok());
    for field in ["path", "source_task", "task_id"] {
        let mut substituted = request.clone();
        substituted[field] = serde_json::json!("another-project");
        assert!(serde_json::from_value::<TaskPrepareRequest>(substituted).is_err());
    }
}

#[test]
fn checks_distinguish_failures_from_work_and_cancelled_checks() {
    let check = |state: &str, conclusion: Option<&str>| Check {
        name: "tests".into(),
        state: state.into(),
        conclusion: conclusion.map(str::to_owned),
        url: None,
    };
    assert!(check("COMPLETED", Some("FAILURE")).failed());
    assert!(check("IN_PROGRESS", None).pending());
    assert!(check("PENDING", None).pending());
    assert!(!check("COMPLETED", Some("CANCELLED")).failed());
    assert!(!check("COMPLETED", Some("SUCCESS")).pending());
}

#[test]
fn worktree_config_defaults_to_copy_on_write_and_keeps_paths_inside_the_repository() {
    let scripts: ProjectScripts = serde_json::from_str(r#"{"setup":[]}"#).unwrap();
    assert_eq!(scripts.worktree, WorktreeConfig::default());
    assert!(scripts.worktree.copy_on_write);

    let scripts: ProjectScripts = serde_json::from_str(
            r#"{"worktree":{"copy_on_write":false,"build_dirs":["vendor/bundle/","../up","/abs",".git/x","a/./b","web/.cache",""]}}"#,
        )
        .unwrap();
    assert!(!scripts.worktree.copy_on_write);
    assert_eq!(
        scripts.worktree.valid_build_dirs(),
        ["vendor/bundle", "web/.cache"]
    );
    assert!(serde_json::from_str::<ProjectScripts>(r#"{"worktree":{"clone":true}}"#).is_err());
    assert!(!is_repository_relative("a\\..\\b"));
    assert!(!is_repository_relative(".GIT"));
}

#[test]
fn review_guides_saved_with_stops_load_as_sections() {
    let saved = serde_json::json!({
        "diff_base_oid": "c".repeat(40), "model": "claude/sonnet",
        "head_oid": "a".repeat(40), "base_oid": "b".repeat(40),
        "stops": [{
            "title": "Store tokens per account", "summary": "Moves tokens into the keychain.",
            "attention": {"kind": "contract", "note": "Old token files are deleted."},
            "excerpts": [{"path": "auth.rs", "side": "old", "start": 3, "end": 4,
                "caption": "The file store", "code": "fn save()", "source_path": "old/auth.rs"}],
            "files": [{"source_side": "old", "path": "tokens.json", "note": "Removed."}],
            "questions": ["What happens offline?"],
            "notes": [{"path": "auth.rs", "line": 9, "title": "Retry", "body": "Runs once."}]
        }, {"title": "Docs", "summary": "Explains the move.", "attention": null}]
    });
    let guide: ReviewGuide = serde_json::from_value(saved).unwrap();
    let [first, second] = &guide.sections[..] else {
        panic!("expected two sections");
    };
    assert_eq!(first.intent, "Store tokens per account");
    assert_eq!(first.explanation, "Moves tokens into the keychain.");
    let decision = first.decision.as_ref().unwrap();
    assert_eq!(decision.kind, DecisionKind::Compatibility);
    assert_eq!(decision.question, "Old token files are deleted.");
    let snippet = &first.snippets[0];
    assert_eq!(
        (snippet.side, snippet.start, snippet.end),
        (GuideSide::Old, 3, 4)
    );
    assert_eq!(snippet.why, "The file store");
    assert_eq!(snippet.code, "fn save()");
    assert_eq!(snippet.source_path.as_deref(), Some("old/auth.rs"));
    assert_eq!(first.files[0].source_side, GuideSide::Old);
    assert_eq!(first.files[0].change, "Removed.");
    assert_eq!(first.suggested_questions, ["What happens offline?"]);
    assert_eq!(first.line_comments[0].line, 9);
    assert_eq!(first.line_comments[0].headline, "Retry");
    assert_eq!(first.line_comments[0].detail, "Runs once.");
    assert!(second.decision.is_none() && second.snippets.is_empty());

    let written = serde_json::to_value(&guide).unwrap();
    assert!(written.get("stops").is_none());
    assert_eq!(written["sections"][0]["decision"]["kind"], "compatibility");
    assert_eq!(
        written["sections"][0]["snippets"][0]["why"],
        "The file store"
    );
    let reread: ReviewGuide = serde_json::from_value(written).unwrap();
    assert_eq!(reread.sections[0].intent, first.intent);
}

#[test]
fn earlier_decision_kinds_map_onto_bruhs_review_concerns() {
    for (saved, kind) in [
        ("tradeoff", DecisionKind::Approach),
        ("contract", DecisionKind::Compatibility),
        ("product", DecisionKind::Behavior),
        ("risk", DecisionKind::Verification),
        ("accessibility", DecisionKind::Accessibility),
        ("security", DecisionKind::Security),
        ("privacy", DecisionKind::Privacy),
        ("performance", DecisionKind::Performance),
    ] {
        let parsed: DecisionKind = serde_json::from_value(serde_json::json!(saved)).unwrap();
        assert_eq!(parsed, kind, "{saved}");
    }
    assert!(serde_json::from_value::<DecisionKind>(serde_json::json!("vibes")).is_err());
}
