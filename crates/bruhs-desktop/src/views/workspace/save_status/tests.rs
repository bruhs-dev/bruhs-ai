use super::{theme, DesktopState, SaveStatus, Workspace};
use gpui::AppContext;

#[test]
fn workflow_may_advance_only_after_successful_save_acknowledgment() {
    let mut state = SaveStatus::Saved;
    assert!(state.begin());
    assert!(!state.is_saved());
    state.finish(Err("disk full".into()));
    assert!(!state.is_saved());
    assert!(state.begin());
    assert!(!state.is_saved());
    state.finish(Ok(()));
    assert!(state.is_saved());
}

#[test]
fn unreadable_original_cannot_be_overwritten_by_a_new_save() {
    let mut state = SaveStatus::RecoveryRequired("bad file".into());
    assert!(!state.begin());
    assert!(matches!(state, SaveStatus::RecoveryRequired(_)));
}

#[test]
fn conflict_disables_blind_retry_without_discarding_the_draft() {
    let mut state = SaveStatus::Saving;
    state.finish(Err(super::SaveError::Conflict));
    assert_eq!(state, SaveStatus::Conflict);
    assert!(!state.begin());
    assert!(!state.is_saved());
}

#[test]
fn global_message_does_not_expose_private_error_details() {
    let state = SaveStatus::Failed("private path and payload".into());
    assert!(!state.alert().unwrap().contains("private path"));
}

#[gpui::test]
fn only_a_failed_save_shows_the_status_strip(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (root, cx) = cx.add_window_view(|window, cx| {
        bruhs_ui::Root::new(cx.new(|cx| Workspace::new(window, cx)), window, cx)
    });
    for (status, shown) in [
        (SaveStatus::Saving, false),
        (SaveStatus::Saved, false),
        (SaveStatus::Failed("disk full".into()), true),
        (SaveStatus::Conflict, true),
        (SaveStatus::RecoveryRequired("bad file".into()), true),
    ] {
        let label = format!("{status:?}");
        root.update(cx, |root, cx| {
            root.view()
                .clone()
                .downcast::<Workspace>()
                .unwrap()
                .update(cx, |workspace, cx| {
                    workspace.save_status = status;
                    cx.notify();
                });
        });
        cx.run_until_parked();
        assert_eq!(
            cx.debug_bounds("desktop-save-status").is_some(),
            shown,
            "{label}"
        );
    }
}
