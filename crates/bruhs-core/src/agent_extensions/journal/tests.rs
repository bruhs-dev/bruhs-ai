use super::*;
use crate::agent_extensions::{record_at, snapshot_at, snapshot_for_period_at};

fn receipt(id: &str, at: i64, input: u64) -> UsageRecord {
    UsageRecord {
        id: id.into(),
        thread_id: "fixture".into(),
        session_id: Some("same-session".into()),
        model: "gpt-fixture".into(),
        project: "fixture".into(),
        at,
        input,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        requested_speed: Default::default(),
        cli_cost_usd: None,
    }
}

#[test]
fn warm_projection_tracks_appends_duplicates_and_atomic_replacement() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path();
    let now = bruhs_time::Timestamp::now().as_secs();
    record_at(path, receipt("first", now, 100)).unwrap();
    assert_eq!(
        snapshot_at(path).unwrap().by_model["gpt-fixture"].input,
        100
    );

    record_at(path, receipt("second", now, 50)).unwrap();
    record_at(path, receipt("first", now, 500)).unwrap();
    let fresh = snapshot_at(path).unwrap();
    assert_eq!(fresh.by_model["gpt-fixture"].input, 150);
    assert_eq!(fresh.by_model["gpt-fixture"].turns, 2);

    let mut replacement = bruhs_os::temp::NamedTempFile::new_in(path).unwrap();
    serde_json::to_writer(&mut replacement, &Entry::Turn(receipt("new", now, 30))).unwrap();
    replacement.persist(path.join(FILE)).unwrap();
    assert_eq!(snapshot_at(path).unwrap().by_model["gpt-fixture"].input, 30);
}

#[test]
fn warm_rolling_projection_expires_receipts_and_includes_late_writes() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path();
    let end = bruhs_time::Timestamp::now().as_secs();
    let read =
        |end| snapshot_for_period_at(path, UsageHistoryRange::Last24h { end }, None).unwrap();
    record_at(path, receipt("oldest", end - 86_400, 10)).unwrap();
    record_at(path, receipt("future", end + 1, 80)).unwrap();
    record_at(path, receipt("recent", end - 10, 20)).unwrap();
    assert_eq!(read(end).by_model["gpt-fixture"].input, 30);
    record_at(path, receipt("late", end - 15, 40)).unwrap();
    let now = read(end + 1);
    assert_eq!(now.by_model["gpt-fixture"].input, 60);
    assert_eq!(now.breakdown.sessions_by_provider["codex"], 1);
    assert_eq!(read(end + 2).by_model["gpt-fixture"].input, 140);
}
