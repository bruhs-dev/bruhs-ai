use super::*;

const NOW: EpochMs = match EpochMs::new(10 * SETTLED_AFTER_MS) {
    Ok(now) => now,
    Err(_) => panic!("in range"),
};

fn ago(age_ms: i64) -> EpochMs {
    EpochMs::new(NOW.as_millis() - age_ms).expect("in range")
}

fn meta(id: &str, age_ms: i64, pinned: bool, settled: bool) -> ThreadMeta<'_> {
    ThreadMeta {
        id,
        updated_at_ms: ago(age_ms),
        idle_settle_after_ms: Some(SETTLED_AFTER_MS),
        pinned,
        settled,
        pin_rank: None,
        active_rank: None,
        snoozed_until_ms: None,
    }
}

fn never(_: &str) -> bool {
    false
}

fn open_folds() -> FoldOpen {
    FoldOpen {
        working: true,
        snoozed: true,
        settled: true,
    }
}

#[test]
fn pinned_first_then_fresh_then_settled() {
    let threads = [
        meta("old", 3 * SETTLED_AFTER_MS, false, false),
        meta("pin", 1_000, true, false),
        meta("new", 2_000, false, false),
        meta("newer", 10, false, false),
    ];
    let order = sidebar_order(&threads, NOW, None, &never, &never, &never, true);
    assert_eq!(order.pinned, vec!["pin"]);
    assert_eq!(order.active, vec!["newer", "new"]);
    assert_eq!(order.settled, vec!["old"]);
    assert_eq!(
        order.flattened(open_folds()),
        vec!["pin", "newer", "new", "old"]
    );
    assert!(is_settled(
        &meta("oldpin", 5 * SETTLED_AFTER_MS, true, false),
        NOW,
        None,
        false,
        false
    ));
}

#[test]
fn working_thread_never_settles() {
    let t = meta("w", 3 * SETTLED_AFTER_MS, false, true);
    assert!(!is_settled(&t, NOW, None, true, false));
    let threads = [t];
    let order = sidebar_order(&threads, NOW, None, &|id| id == "w", &never, &never, true);
    assert_eq!(order.working, vec!["w"]);
    assert!(order.settled.is_empty());
}

#[test]
fn unread_stays_fresh_while_selected_settled_stays_in_place() {
    let old = meta("old", 3 * SETTLED_AFTER_MS, false, false);
    assert!(is_settled(&old, NOW, Some("old"), false, false));
    assert!(!is_settled(&old, NOW, None, false, true));
    assert!(is_settled(&old, NOW, None, false, false));
}

#[test]
fn manual_settled_flag_wins() {
    let fresh_but_settled = meta("s", 10, false, true);
    assert!(is_settled(&fresh_but_settled, NOW, None, false, false));
    assert!(is_settled(&fresh_but_settled, NOW, Some("s"), false, false));
    let pinned = meta("p", 10, true, true);
    assert!(is_settled(&pinned, NOW, None, false, false));
}

#[test]
fn age_rule_uses_24h() {
    let just_under = meta("a", SETTLED_AFTER_MS - 1, false, false);
    let exactly = meta("b", SETTLED_AFTER_MS, false, false);
    assert!(!is_settled(&just_under, NOW, None, false, false));
    assert!(is_settled(&exactly, NOW, None, false, false));
}

#[test]
fn relative_age_buckets() {
    assert_eq!(relative_age(ago(5_000), NOW), "now");
    assert_eq!(relative_age(ago(5 * 60_000), NOW), "5m");
    assert_eq!(relative_age(ago(3 * 3_600_000), NOW), "3h");
    assert_eq!(relative_age(ago(2 * 86_400_000), NOW), "2d");
    assert_eq!(relative_age(ago(15 * 86_400_000), NOW), "2w");
    assert_eq!(relative_age(ago(-5_000), NOW), "now");
}
