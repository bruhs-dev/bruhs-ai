use super::ios::{control, press};
use objc2::rc::Retained;
use objc2_foundation::{MainThreadMarker, NSIndexPath};
use objc2_ui_kit::*;

pub(super) fn check_thread_sidebar(root: &UIView) {
    if root.bounds().size.width < 720. {
        assert!(control(root, "thread-sidebar").is_none());
        return;
    }
    let table = thread_table(root);
    table.layoutIfNeeded();
    let large = peel::ios_text_scale() >= 1.5;
    if large {
        assert!(table.bounds().size.width > 220.);
        assert!(root.bounds().size.width - table.bounds().size.width - 32. >= 420.);
    } else {
        assert_eq!(table.bounds().size.width, 220.);
    }
    assert_eq!(table.numberOfRowsInSection(0), 5);
    assert_eq!(
        table
            .indexPathForSelectedRow()
            .expect("active thread")
            .row(),
        1
    );
    let active = if std::env::args().any(|arg| arg == "--follow")
        && control(root, "history")
            .expect("loaded history")
            .downcast::<UITextView>()
            .expect("history text view")
            .text()
            .to_string()
            .ends_with("Queued on computer (2)")
    {
        "Working"
    } else {
        "Approve"
    };
    for (row, title) in [(0, "Working"), (1, active), (3, "Reply"), (4, "Working")] {
        let path = NSIndexPath::indexPathForRow_inSection(row, 0);
        let cell = if large {
            table
                .dataSource()
                .expect("sidebar")
                .tableView_cellForRowAtIndexPath(&table, &path)
        } else {
            table.cellForRowAtIndexPath(&path).expect("visible thread")
        };
        let children = cell.contentView().subviews().to_vec();
        let status = children
            .iter()
            .filter_map(|v| v.downcast_ref::<UILabel>())
            .find(|l| l.text().is_some_and(|t| t.to_string() == title))
            .expect("status");
        let needed = status.intrinsicContentSize().width;
        let actual = status.bounds().size.width;
        assert!(
            actual >= needed,
            "{title} requires {needed} points, got {actual}"
        );
    }
    let path = NSIndexPath::indexPathForRow_inSection(2, 0);
    let plain = table
        .cellForRowAtIndexPath(&path)
        .expect("visible projectless chat");
    let mtm = MainThreadMarker::new().expect("UIKit thread");
    let label = plain
        .accessibilityLabel(mtm)
        .expect("thread description")
        .to_string();
    assert!(label.contains("Without project") && label.contains("main") && label.contains("Done"));
    let children = plain.contentView().subviews().to_vec();
    assert!(children
        .iter()
        .filter_map(|v| v.downcast_ref::<UILabel>())
        .any(
            |l| l.text().is_some_and(|t| t.to_string() == "Without project")
                && l.frame().size.width > 0.
        ));
    if large {
        assert!(plain.bounds().size.height > 100.);
        assert!(!children
            .iter()
            .any(|v| v.downcast_ref::<UIImageView>().is_some() && v.frame().origin.x == 8.));
        return;
    }
    let mark = children
        .iter()
        .find(|v| v.downcast_ref::<UIImageView>().is_some() && v.frame().origin.x == 8.)
        .expect("inset chat glyph");
    assert_eq!(mark.frame().size.width, 16.);
    let badge = children
        .iter()
        .find(|v| {
            v.frame().size.width == 32.
                && v.frame().size.height == 32.
                && v.backgroundColor().is_some()
        })
        .expect("missing UIKit chat badge background");
    assert_eq!(badge.center(), mark.center());
    assert!(!badge.isUserInteractionEnabled());
    assert!(!badge.isAccessibilityElement(mtm));
    let path = NSIndexPath::indexPathForRow_inSection(4, 0);
    let cell = table
        .cellForRowAtIndexPath(&path)
        .expect("visible last row");
    assert_eq!(cell.bounds().size.height, 93.);
    assert!(cell
        .contentView()
        .subviews()
        .to_vec()
        .iter()
        .filter_map(|v| v.downcast_ref::<UILabel>())
        .any(|label| label.numberOfLines() == 2
            && label
                .text()
                .is_some_and(|s| s.to_string() == "Review the navigation changes")));
}

thread_local! {
    pub(super) static SWITCHING: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
}

fn thread_table(root: &UIView) -> Retained<UITableView> {
    control(root, "thread-sidebar")
        .expect("wide sidebar")
        .downcast::<UITableView>()
        .expect("table")
}

pub(super) fn select_thread(root: &UIView, row: isize) {
    let table = thread_table(root);
    let path = NSIndexPath::indexPathForRow_inSection(row, 0);
    SWITCHING.set(Some(row));
    table
        .delegate()
        .expect("thread delegate")
        .tableView_didSelectRowAtIndexPath(&table, &path);
}

pub(super) fn check_switch(root: &UIView, row: isize) -> Option<&'static str> {
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("document");
    assert!(!history.text().to_string().contains("Earlier question"));
    let title = control(root, "title")
        .expect("chat title")
        .downcast::<UILabel>()
        .expect("label");
    let table = thread_table(root);
    assert_eq!(
        table
            .indexPathForSelectedRow()
            .expect("new selection")
            .row(),
        row
    );
    let expected = if row == 2 {
        "Collect feedback"
    } else {
        "Review café"
    };
    assert_eq!(title.text().expect("selected title").to_string(), expected);
    if row == 2 {
        select_thread(root, 1);
        return None;
    }
    check_thread_sidebar(root);
    press(root, "back");
    assert!(control(root, "history").is_none());
    Some("paired")
}
