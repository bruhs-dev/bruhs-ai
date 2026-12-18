use super::{account::jitter, stagger, FIRST_CHECK_MS, FIRST_CHECK_SPREAD_MS};
use std::time::Duration;

#[test]
fn jitter_and_first_checks_stay_in_range() {
    for _ in 0..1000 {
        assert!((-0.1..=0.1).contains(&jitter()));
    }
    let (low, high) = (
        Duration::from_millis(FIRST_CHECK_MS),
        Duration::from_millis(FIRST_CHECK_MS + FIRST_CHECK_SPREAD_MS),
    );
    for count in 1..=40 {
        let mut previous = Duration::ZERO;
        for index in 0..count {
            let first = stagger(index, count);
            assert!(low <= first && first < high, "{index}/{count}: {first:?}");
            assert!(first > previous, "{index}/{count}: {first:?}");
            previous = first;
        }
    }
}
