use super::*;

/// BNLE-83: a page that isn't the owner's can't change a bruh's own
/// memory entries, and isn't sent them either, as it isn't sent the
/// bruh's memory.
#[test]
fn other_pages_are_not_sent_memory_entries() {
    let snapshot = ReactiveSnapshot {
        memories: vec![MemoryEntry {
            agent_id: "a".into(),
            key: "acme".into(),
            kind: MemoryKind::Note,
            text: "Entry canary.".into(),
            updated_at: EpochMs::saturating_from_i64(1),
            run_id: None,
        }],
        ..ReactiveSnapshot::default()
    };
    assert!(snapshot.without_owner_details().memories.is_empty());
}
