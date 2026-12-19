use super::*;
use crate::crew::{BruhAccess, BruhLook, BruhState, BruhStatus};

const LEVELS: [AccessLevel; 3] = [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full];

#[test]
fn the_copy_names_the_level_runs_actually_get() {
    for level in LEVELS {
        let phrase = level_phrase(level);
        for text in [
            event_policy(true, level),
            event_policy_line(true, level),
            event_policy_line(false, level),
            auto_run_note(level),
            access_summary(level).to_string(),
            run_reviewed_label(level),
        ] {
            assert!(text.contains(phrase), "{text}");
            assert!(
                !text.contains(['–', '—', '•', '·']) && !text.contains(" - "),
                "{text}"
            );
        }
    }
    assert_eq!(event_policy(false, AccessLevel::Full), REVIEW_EACH_EVENT);
    assert_eq!(
        event_policy_line(true, AccessLevel::Full),
        "Runs each event automatically at Full access."
    );
    assert!(!access_summary(AccessLevel::Full).contains("read"));
}

#[test]
fn an_agent_runs_at_its_bruhs_effective_level() {
    let snapshot = ReactiveSnapshot {
        bruhs: vec![BruhState {
            agent_id: "a".into(),
            name: "A".into(),
            look: BruhLook::default(),
            access: BruhAccess {
                level: AccessLevel::Ask,
                ..BruhAccess::default()
            },
            effort: None,
            status: BruhStatus::Asleep,
            next_wake_ms: None,
            unread: 0,
            computer: false,
            vault: Vec::new(),
            apps: Vec::new(),
            mail: Vec::new(),
        }],
        ..ReactiveSnapshot::default()
    };
    let level = |id: &str, model: &str| agent_run_level(Some(&snapshot), id, model);
    assert_eq!(level("a", "claude-sonnet-4-6"), AccessLevel::Ask);
    assert_eq!(level("a", "gpt-5.3-codex"), AccessLevel::ReadOnly);
    assert_eq!(level("new", "claude-sonnet-4-6"), AccessLevel::ReadOnly);
    assert_eq!(
        agent_run_level(None, "a", "claude-sonnet-4-6"),
        AccessLevel::ReadOnly
    );
    let mut saved = snapshot.clone();
    saved.agents = vec![crate::reactive::ReactiveAgent {
        id: "a".into(),
        name: "A".into(),
        instructions: String::new(),
        memory: String::new(),
        model: "claude-sonnet-4-6".into(),
        project_path: "/w".into(),
        enabled: true,
    }];
    assert_eq!(saved_agent_level(Some(&saved), "a"), AccessLevel::Ask);
    assert_eq!(saved_agent_level(Some(&saved), "b"), AccessLevel::ReadOnly);
}
