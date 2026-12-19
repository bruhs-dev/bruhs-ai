use super::{memory_json, provenance, MemoryEntry, MemoryKind};
use bruhs_models::EpochMs;

#[test]
fn memory_provenance_names_the_run_or_the_owner_and_copies_as_json() {
    let mut entry = MemoryEntry {
        agent_id: "agent".into(),
        key: "invoice-42".into(),
        kind: MemoryKind::Progress,
        text: "Paid half.".into(),
        updated_at: EpochMs::UNIX_EPOCH,
        run_id: Some("0123456789abcdef".into()),
    };
    assert!(provenance(&entry).starts_with("From run 01234567 on "));
    entry.run_id = None;
    assert!(provenance(&entry).starts_with("Edited by you on "));
    let copied: serde_json::Value = serde_json::from_str(&memory_json(&[&entry])).unwrap();
    assert_eq!(copied[0]["key"], "invoice-42");
    assert_eq!(copied[0]["kind"], "progress");
}
