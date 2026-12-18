use super::schedule_occurrence;
use bruhs_time::{Resolved, Zoned};

#[test]
fn scheduled_repeated_hour_keeps_the_saved_offset_and_skipped_times_are_rejected() {
    let early = Zoned::parse_rfc3339("2032-11-07T01:30:00-05:00").unwrap();
    let late = Zoned::parse_rfc3339("2032-11-07T01:30:00-06:00").unwrap();
    for occurrences in [
        Resolved::Ambiguous(early, late),
        Resolved::Ambiguous(late, early),
    ] {
        assert_eq!(schedule_occurrence(occurrences, None), Ok(early));
        assert_eq!(
            schedule_occurrence(occurrences, Some(early.offset())),
            Ok(early)
        );
        assert_eq!(
            schedule_occurrence(occurrences, Some(late.offset())),
            Ok(late)
        );
    }
    assert!(schedule_occurrence(Resolved::Gap, None).is_err());
}
