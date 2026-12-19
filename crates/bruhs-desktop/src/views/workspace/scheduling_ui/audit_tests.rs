use super::{theme, DesktopState, Workspace};
use gpui::TestAppContext;

#[gpui::test]
fn scheduling_duration_rejects_invalid_drafts_without_creating_links(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.scheduling_preferences.links.clear();
        workspace.persistence_error = Some("Existing disk failure".into());
        let before_saves = workspace.persist_requests;
        for invalid in ["", "abc", "0", "14", "481", "-1", "15.5", "65536"] {
            workspace
                .scheduling_link_title_input
                .update(cx, |input, cx| input.set_value("Review", window, cx));
            workspace
                .scheduling_link_duration_input
                .update(cx, |input, cx| input.set_value(invalid, window, cx));
            workspace.create_scheduling_link(window, cx);
            assert!(
                workspace.scheduling_preferences.links.is_empty(),
                "{invalid}"
            );
            assert_eq!(
                workspace
                    .scheduling_link_title_input
                    .read(cx)
                    .value()
                    .as_str(),
                "Review"
            );
            assert_eq!(
                workspace
                    .scheduling_link_duration_input
                    .read(cx)
                    .value()
                    .as_str(),
                invalid
            );
            assert!(workspace
                .scheduling_error
                .as_deref()
                .unwrap()
                .contains("15 to 480"));
            assert_eq!(
                workspace.persistence_error.as_deref(),
                Some("Existing disk failure")
            );
            assert_eq!(workspace.persist_requests, before_saves);
        }
        for duration in [15, 480] {
            workspace
                .scheduling_link_title_input
                .update(cx, |input, cx| input.set_value("Review", window, cx));
            workspace
                .scheduling_link_duration_input
                .update(cx, |input, cx| {
                    input.set_value(duration.to_string(), window, cx)
                });
            workspace.create_scheduling_link(window, cx);
            assert!(workspace.scheduling_error.is_none());
            assert_eq!(
                workspace.persistence_error.as_deref(),
                Some("Existing disk failure")
            );
            assert_eq!(
                workspace
                    .scheduling_preferences
                    .links
                    .first()
                    .unwrap()
                    .duration_minutes,
                duration
            );
            assert!(workspace
                .scheduling_link_title_input
                .read(cx)
                .value()
                .is_empty());
        }
        assert_eq!(workspace.scheduling_preferences.links.len(), 2);
    });
}

#[gpui::test]
fn closing_scheduling_restores_focus_after_its_control_disappears(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update_in(cx, |workspace, window, cx| {
        let close_control = cx.focus_handle();
        close_control.focus(window, cx);
        workspace.scheduling_visible = true;
        workspace.toggle_scheduling_panel(window, cx);
        assert!(!workspace.scheduling_visible);
        assert!(workspace.workspace_focus_handle.is_focused(window));
    });
}
