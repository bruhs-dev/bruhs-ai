use super::*;

fn ms(v: i64) -> EpochMs {
    EpochMs::new(v).unwrap()
}

#[test]
fn f64_conversions_are_lossless_and_reject_non_finite() {
    assert_eq!(
        EpochMs::try_from(1_700_000_000_123.0),
        Ok(ms(1_700_000_000_123))
    );
    assert_eq!(ms(1_700_000_000_123).as_f64(), 1_700_000_000_123.0);
    assert_eq!(EpochMs::try_from(f64::NAN), Err(EpochMsError::NotFinite));
    assert_eq!(
        EpochMs::try_from(f64::INFINITY),
        Err(EpochMsError::NotFinite)
    );
    assert_eq!(
        EpochMs::try_from(f64::NEG_INFINITY),
        Err(EpochMsError::NotFinite)
    );
    assert_eq!(EpochMs::try_from(1.5), Err(EpochMsError::Fractional));
    assert_eq!(EpochMs::from_f64_floor(1.5), Ok(ms(1)));
    assert_eq!(EpochMs::from_f64_floor(-1.5), Ok(ms(-2)));
    assert_eq!(
        EpochMs::try_from(2f64.powi(53)),
        Err(EpochMsError::OutOfRange)
    );
    assert_eq!(
        EpochMs::new(MAX_EPOCH_MS + 1),
        Err(EpochMsError::OutOfRange)
    );
    assert_eq!(
        EpochMs::new(-MAX_EPOCH_MS).map(EpochMs::as_f64),
        Ok(-MAX_EPOCH_MS_F64)
    );
    for v in [0, 1, -1, 1_700_000_000_000, MAX_EPOCH_MS, -MAX_EPOCH_MS] {
        let t = ms(v);
        assert_eq!(EpochMs::try_from(t.as_f64()), Ok(t), "{v}");
        assert_eq!(i64::from(t), v);
    }
}

#[test]
fn saturating_from_f64_floors_clamps_and_reads_nan_as_the_epoch() {
    let f = |v: f64| EpochMs::saturating_from_f64(v).as_millis();
    // Real clocks: identical to the `as i64` this replaces.
    for v in [0.0, 1.0, 1_700_000_000_123.0, 1_700_000_000_123.9] {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the old behavior under test"
        )]
        let old = v as i64;
        assert_eq!(f(v), old, "{v}");
    }
    assert_eq!(f(-1.5), -2, "pre-1970 fractions floor");
    assert_eq!(f(f64::NAN), 0);
    assert_eq!(f(f64::INFINITY), MAX_EPOCH_MS);
    assert_eq!(f(f64::NEG_INFINITY), -MAX_EPOCH_MS);
    assert_eq!(f(1e300), MAX_EPOCH_MS);
}

#[test]
fn saturating_from_i64_keeps_real_timestamps_and_clamps_the_rest() {
    let f = |v: i64| EpochMs::saturating_from_i64(v);
    for v in [0, 1, -1, 1_700_000_000_123, MAX_EPOCH_MS, -MAX_EPOCH_MS] {
        assert_eq!(f(v).as_millis(), v);
        assert_eq!(f(v).as_f64(), ms(v).as_f64());
    }
    assert_eq!(f(MAX_EPOCH_MS + 1).as_millis(), MAX_EPOCH_MS);
    assert_eq!(f(i64::MAX).as_millis(), MAX_EPOCH_MS);
    assert_eq!(f(i64::MIN).as_millis(), -MAX_EPOCH_MS);
    assert_eq!(f(i64::MAX).as_f64(), MAX_EPOCH_MS_F64);
}

#[test]
fn now_reads_the_system_clock() {
    let before = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let now = EpochMs::now().as_millis();
    assert!(now >= before && now - before < 60_000, "{before} {now}");
}

#[test]
fn serde_writes_integers_and_reads_numbers() {
    assert_eq!(
        serde_json::to_string(&ms(1_700_000_000_000)).unwrap(),
        "1700000000000"
    );
    for (json, want) in [
        ("1700000000000", 1_700_000_000_000),
        ("1700000000000.0", 1_700_000_000_000),
        ("1700000000000.9", 1_700_000_000_000),
        ("-5", -5),
    ] {
        assert_eq!(
            serde_json::from_str::<EpochMs>(json).unwrap(),
            ms(want),
            "{json}"
        );
    }
    assert!(serde_json::from_str::<EpochMs>("\"1700000000000\"").is_err());
    assert!(serde_json::from_str::<EpochMs>("9007199254740992").is_err());
    assert!(serde_json::from_str::<EpochMs>("18446744073709551615").is_err());
}

