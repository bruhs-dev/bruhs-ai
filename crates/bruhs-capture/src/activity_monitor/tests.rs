use super::*;

/// Just verify constants are sensible.
#[test]
fn activity_thresholds_are_sensible() {
    const { assert!(POLL_INTERVAL_SECS <= START_ACTIVITY_SECS) };
    const { assert!(RMS_THRESHOLD > 0.0) };
    const { assert!(RMS_THRESHOLD < 1.0) };
}

#[test]
fn wall_clock_ms_is_plausible() {
    let ms = wall_clock_ms();
    // Any timestamp after 2024-01-01 is fine.
    assert!(ms > 1_704_067_200_000.0);
}
