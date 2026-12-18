use super::*;
#[test]
fn panel_motion_reverses_in_place_and_reduced_motion_finishes_immediately() {
    let mut motion = Motion::default();
    let start = Instant::now();
    assert_eq!(motion.sample(false, start, 200), 0.0);
    assert_eq!(motion.sample(true, start, 200), 0.0);
    let mid = start + std::time::Duration::from_millis(100);
    let halfway = motion.sample(true, mid, 200);
    assert!(halfway > 0.0 && halfway < 1.0);
    assert_eq!(motion.sample(false, mid, 200), halfway);
    assert_eq!(motion.sample(false, mid, 0), 0.0);
    assert!(!motion.running());
}
