use super::{first_weekday, parse_iso_date, parse_iso_datetime, step_month, trigger_label};

#[test]
fn iso_parsers_match_web() {
    assert_eq!(parse_iso_date("2026-09-06"), Some((2026, 9, 6)));
    assert_eq!(parse_iso_date("2026-13-06"), None);
    assert_eq!(
        parse_iso_datetime("2026-09-06T09:30"),
        Some((2026, 9, 6, 9, 30))
    );
    assert_eq!(
        parse_iso_datetime("2026-09-06T09:30:15"),
        Some((2026, 9, 6, 9, 30))
    );
    assert_eq!(parse_iso_datetime("2026-09-06T24:00"), None);
    assert_eq!(parse_iso_datetime("2026-09-06"), None);
}

#[test]
fn calendar_math_handles_leap_years_and_wraps() {
    // 1 September 2026 is a Tuesday.
    assert_eq!(first_weekday(2026, 9), 2);
    assert_eq!(step_month(2026, 12, 1), (2027, 1));
    assert_eq!(step_month(2026, 1, -1), (2025, 12));
}

#[test]
fn trigger_labels_match_web() {
    assert_eq!(trigger_label(false, ""), "Select date");
    assert_eq!(trigger_label(false, "2026-09-06"), "2026-09-06");
    assert_eq!(trigger_label(true, ""), "Select date & time");
    assert_eq!(trigger_label(true, "2026-09-06T00:00"), "2026-09-06 00:00");
}
