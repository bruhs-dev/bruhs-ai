use super::relative_next_run;
use ::core::prelude::v1::test;

#[test]
fn next_run_rounds_up_to_the_due_minute_then_to_hours_and_days() {
    use bruhs_models::EpochMs;
    let now = EpochMs::new(86_400_000).unwrap();
    for (offset, expected) in [
        (-60_000, "1m ago"),
        (0, "just now"),
        (1, "in under a minute"),
        (60_000, "in under a minute"),
        (60_001, "in 2m"),
        (59 * 60_000, "in 59m"),
        (60 * 60_000, "in 1h"),
        (90 * 60_000, "in 2h"),
        (24 * 3_600_000, "in 1d"),
    ] {
        let due = EpochMs::new(now.as_millis() + offset).unwrap();
        assert_eq!(relative_next_run(due, now), expected);
    }
}
