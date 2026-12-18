use super::super::performance_tests::fixture;
use bruhs_models::AppView;

#[gpui::test]
fn a_page_bar_ends_as_far_in_as_it_starts(cx: &mut gpui::TestAppContext) {
    let (workspace, cx) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.activate_sidebar_view(AppView::Calendar, window, cx);
    });
    cx.run_until_parked();
    let bar = cx
        .debug_bounds("desktop-workspace-navigation")
        .expect("the top bar");
    let toggle = cx
        .debug_bounds("desktop-sidebar-toggle")
        .expect("the sidebar toggle");
    let plan = cx
        .debug_bounds("desktop-calendar-new-event")
        .expect("New event, the bar's last control");
    // The toggle's glyph is centered in its ghost button.
    let glyph_left = toggle.left() + (toggle.size.width - gpui::px(crate::theme::ICON_PX)) / 2.0;
    let start = glyph_left - bar.left();
    assert_eq!(
        bar.right() - plan.right(),
        start,
        "bar {bar:?}, plan {plan:?}"
    );
}
