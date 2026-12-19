use super::ProjectList;
#[gpui::test]
fn project_order_preserves_distinct_checkouts_across_modes(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |this, _, cx| {
        this.recent_projects.clear();
        this.project_list = ProjectList::default();
        this.project_list.register("/a/foo", "foo", 10, Some(40));
        this.project_list.register("/b/foo", "foo", 30, Some(35));
        assert_eq!(this.listed_projects()[0].path, "/a/foo");
        this.project_list.mode = super::Order::Created;
        assert_eq!(this.listed_projects()[0].path, "/b/foo");
        this.project_list.mode = super::Order::Manual;
        this.project_list.register("/b/foo", "foo", 50, Some(90));
        this.project_list = this.snapshot(cx).project_list;
        assert_eq!(this.listed_projects()[0].path, "/a/foo");
        assert_eq!(this.listed_projects().len(), 2);
    });
}
