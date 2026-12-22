use objc2::rc::Retained;
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::*;

pub(super) fn control(view: &UIView, key: &str) -> Option<Retained<UIView>> {
    let children = view.subviews();
    let matches = |v: &Retained<UIView>| {
        v.accessibilityIdentifier()
            .is_some_and(|id| id.to_string() == key)
    };
    children.iter().find(matches).or_else(|| {
        children
            .iter()
            .filter(|v| {
                v.downcast_ref::<UIScrollView>().is_some() && v.accessibilityIdentifier().is_none()
            })
            .find_map(|scroll| scroll.subviews().iter().find(matches))
    })
}
pub(super) fn press(view: &UIView, key: &str) {
    control(view, key)
        .expect("visible button")
        .downcast::<UIButton>()
        .expect("button")
        .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
}

pub(crate) fn select_first(table: &UITableView) {
    let path = NSIndexPath::indexPathForRow_inSection(0, 0);
    table
        .delegate()
        .expect("delegate")
        .tableView_didSelectRowAtIndexPath(table, &path);
}
