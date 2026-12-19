use super::*;

#[test]
fn retargets_from_the_visible_value_and_settles() {
    let mut number = AnimatedNumber::default();
    let start = Instant::now();
    assert!(number.update(Some(10.), start, false).is_none());
    let _ = number.update(Some(30.), start, false);
    let halfway = start + DURATION / 2;
    let visible = number.update(Some(30.), halfway, false).unwrap();
    assert!(visible > 10. && visible < 30.);
    let retargeted = number.update(Some(5.), halfway, false).unwrap();
    assert!((retargeted - visible).abs() < f64::EPSILON);
    let falling = number
        .update(Some(5.), halfway + DURATION / 2, false)
        .unwrap();
    assert!(falling < visible && falling > 5.);
    assert!(number.update(Some(5.), halfway + DURATION, false).is_none());
}

#[test]
fn reduced_motion_and_missing_values_clear_the_transition() {
    let mut number = AnimatedNumber::default();
    let now = Instant::now();
    assert!(number.update(Some(10.), now, false).is_none());
    assert!(number.update(Some(20.), now, false).is_some());
    assert!(number.update(Some(20.), now, true).is_none());
    assert!(number.update(Some(20.), now, false).is_none());
    assert!(number.update(None, now, false).is_none());
    assert!(number.update(Some(40.), now, false).is_none());
}
