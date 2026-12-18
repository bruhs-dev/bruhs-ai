use super::*;

#[test]
fn picker_parsing_preserves_browser_and_native_whitespace_rules() {
    assert_eq!(parse_iso_date(" 2024-02-29 "), None);
    assert_eq!(parse_iso_datetime(" 2024-02-29 T09:30:15 "), None);
    assert_eq!(
        parse_trimmed_iso_datetime(" 2024-02-29 T09:30:15 "),
        Some((2024, 2, 29, 9, 30)),
    );
    assert_eq!(
        parse_iso_datetime("0001-01-01T00:00"),
        Some((1, 1, 1, 0, 0))
    );
    assert_eq!(parse_iso_datetime("2024-02-29T24:00"), None);
    assert_eq!(parse_iso_datetime("2024-02-29T00:60"), None);
}

#[test]
fn month_grid_handles_leap_years_and_adjacent_years() {
    let february = month_grid(2024, 2, false);
    assert_eq!(february.len(), 35);
    assert_eq!(february[4], Some((2024, 2, 1)));
    assert_eq!(february[32], Some((2024, 2, 29)));
    assert_eq!(february[34], None);
    assert_eq!(month_grid(2026, 1, true)[0], Some((2025, 12, 28)));
    assert_eq!(month_grid(1, 1, true)[0], None);
    assert_eq!(month_grid(9999, 12, true)[41], None);
    assert!(month_grid(2026, 13, true).iter().all(Option::is_none));
}
