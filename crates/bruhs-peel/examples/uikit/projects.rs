use super::ios::{control, press};
#[path = "keys.rs"]
mod keys;
use objc2::{rc::Retained, sel, MainThreadOnly};
use objc2_foundation::{NSIndexPath, NSObjectProtocol, NSString};
use objc2_ui_kit::*;

fn row(table: &UITableView, index: isize) -> Retained<UITableViewCell> {
    table.layoutIfNeeded();
    table
        .cellForRowAtIndexPath(&NSIndexPath::indexPathForRow_inSection(index, 0))
        .expect("visible project row")
}

fn visible_label(cell: &UITableViewCell, name: &str) {
    assert!(
        cell.contentView()
            .subviews()
            .to_vec()
            .iter()
            .filter_map(|view| view.downcast_ref::<UILabel>())
            .any(
                |label| label.text().is_some_and(|text| text.to_string() == name)
                    && label.bounds().size.width > 0.
            ),
        "missing visible label {name}"
    );
}

fn check_state(cell: &UITableViewCell, expanded: Option<bool>) {
    let mtm = cell.mtm();
    // SAFETY: UIKit owns this process-lifetime trait.
    let button = unsafe { UIAccessibilityTraitButton };
    assert!(cell.isAccessibilityElement(mtm));
    assert_eq!(
        cell.accessibilityTraits(mtm) & button != 0,
        expanded.is_some()
    );
    assert_eq!(
        cell.accessibilityValue(mtm)
            .map(|v| v.to_string())
            .filter(|value| !value.is_empty())
            .as_deref(),
        expanded.map(|open| if open { "Expanded" } else { "Collapsed" })
    );
    if cell.respondsToSelector(sel!(accessibilityExpandedStatus)) {
        assert_eq!(
            cell.accessibilityExpandedStatus(mtm),
            match expanded {
                Some(true) => UIAccessibilityExpandedStatus::Expanded,
                Some(false) => UIAccessibilityExpandedStatus::Collapsed,
                None => UIAccessibilityExpandedStatus::Unsupported,
            }
        );
    }
}

fn garden(table: &UITableView, expanded: Option<bool>) {
    let cell = row(table, 2);
    assert_eq!(cell.bounds().size.height, 44.);
    assert_eq!(
        cell.accessibilityLabel(cell.mtm())
            .expect("group label")
            .to_string(),
        "Garden, 2 threads"
    );
    check_state(&cell, expanded);
    // SAFETY: UIKit owns this process-lifetime trait.
    let heading = unsafe { UIAccessibilityTraitHeader };
    assert_eq!(
        cell.accessibilityTraits(cell.mtm()) & heading != 0,
        expanded.is_none()
    );
    visible_label(&cell, "Garden");
    visible_label(&cell, "2");
    let children = cell.contentView().subviews().to_vec();
    let image = |width| {
        children
            .iter()
            .filter_map(|view| view.downcast_ref::<UIImageView>())
            .any(|icon| icon.bounds().size.width == width && icon.image().is_some())
    };
    assert!(image(16.), "folder");
    assert_eq!(image(15.), expanded.is_some(), "disclosure chevron");
    let path = NSIndexPath::indexPathForRow_inSection(2, 0);
    let delegate = table.delegate().expect("thread delegate");
    assert_eq!(
        delegate
            .tableView_willSelectRowAtIndexPath(table, &path)
            .is_some(),
        expanded.is_some()
    );
    delegate.tableView_didSelectRowAtIndexPath(table, &path);
}

pub(super) fn check(root: &UIView) {
    press(root, "filter");
    press(root, "projects");
    let table = control(root, "results")
        .expect("results")
        .downcast::<UITableView>()
        .expect("thread list");
    assert_eq!(table.numberOfRowsInSection(0), 9);
    let branch = row(&table, 3);
    visible_label(&branch, "main");
    visible_label(&branch, "Working");
    assert!(branch
        .accessibilityLabel(branch.mtm())
        .expect("thread details")
        .to_string()
        .contains("Garden, main"));
    garden(&table, Some(true));
    assert_eq!(table.numberOfRowsInSection(0), 7);
    garden(&table, Some(false));
    assert_eq!(table.numberOfRowsInSection(0), 9);
    garden(&table, Some(true));
    assert_eq!(table.numberOfRowsInSection(0), 7);

    press(root, "search-inbox");
    table.layoutIfNeeded();
    // SAFETY: UIKit owns this process-lifetime trait.
    let button = unsafe { UIAccessibilityTraitButton };
    let headers: Vec<_> = table
        .visibleCells()
        .to_vec()
        .into_iter()
        .filter(|cell| cell.accessibilityTraits(cell.mtm()) & button != 0)
        .collect();
    let search = control(root, "search")
        .expect("search")
        .downcast::<UITextField>()
        .expect("search field");
    let query = |text: &str| {
        search.setText(Some(&NSString::from_str(text)));
        search.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        table.layoutIfNeeded();
    };
    query("main");
    let visible = table.visibleCells().to_vec();
    assert!(
        headers
            .iter()
            .any(|old| visible.iter().any(|cell| std::ptr::eq(&**old, &**cell))),
        "expected a reused disclosure cell"
    );
    for cell in visible {
        check_state(&cell, None);
    }
    garden(&table, None);
    assert_eq!(table.numberOfRowsInSection(0), 9);
    assert!(control(root, "status").is_none());
    press(root, "clear-search");
    assert_eq!(table.numberOfRowsInSection(0), 7);
    garden(&table, Some(false));
    assert_eq!(table.numberOfRowsInSection(0), 9);

    query("approval CAFÉ");
    assert_eq!(table.numberOfRowsInSection(0), 2);
    assert_eq!(
        row(&table, 0)
            .accessibilityLabel(table.mtm())
            .expect("result group")
            .to_string(),
        "Atlas, 1 thread"
    );
    assert!(!search
        .delegate()
        .expect("search delegate")
        .textFieldShouldReturn(&search));
    assert_eq!(
        control(root, "status")
            .expect("thread status")
            .downcast::<UILabel>()
            .expect("label")
            .text()
            .expect("approval status")
            .to_string(),
        "Needs approval"
    );
    press(root, "back");
    press(root, "cancel-search");
    keys::check(root);
}
