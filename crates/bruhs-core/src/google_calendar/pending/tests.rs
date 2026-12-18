use super::*;

#[test]
fn insert_then_take_returns_entry() {
    let cache = PendingPkceCache::new();
    cache.insert("state-1".into(), "verifier-1".into(), 1_000);
    let got = cache.take("state-1", 2_000).unwrap();
    assert_eq!(got.verifier, "verifier-1");
    assert_eq!(got.created_at_ms, 1_000);
}

#[test]
fn take_is_single_use() {
    let cache = PendingPkceCache::new();
    cache.insert("state-1".into(), "v".into(), 0);
    assert!(cache.take("state-1", 1_000).is_some());
    assert!(cache.take("state-1", 1_000).is_none());
}

#[test]
fn stale_entry_returns_none() {
    let cache = PendingPkceCache::new();
    cache.insert("state-1".into(), "v".into(), 0);
    // 5min + 1ms later → stale
    assert!(cache.take("state-1", 5 * 60 * 1000 + 1).is_none());
}

#[test]
fn insert_sweeps_stale_entries() {
    let cache = PendingPkceCache::new();
    cache.insert("old".into(), "v".into(), 0);
    // Insert later than the TTL — this should sweep "old".
    cache.insert("new".into(), "v2".into(), 5 * 60 * 1000 + 1);
    assert!(cache.take("old", 5 * 60 * 1000 + 1).is_none());
    assert!(cache.take("new", 5 * 60 * 1000 + 1).is_some());
}

#[test]
fn unknown_state_returns_none() {
    let cache = PendingPkceCache::new();
    assert!(cache.take("never-inserted", 0).is_none());
}
