#[gpui::test]
fn usage_footer_opens_an_overlay_in_the_workspace_window(cx: &mut gpui::TestAppContext) {
    let (_, visual, _, _) = super::super::tests::thread_menu_workspace(cx);
    visual.run_until_parked();
    let button = visual
        .debug_bounds("desktop-sidebar-nav-usage")
        .expect("Usage footer action");
    visual.simulate_click(button.center(), gpui::Modifiers::default());
    visual.run_until_parked();
    assert!(visual.debug_bounds("desktop-usage-dialog").is_some());
    assert_eq!(visual.cx.windows().len(), 1);
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert!(visual.debug_bounds("desktop-usage-dialog").is_none());
}
