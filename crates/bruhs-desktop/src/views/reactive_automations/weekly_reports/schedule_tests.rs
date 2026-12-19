use super::{preset_cadence, weekly_schedule, WeeklyReportPreset, WeeklySchedule};

#[test]
fn fixed_weekly_schedule_validates_and_describes_the_slot() {
    assert_eq!(weekly_schedule(false, 1, "nope", ""), Ok(None));
    let slot = WeeklySchedule {
        weekday: 5,
        time: "16:30".into(),
        time_zone: "Europe/Paris".into(),
    };
    assert_eq!(
        weekly_schedule(true, 5, " 16:30 ", "Europe/Paris"),
        Ok(Some(slot.clone()))
    );
    assert!(weekly_schedule(true, 5, "4:30pm", "UTC").is_err());
    assert!(weekly_schedule(true, 5, "16:30", " ").is_err());
    assert_eq!(
        weekly_schedule(true, 0, "16:30", "UTC"),
        Err("Choose a weekday.".into())
    );
    let mut preset = WeeklyReportPreset {
        id: "p".into(),
        project_path: "/repo".into(),
        model: "m".into(),
        local_git: true,
        github_pull_requests: false,
        github_deployments: false,
        scheduled: true,
        schedule: None,
    };
    assert_eq!(preset_cadence(&preset), "Repeats every seven days");
    preset.schedule = Some(slot);
    assert_eq!(preset_cadence(&preset), "Fri at 16:30 (Europe/Paris)");
    preset.scheduled = false;
    assert_eq!(preset_cadence(&preset), "On demand");
}
