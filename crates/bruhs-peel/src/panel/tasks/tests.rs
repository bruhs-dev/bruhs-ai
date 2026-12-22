use super::*;

fn timestamp(ms: i64) -> EpochMs {
    EpochMs::new(ms).expect("fixture time")
}

fn sample() -> Panel {
    let mut panel = Panel {
        width: 540,
        ..Panel::default()
    };
    let details = TaskDetails {
        subtitle: Some("Grove, Orchard".into()),
        timestamp: Some(timestamp(10_000)),
    };
    panel.presentation.details = Arc::new([("a".to_owned(), details)].into());
    let snapshot = Arc::new(Snapshot {
        version: 7,
        tasks: ["a", "b"]
            .map(|id| Task {
                id: id.into(),
                status: "Teamwork · Running".into(),
                label: "Verify".into(),
                running: true,
                log: "Hidden".into(),
            })
            .into(),
    });
    panel.rebuild_tasks(&snapshot, timestamp(0));
    panel.tasks = Some(snapshot);
    panel
}

#[test]
fn task_age_changes_on_prepare_at_the_next_visible_boundary_only() {
    let mut panel = sample();
    let id = panel.rows.items()[1].id;
    for (now, age, next) in [
        (0, "now", 70_000),
        (69_999, "now", 70_000),
        (70_000, "1m", 130_000),
        (3_609_999, "59m", 3_610_000),
        (3_610_000, "1h", 7_210_000),
        (86_410_000, "1d", 172_810_000),
        (3_456_010_000, "40d", 3_542_410_000),
        (10_000, "now", 70_000),
    ] {
        panel.prepare_task_rows(timestamp(now));
        let item = &panel.rows.items()[1];
        assert_eq!(item.id, id);
        assert_eq!(item.trailing.as_deref(), Some(age));
        assert!(!panel.presentation.needs_update(540, timestamp(next - 1)));
        assert!(panel.presentation.needs_update(540, timestamp(next)));
        assert!(panel.presentation.needs_update(340, timestamp(now)));
        assert_eq!(panel.tasks.as_ref().unwrap().version, 7);
    }
}

#[test]
fn task_summary_belongs_to_the_matching_task_and_excludes_the_log() {
    let mut panel = sample();
    let rows = panel.rows.items();
    let name = rows[1].display_text(", ");
    assert_eq!(name, "Teamwork  Verify, now, Running, Grove, Orchard");
    assert_eq!(rows[2].display_text(", "), "Teamwork  Verify, Running");
    let id = rows[1].id;
    let snapshot = Arc::get_mut(panel.tasks.as_mut().unwrap()).unwrap();
    snapshot.tasks.reverse();
    panel.width = 310;
    panel.prepare_task_rows(timestamp(1_000));
    let rows = panel.rows.items();
    assert!(rows[1].footer.is_none());
    assert_eq!(rows[2].id, id);
    assert_eq!(rows[2].footer.as_deref(), Some("Grove, Orchard"));
}
