use super::*;

fn sample() -> MobileUsageHistory {
    MobileUsageHistory {
        labels: (0..7).map(|i| format!("Jun {i}")).collect(),
        series: vec![MobileUsageSeries {
            provider: AgentProvider::Codex,
            sessions: 1,
            total: Default::default(),
            points: vec![
                (100, Some(1.)),
                (200, Some(2.)),
                (300, None),
                (0, Some(f64::NAN)),
                (400, Some(4.)),
                (50, Some(0.5)),
            ],
        }],
        ..Default::default()
    }
}

#[test]
fn estimates_break_at_unknown_points_and_missing_samples_remain_distinct() {
    let data = sample();
    let style = Style::new(280, ThemeMode::Dark);
    let paths = series_paths(&style, &data, true, 4., (280, 144), None);
    let filled: Vec<_> = paths
        .items
        .iter()
        .filter_map(|item| match item {
            DrawItem::Path {
                points,
                fill: Some(_),
                ..
            } => Some(points),
            _ => None,
        })
        .collect();
    assert_eq!(filled.len(), 2);
    assert_eq!(filled[0][0], (20., 109.));
    assert!(filled[0].iter().all(|p| p.0 <= 60.));
    assert_eq!(filled[1][0], (180., 4.));
    assert!(filled[1].iter().all(|p| p.0 >= 180.));
    assert!(point_text(&data, 2, true).ends_with("Unpriced"));
    assert!(point_text(&data, 3, true).ends_with("Unpriced"));
    assert!(point_text(&data, 3, false).ends_with("0 tokens"));
    assert!(point_text(&data, 6, false).ends_with("Unavailable"));
    assert_eq!(exact(u64::MAX), "18,446,744,073,709,551,615");
}

#[test]
fn taps_toggle_and_accessibility_steps_stay_in_bounds_until_reload() {
    let mut report = Report::default();
    assert!(report.update(Edit::Metric(Metric::Cost)));
    report.receive(Data::History(Box::new(sample())));
    report.plot_width.set(280);
    for (edit, expected) in [
        (Edit::Point(-1.), None),
        (Edit::Point(f64::NAN), None),
        (Edit::Point(280.), Some(6)),
        (Edit::Step(true), Some(6)),
        (Edit::Point(278.), None),
        (Edit::Step(false), Some(6)),
        (Edit::Point(0.), Some(0)),
        (Edit::Step(false), Some(0)),
        (Edit::Step(true), Some(1)),
        (Edit::Metric(Metric::Tokens), Some(1)),
    ] {
        assert!(!report.update(edit));
        assert_eq!(report.interval, expected);
    }
    assert!(report.update(Edit::Refresh));
    assert_eq!(report.interval, None);
    assert!(!report.update(Edit::Step(true)));
    assert_eq!(report.interval, None);
}
