use super::{theme, workspace_summary, CheckoutEditor, ReactiveAutomations, TaskCheckout};

#[gpui::test]
fn scheduled_checkout_review_preserves_location_and_branch_source(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let (panel, window) = cx.add_window_view(|_, cx| ReactiveAutomations::new(cx));
    panel.update_in(window, |_, w, cx| {
        let cases = [
            (TaskCheckout::Project, "project", "Shared project folder"),
            (
                TaskCheckout::Existing {
                    path: "/project/qa".into(),
                },
                "existing",
                "/project/qa",
            ),
            (
                TaskCheckout::Worktree {
                    base_branch: "release".into(),
                    start_from_remote: false,
                },
                "worktree",
                "release (use local)",
            ),
            (
                TaskCheckout::Worktree {
                    base_branch: "staging".into(),
                    start_from_remote: true,
                },
                "worktree",
                "staging (prefer remote)",
            ),
        ];
        for (saved, mode, detail) in cases {
            let editor = CheckoutEditor::new(&saved, w, cx);
            assert_eq!(editor.selected, mode);
            let checkout = editor.build(cx).unwrap();
            assert_eq!(checkout, saved);
            assert!(workspace_summary(&checkout).contains(detail));
        }
    });
}
