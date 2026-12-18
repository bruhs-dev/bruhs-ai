use super::*;
fn window(name: &str, used_percent: f64, resets_at: Option<i64>) -> QuotaWindow {
    QuotaWindow {
        window_id: None,
        duration_minutes: None,
        provider: "claude".into(),
        account: "current".into(),
        name: name.into(),
        used_percent,
        resets_at,
        observed_at: 100,
    }
}
#[test]
fn wait_for_every_exhausted_window_and_never_guess_missing_resets() {
    assert_eq!(
        reset_time(
            &[
                window("session", 100., Some(200)),
                window("week", 100., Some(400))
            ],
            "claude",
            100
        )
        .unwrap()
        .as_millis(),
        400_000
    );
    assert!(reset_time(&[window("session", 100., None)], "claude", 100).is_none());
    assert!(reset_time(&[window("session", 20., Some(200))], "claude", 100).is_none());
}