#[test]
fn legacy_strings_read_as_numbers_or_the_epoch() {
    #[derive(Deserialize)]
    struct Row {
        #[serde(deserialize_with = "deserialize_legacy")]
        at: EpochMs,
    }
    for (json, want) in [
        (r#"{"at":1700000000000}"#, 1_700_000_000_000),
        (r#"{"at":1700000000000.0}"#, 1_700_000_000_000),
        (r#"{"at":"1700000000000"}"#, 1_700_000_000_000),
        (r#"{"at":" 1700000000000.4 "}"#, 1_700_000_000_000),
        (r#"{"at":"now"}"#, 0),
        (r#"{"at":""}"#, 0),
        (r#"{"at":"NaN"}"#, 0),
    ] {
        let row: Row = serde_json::from_str(json).unwrap();
        assert_eq!(row.at, ms(want), "{json}");
    }
    assert!(serde_json::from_str::<Row>(r#"{"at":null}"#).is_err());
}

#[test]
fn days_in_month_handles_leap_years() {
    // Desktop `date_picker_ui` cases.
    assert_eq!(days_in_month(2024, 2), Some(29));
    assert_eq!(days_in_month(2026, 2), Some(28));
    assert_eq!(days_in_month(2026, 12), Some(31));
    assert_eq!(days_in_month(1900, 2), Some(28));
    assert_eq!(days_in_month(2000, 2), Some(29));
    assert_eq!(days_in_month(2026, 4), Some(30));
    assert_eq!(days_in_month(2026, 0), None);
    assert_eq!(days_in_month(2026, 13), None);
}

#[test]
fn compact_style_matches_web_sidebar() {
    // Web `format::relative_time` cases.
    let now = ms(1_700_000_000_000);
    let ago = |d: i64| ms(now.as_millis() - d);
    let f = |then| format_relative_ms(then, now, RelativeTimeStyle::Compact);
    assert_eq!(f(ago(20_000)), "now");
    assert_eq!(f(ago(5 * 60_000)), "5m");
    assert_eq!(f(ago(3 * 3_600_000)), "3h");
    assert_eq!(f(ago(2 * 86_400_000)), "2d");
    assert_eq!(f(ago(40 * 86_400_000)), "5w");
    // Desktop `sidebar_order::relative_age` cases.
    assert_eq!(f(ago(5_000)), "now");
    assert_eq!(f(ago(15 * 86_400_000)), "2w");
    assert_eq!(f(ms(now.as_millis() + 5_000)), "now");
    assert_eq!(f(ago(59_999)), "now");
    assert_eq!(f(ago(60_000)), "1m");
}

#[test]
fn compact_days_style_matches_web_tasks_panel() {
    let now = ms(1_700_000_000_000);
    let ago = |d: i64| ms(now.as_millis() - d);
    let f = |then| format_relative_ms(then, now, RelativeTimeStyle::CompactDays);
    assert_eq!(f(ago(30_000)), "now");
    assert_eq!(f(ago(3 * 60_000)), "3m");
    assert_eq!(f(ago(2 * 3_600_000)), "2h");
    assert_eq!(f(ago(40 * 86_400_000)), "40d");
    assert_eq!(f(ms(now.as_millis() + 90_000)), "now");
}

#[test]
fn ago_style_matches_web_google_calendar_settings() {
    let f = |then: i64, now: i64| format_relative_ms(ms(then), ms(now), RelativeTimeStyle::Ago);
    // Desktop `meetings_hub::format_relative_ms` cases.
    assert_eq!(f(0, 3_000), "just now");
    assert_eq!(f(0, 90_000), "1m ago");
    assert_eq!(f(0, 12_000), "12s ago");
    assert_eq!(f(0, 2 * 3_600_000), "2h ago");
    assert_eq!(f(0, 3 * 86_400_000), "3d ago");
    assert_eq!(f(10_000, 0), "just now");
}
