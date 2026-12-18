use super::local_datetime_ms;

#[test]
fn picked_times_read_as_local_time_like_the_web() {
    let expected = bruhs_time::DateTime::new(2026, 11, 17, 9, 30, 0)
        .expect("a valid date")
        .in_local()
        .earliest()
        .map(|at| at.as_millis());
    assert_eq!(local_datetime_ms("2026-11-17T09:30"), expected);
    assert_eq!(local_datetime_ms(""), None);
    assert_eq!(local_datetime_ms("2026-13-01T09:00"), None);
}
