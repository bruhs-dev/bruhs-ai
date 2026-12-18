use super::{habit, recovery, sleep, workout, HealthEntryError};

#[test]
fn a_workout_needs_whole_minutes_in_a_day_then_an_activity() {
    let run = workout(" Run ", " 30 ", 7).unwrap();
    assert_eq!(
        (
            run.activity.as_str(),
            run.duration_minutes,
            run.occurred_at_ms
        ),
        ("Run", 30, 7)
    );
    assert_eq!(workout("Walk", "1", 0).unwrap().duration_minutes, 1);
    assert_eq!(workout("Walk", "1440", 0).unwrap().duration_minutes, 1_440);
    for minutes in ["0", "1441", "30.5", "-5", "abc", ""] {
        assert_eq!(
            workout("Run", minutes, 0).unwrap_err(),
            HealthEntryError::WorkoutMinutes,
            "{minutes:?}"
        );
    }
    // The minutes are checked first, then the activity.
    assert_eq!(
        workout(" ", "x", 0).unwrap_err(),
        HealthEntryError::WorkoutMinutes
    );
    assert_eq!(
        workout(" ", "30", 0).unwrap_err().to_string(),
        "Name the workout first."
    );
}

#[test]
fn sleep_needs_hours_in_a_day_then_a_quality_percent() {
    let night = sleep("7.5", "80", 9).unwrap();
    assert_eq!(
        (
            night.duration_minutes,
            night.quality_percent,
            night.ended_at_ms
        ),
        (450, 80, 9)
    );
    assert_eq!(sleep(" 24 ", "100", 0).unwrap().duration_minutes, 1_440);
    assert_eq!(sleep("8.5", "0", 0).unwrap().duration_minutes, 510);
    for hours in ["0", "0.001", "24.1", "-1", "NaN", "inf", "abc", ""] {
        assert_eq!(
            sleep(hours, "80", 0).unwrap_err(),
            HealthEntryError::SleepHours,
            "{hours:?}"
        );
    }
    for quality in ["101", "300", "-1", "80.5", "Quality", ""] {
        assert_eq!(
            sleep("8", quality, 0).unwrap_err(),
            HealthEntryError::SleepQuality,
            "{quality:?}"
        );
    }
    // The hours are checked first.
    assert_eq!(
        sleep("x", "x", 0).unwrap_err(),
        HealthEntryError::SleepHours
    );
}

#[test]
fn recovery_is_a_whole_percent() {
    assert_eq!(recovery("64", 3).unwrap().score_percent, 64);
    assert_eq!(recovery(" 0 ", 0).unwrap().score_percent, 0);
    assert_eq!(recovery("100", 0).unwrap().score_percent, 100);
    for score in ["101", "-1", "abc", ""] {
        assert_eq!(
            recovery(score, 0).unwrap_err(),
            HealthEntryError::RecoveryScore,
            "{score:?}"
        );
    }
}

#[test]
fn a_habit_needs_a_title_and_aims_for_five_days() {
    let walk = habit(" Walk after lunch ").unwrap();
    assert_eq!(walk.title, "Walk after lunch");
    assert_eq!(walk.target_days_per_week, 5);
    assert!(walk.completion_days.is_empty() && !walk.archived);
    assert_eq!(habit("  ").unwrap_err(), HealthEntryError::UnnamedHabit);
}

/// Each refusal's text is the notice both apps show.
#[test]
fn each_refusal_says_what_to_enter() {
    let messages = [
        HealthEntryError::WorkoutMinutes,
        HealthEntryError::UnnamedWorkout,
        HealthEntryError::SleepHours,
        HealthEntryError::SleepQuality,
        HealthEntryError::RecoveryScore,
        HealthEntryError::UnnamedHabit,
    ]
    .map(|error| error.to_string());
    assert_eq!(
        messages,
        [
            "Enter workout minutes from 1 to 1440.",
            "Name the workout first.",
            "Enter sleep hours from one minute to 24 hours.",
            "Enter sleep quality from 0 to 100.",
            "Enter a recovery score from 0 to 100.",
            "Name the habit first.",
        ]
    );
    for message in messages {
        assert!(
            !message.contains(['—', '–', ';']),
            "ui-standards: no dashes in {message:?}"
        );
    }
}
