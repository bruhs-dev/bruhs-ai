use super::{theme, DesktopState, HealthEntryKind, Workspace};
use bruhs_models::HealthEntryError;
use gpui::TestAppContext;

/// Each health form refuses a value its record would quietly change (or
/// a blank name), says why in the page notice, keeps what was typed and
/// saves nothing; in range, the same forms save and clear.
#[gpui::test]
fn health_forms_reject_normalized_values_and_preserve_invalid_drafts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.life_context = bruhs_models::LifeContext::default();
        workspace.persistence_error = Some("Existing disk failure".into());
        let before_saves = workspace.persist_requests;
        // Each form's fields in order: Workout activity and minutes,
        // Sleep hours and quality, Recovery score, Habit title.
        for (kind, typed, error) in [
            (
                HealthEntryKind::Workout,
                &["Walk", "0"][..],
                HealthEntryError::WorkoutMinutes,
            ),
            (
                HealthEntryKind::Workout,
                &["Walk", "1441"][..],
                HealthEntryError::WorkoutMinutes,
            ),
            (
                HealthEntryKind::Workout,
                &["Walk", "abc"][..],
                HealthEntryError::WorkoutMinutes,
            ),
            (
                HealthEntryKind::Workout,
                &[" ", "30"][..],
                HealthEntryError::UnnamedWorkout,
            ),
            (
                HealthEntryKind::Sleep,
                &["8", "Quality"][..],
                HealthEntryError::SleepQuality,
            ),
            (
                HealthEntryKind::Sleep,
                &["8", "101"][..],
                HealthEntryError::SleepQuality,
            ),
            (
                HealthEntryKind::Sleep,
                &["0", "75"][..],
                HealthEntryError::SleepHours,
            ),
            (
                HealthEntryKind::Sleep,
                &["0.001", "75"][..],
                HealthEntryError::SleepHours,
            ),
            (
                HealthEntryKind::Sleep,
                &["24.1", "75"][..],
                HealthEntryError::SleepHours,
            ),
            (
                HealthEntryKind::Sleep,
                &["NaN", "75"][..],
                HealthEntryError::SleepHours,
            ),
            (
                HealthEntryKind::Recovery,
                &["101"][..],
                HealthEntryError::RecoveryScore,
            ),
            (
                HealthEntryKind::Recovery,
                &["abc"][..],
                HealthEntryError::RecoveryScore,
            ),
            (
                HealthEntryKind::Habit,
                &["  "][..],
                HealthEntryError::UnnamedHabit,
            ),
        ] {
            let fields = workspace.life_health.fields(kind);
            for (input, value) in fields.iter().zip(typed) {
                input.update(cx, |input, cx| input.set_value(*value, window, cx));
            }
            workspace.add_health_entry(kind, window, cx);
            assert_eq!(
                workspace.life_notice.as_deref(),
                Some(error.to_string().as_str()),
                "{typed:?}"
            );
            assert_eq!(
                workspace.persistence_error.as_deref(),
                Some("Existing disk failure")
            );
            for (input, value) in fields.iter().zip(typed) {
                assert_eq!(input.read(cx).value().as_str(), *value, "the draft stays");
            }
            let health = &workspace.life_context.health;
            assert!(health.workouts.is_empty() && health.sleep.is_empty());
            assert!(health.recovery.is_empty() && health.habits.is_empty());
            assert_eq!(workspace.persist_requests, before_saves);
        }
        for (kind, typed) in [
            (HealthEntryKind::Workout, &["Walk", "1"][..]),
            (HealthEntryKind::Workout, &["Walk", "1440"][..]),
            (HealthEntryKind::Sleep, &["8.5", "75"][..]),
            (HealthEntryKind::Sleep, &["24", "100"][..]),
            (HealthEntryKind::Recovery, &["0"][..]),
            (HealthEntryKind::Recovery, &["100"][..]),
            (HealthEntryKind::Habit, &["Stretch"][..]),
        ] {
            let fields = workspace.life_health.fields(kind);
            for (input, value) in fields.iter().zip(typed) {
                input.update(cx, |input, cx| input.set_value(*value, window, cx));
            }
            workspace.add_health_entry(kind, window, cx);
            assert!(workspace.life_notice.is_none(), "{typed:?}");
            assert_eq!(
                workspace.persistence_error.as_deref(),
                Some("Existing disk failure")
            );
            for input in &fields {
                assert!(input.read(cx).value().is_empty(), "a saved entry clears");
            }
        }
        let health = &workspace.life_context.health;
        assert_eq!(
            health
                .workouts
                .iter()
                .map(|log| log.duration_minutes)
                .collect::<Vec<_>>(),
            [1440, 1]
        );
        assert_eq!(health.sleep[0].duration_minutes, 1440);
        assert_eq!(health.sleep[1].duration_minutes, 510);
        assert_eq!(health.sleep[1].quality_percent, 75);
        assert_eq!(health.recovery[0].score_percent, 100);
        assert_eq!(health.recovery[1].score_percent, 0);
        assert_eq!(health.habits[0].title, "Stretch");
        assert!(
            workspace.persist_requests > before_saves,
            "saved entries are saved"
        );
    });
}
