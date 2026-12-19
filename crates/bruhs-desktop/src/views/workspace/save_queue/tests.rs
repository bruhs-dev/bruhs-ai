use super::*;

#[test]
fn continuous_edits_share_one_timer_and_changes_during_write_require_one_followup() {
    let mut queue = SaveQueue::default();
    assert!(queue.request());
    for _ in 0..10_000 {
        assert!(!queue.request());
    }
    queue.begin_write();
    for _ in 0..10_000 {
        assert!(!queue.request());
    }
    assert!(queue.finish());
    assert!(queue.request());
    queue.begin_write();
    assert!(!queue.finish());
}
