use super::*;
use bruhs_models::HealthEntryError;

fn draft(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| (*v).to_owned()).collect()
}

#[test]
fn forms_keep_shared_field_order_labels_placeholders_and_actions() {
    for (kind, submit, fields) in [
        (
            Kind::Workout,
            "Log",
            vec![health_copy::WORKOUT_ACTIVITY, health_copy::WORKOUT_MINUTES],
        ),
        (
            Kind::Sleep,
            "Sleep",
            vec![health_copy::SLEEP_HOURS, health_copy::SLEEP_QUALITY],
        ),
        (
            Kind::Recovery,
            "Recovery",
            vec![health_copy::RECOVERY_SCORE],
        ),
        (Kind::Habit, "Add", vec![health_copy::HABIT_TITLE]),
    ] {
        let form = form(kind);
        assert_eq!(form.submit, submit);
        assert_eq!(form.fields.len(), fields.len());
        for (field, expected) in form.fields.iter().zip(fields) {
            assert_eq!(field.label, expected.label);
            assert_eq!(field.placeholder, expected.placeholder);
        }
    }
}

#[test]
fn invalid_fields_preserve_prior_data_and_use_shared_error_order() {
    let mut data = LifeContext::default();
    add(&mut data, Kind::Recovery, &draft(&["70"]), 21).unwrap();
    let before = data.clone();
    for (kind, values, error) in [
        (
            Kind::Workout,
            &[" ", "0"][..],
            HealthEntryError::WorkoutMinutes,
        ),
        (
            Kind::Workout,
            &["Walk", "1441"],
            HealthEntryError::WorkoutMinutes,
        ),
        (
            Kind::Workout,
            &["Walk", "2.5"],
            HealthEntryError::WorkoutMinutes,
        ),
        (
            Kind::Workout,
            &[" ", "10"],
            HealthEntryError::UnnamedWorkout,
        ),
        (Kind::Sleep, &["NaN", "101"], HealthEntryError::SleepHours),
        (Kind::Sleep, &["0.001", "80"], HealthEntryError::SleepHours),
        (Kind::Sleep, &["24.1", "80"], HealthEntryError::SleepHours),
        (Kind::Sleep, &["8", "101"], HealthEntryError::SleepQuality),
        (Kind::Sleep, &["8"], HealthEntryError::SleepQuality),
        (Kind::Recovery, &["-1"], HealthEntryError::RecoveryScore),
        (Kind::Recovery, &["101"], HealthEntryError::RecoveryScore),
        (Kind::Habit, &["  "], HealthEntryError::UnnamedHabit),
    ] {
        assert_eq!(
            add(&mut data, kind, &draft(values), 42),
            Err(error.to_string())
        );
        assert_eq!(data, before);
    }
}

#[test]
fn health_projects_latest_six_workouts_counts_and_recovery_in_entry_order() {
    let mut data = LifeContext::default();
    assert_eq!(
        summary(&data).line,
        "Workouts logged 0; latest recovery Not logged; active habits 0"
    );
    for day in 1..=7 {
        let values = [format!(" Run {day} "), day.to_string()];
        assert_eq!(
            add(&mut data, Kind::Workout, &values, day),
            Ok(String::new())
        );
    }
    assert_eq!(data.health.workouts[0].occurred_at_ms, 7);
    let rows = records(&data, Kind::Workout, 8);
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0].title, "Run 7");
    assert_eq!(rows[0].detail, "7 min, effort 5/10");
    assert_eq!(rows[5].title, "Run 2");
    assert!(rows.iter().all(|r| r.operation.is_none()));
    add(&mut data, Kind::Sleep, &draft(&["8.5", "75"]), 9).unwrap();
    let night = &data.health.sleep[0];
    assert_eq!(
        (
            night.ended_at_ms,
            night.duration_minutes,
            night.quality_percent
        ),
        (9, 510, 75)
    );
    add(&mut data, Kind::Recovery, &draft(&["0"]), 10).unwrap();
    add(&mut data, Kind::Recovery, &draft(&["100"]), 11).unwrap();
    assert_eq!(data.health.recovery[0].recorded_at_ms, 11);
    assert_eq!(data.health.updated_at_ms, 11);
    assert_eq!(
        summary(&data).line,
        "Workouts logged 7; latest recovery 100%; active habits 0"
    );
    for kind in [Kind::Sleep, Kind::Recovery] {
        let rows = records(&data, kind, 12);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].detail, "1 sleep log, 2 recovery logs");
        assert!(rows[0].operation.is_none());
    }
}

#[test]
fn habit_actions_use_record_identity_and_only_change_the_requested_day() {
    let mut data = LifeContext::default();
    add(&mut data, Kind::Habit, &draft(&["Stretch"]), 1).unwrap();
    let first = records(&data, Kind::Habit, 1).pop().unwrap();
    assert_eq!(first.detail, "Mark done");
    let toggle = first.operation.unwrap();
    add(&mut data, Kind::Habit, &draft(&[" Stretch "]), 2).unwrap();
    assert_eq!(data.health.habits[0].target_days_per_week, 5);
    apply(&mut data, &toggle, 86_399_999).unwrap();
    let rows = records(&data, Kind::Habit, 86_399_999);
    assert_eq!(rows[0].title, "Stretch");
    assert_eq!(rows[0].detail, "Mark done");
    assert_eq!(rows[1].detail, "Done today");
    assert_eq!(
        records(&data, Kind::Habit, 86_400_000)[1].detail,
        "Mark done"
    );
    apply(&mut data, &toggle, 86_400_000).unwrap();
    assert_eq!(data.health.habits[1].completion_days, [0, 1]);
    apply(&mut data, &toggle, 86_400_001).unwrap();
    assert_eq!(data.health.habits[1].completion_days, [0]);
    assert_eq!(data.health.updated_at_ms, 86_400_001);
    data.health.habits[1].archived = true;
    assert_eq!(records(&data, Kind::Habit, 0).len(), 1);
    assert!(summary(&data).line.ends_with("active habits 1"));
    let before = data.clone();
    assert!(apply(&mut data, &toggle, 0).is_err());
    assert_eq!(data, before);
    data.health.habits[1].archived = false;
    data.health.habits.push(data.health.habits[1].clone());
    let before = data.clone();
    assert!(apply(&mut data, &toggle, 0).is_err());
    assert_eq!(data, before);
}
