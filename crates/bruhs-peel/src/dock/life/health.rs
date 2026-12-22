use super::{Field, Form, Kind, LifeContext, Operation, Record};
use bruhs_models::{health_copy, health_entry, HealthField};

#[cfg(test)]
mod tests;

pub(super) fn form(kind: Kind) -> Form {
    const fn field(words: HealthField) -> Field {
        Field {
            caption: None,
            label: words.label,
            placeholder: words.placeholder,
        }
    }
    match kind {
        Kind::Workout => Form {
            title: "Workout",
            submit: health_copy::LOG_WORKOUT,
            fields: const {
                &[
                    field(health_copy::WORKOUT_ACTIVITY),
                    field(health_copy::WORKOUT_MINUTES),
                ]
            },
        },
        Kind::Sleep => Form {
            title: "Sleep",
            submit: health_copy::LOG_SLEEP,
            fields: const {
                &[
                    field(health_copy::SLEEP_HOURS),
                    field(health_copy::SLEEP_QUALITY),
                ]
            },
        },
        Kind::Recovery => Form {
            title: "Recovery",
            submit: health_copy::LOG_RECOVERY,
            fields: const { &[field(health_copy::RECOVERY_SCORE)] },
        },
        Kind::Habit => Form {
            title: "Habits",
            submit: health_copy::ADD_HABIT,
            fields: const { &[field(health_copy::HABIT_TITLE)] },
        },
        _ => unreachable!("finance form requested from Health"),
    }
}

pub(super) fn records(data: &LifeContext, kind: Kind, now: i64) -> Vec<Record> {
    let health = &data.health;
    match kind {
        Kind::Workout => health
            .workouts
            .iter()
            .take(6)
            .map(|workout| Record {
                title: workout.activity.clone(),
                detail: format!(
                    "{} min, effort {}/10",
                    workout.duration_minutes, workout.perceived_exertion
                ),
                operation: None,
            })
            .collect(),
        Kind::Sleep | Kind::Recovery => vec![Record {
            title: "Sleep & recovery".into(),
            detail: health.sleep_and_recovery_summary(),
            operation: None,
        }],
        Kind::Habit => {
            let today = now.div_euclid(86_400_000);
            health
                .habits
                .iter()
                .filter(|habit| !habit.archived)
                .map(|habit| {
                    let done = habit.completion_days.contains(&today);
                    Record {
                        title: habit.title.clone(),
                        detail: if done { "Done today" } else { "Mark done" }.into(),
                        operation: Some(Operation::ToggleHabit {
                            id: habit.id.clone(),
                            done,
                        }),
                    }
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

pub(super) fn summary(data: &LifeContext) -> super::Summary {
    let health = &data.health;
    let recovery = health.recovery.first().map_or_else(
        || "Not logged".to_owned(),
        |log| format!("{}%", log.score_percent),
    );
    let active = health.habits.iter().filter(|habit| !habit.archived).count();
    let workouts = health.workouts.len();
    super::Summary {
        line: format!(
            "Workouts logged {workouts}; latest recovery {recovery}; active habits {active}"
        ),
        values: [workouts.to_string(), recovery, active.to_string()],
    }
}

pub(super) fn add(
    data: &mut LifeContext,
    kind: Kind,
    values: &[String],
    now: i64,
) -> Result<String, String> {
    let value = |index: usize| values.get(index).map_or("", String::as_str);
    let health = &mut data.health;
    match kind {
        Kind::Workout => health_entry::workout(value(0), value(1), now)
            .map(|entry| health.workouts.insert(0, entry)),
        Kind::Sleep => {
            health_entry::sleep(value(0), value(1), now).map(|entry| health.sleep.insert(0, entry))
        }
        Kind::Recovery => {
            health_entry::recovery(value(0), now).map(|entry| health.recovery.insert(0, entry))
        }
        Kind::Habit => health_entry::habit(value(0)).map(|entry| health.habits.insert(0, entry)),
        _ => return Err("Choose a health entry.".into()),
    }
    .map_err(|error| error.to_string())?;
    health.updated_at_ms = now;
    Ok(String::new())
}

pub(super) fn apply(data: &mut LifeContext, op: &Operation, now: i64) -> Result<(), String> {
    const CHANGED: &str = "This habit changed. Choose an active habit.";
    let Operation::ToggleHabit { id, .. } = op else {
        return Err(CHANGED.into());
    };
    let mut matching = data
        .health
        .habits
        .iter_mut()
        .filter(|habit| habit.id == *id);
    let habit = matching.next().ok_or(CHANGED)?;
    if habit.archived || id.trim().is_empty() || matching.next().is_some() {
        return Err(CHANGED.into());
    }
    habit.toggle_day(now);
    data.health.updated_at_ms = now;
    Ok(())
}
