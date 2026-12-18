use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[test]
fn power_is_read_at_most_once_a_minute_and_unknown_is_ac() {
    let cache = Mutex::new(None);
    let reads = AtomicUsize::new(0);
    let start = Instant::now();
    let read = |value| {
        reads.fetch_add(1, SeqCst);
        value
    };
    assert!(sampled(&cache, start, || read(Some(true))));
    assert!(sampled(&cache, start + Duration::from_secs(59), || read(
        Some(false)
    )));
    assert_eq!(reads.load(SeqCst), 1);
    assert!(!sampled(&cache, start + POWER_SAMPLE, || read(None)));
    assert_eq!(reads.load(SeqCst), 2);
}

#[tokio::test]
async fn manual_sleeps_resolve_only_when_advanced_past_their_deadline() {
    let clock = ManualClock::new();
    let before = (clock.instant(), clock.wall());
    let mut short = clock.sleep(Duration::from_secs(5));
    let mut long = clock.sleep(Duration::from_secs(30));
    assert_eq!(clock.sleepers(), (2, 2));
    assert_eq!(clock.next_deadline(), Some(Duration::from_secs(5)));
    clock.advance(Duration::from_secs(4));
    assert!(futures_util::poll!(&mut short).is_pending());
    clock.advance(Duration::from_secs(1));
    assert!(futures_util::poll!(&mut short).is_ready());
    assert!(futures_util::poll!(&mut long).is_pending());
    clock.jump_wall(Duration::from_secs(7200));
    assert!(futures_util::poll!(&mut long).is_pending());
    assert_eq!(clock.instant() - before.0, Duration::from_secs(5));
    assert_eq!(
        clock.wall().duration_since(before.1).unwrap(),
        Duration::from_secs(7205)
    );
    drop(long);
    assert_eq!(clock.sleepers(), (0, 2));
    assert_eq!(clock.next_deadline(), None);
}
