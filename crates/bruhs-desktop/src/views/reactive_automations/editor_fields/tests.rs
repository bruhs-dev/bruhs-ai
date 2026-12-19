use super::{busy_label, calendar_kind, parse_times, toggle_weekday, BusyPolicy, SourceKind};

#[test]
fn calendar_times_parse_from_a_comma_list_and_validate_before_save() {
    assert_eq!(parse_times(" 08:00, ,12:30 ,"), vec!["08:00", "12:30"]);
    assert_eq!(
        calendar_kind("08:00, 17:30", &[5, 1, 5], " Europe/Paris "),
        Ok(SourceKind::Calendar {
            times: vec!["08:00".into(), "17:30".into()],
            weekdays: vec![1, 5],
            time_zone: "Europe/Paris".into(),
        })
    );
    assert_eq!(
        calendar_kind("8:00", &[], "UTC"),
        Err("“8:00” is not a 24-hour HH:MM time.".into())
    );
    assert!(calendar_kind("", &[], "UTC").is_err());
    assert!(calendar_kind("08:00", &[], " ").is_err());
}

#[test]
fn weekday_toggles_stay_sorted_and_busy_labels_match_the_web() {
    let mut days = vec![3];
    toggle_weekday(&mut days, 1);
    toggle_weekday(&mut days, 7);
    assert_eq!(days, vec![1, 3, 7]);
    toggle_weekday(&mut days, 3);
    assert_eq!(days, vec![1, 7]);
    assert_eq!(
        busy_label(BusyPolicy::default()),
        "Wait, then handle new events together"
    );
    assert_eq!(
        busy_label(BusyPolicy::Restart),
        "Restart with the new event"
    );
}
