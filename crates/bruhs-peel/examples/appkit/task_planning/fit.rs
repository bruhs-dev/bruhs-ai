use super::*;
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSScrollView, NSTextView};
use objc2_foundation::NSPoint;
use std::path::Path;

pub(super) fn check(w: &NSWindow, dir: &Path) {
    let field = |key| control(w, key);
    let focused = |key| w.firstResponder().as_deref() == Some(&*field(key));
    let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
    let measure = || {
        let description = field("task-body")
            .downcast::<NSTextView>()
            .expect("description");
        assert_eq!(
            description.string().to_string(),
            "Check selection and focus."
        );
        let body = description
            .enclosingScrollView()
            .expect("description viewport");
        let height = body.frame().size.height;
        let chip = field("task-progress").frame().size.height;
        let title = field("task-detail-title").frame().size.height;
        println!("Compact Task description {height}pt, status {chip}pt, title {title}pt");
        height
    };
    capture(w, dir, "detail-short");
    let short = measure();
    w.setContentSize(NSSize::new(320., 400.));
    capture(w, dir, "detail-tiny");
    let tiny = measure();
    w.setContentSize(NSSize::new(640., 480.));
    capture(w, dir, "detail-medium");
    let medium = measure();
    assert!(
        short >= 110. && tiny >= 110. && medium >= 110.,
        "Short Tasks squeezed the description"
    );
    for (width, height, name) in [
        (640., 480., "detail-medium-scroll"),
        (320., 400., "detail-tiny-scroll"),
        (390., 400., "detail-short-scroll"),
    ] {
        w.setContentSize(NSSize::new(width, height));
        let scroll = field("task-detail-scroll")
            .downcast::<NSScrollView>()
            .expect("scrolling task fields");
        let page = scroll.documentView().expect("detail page");
        assert_eq!(
            scroll
                .accessibilityLabel()
                .expect("scroll description")
                .to_string(),
            "Task details"
        );
        let shown = |key| {
            let view = field(key);
            let bounds = view.convertRect_toView(view.bounds(), Some(&page));
            let visible = page.visibleRect();
            bounds.origin.y >= visible.origin.y - 1.
                && bounds.origin.y + bounds.size.height
                    <= visible.origin.y + visible.size.height + 1.
        };
        let close = field("task-detail-close");
        let delete = field("task-delete");
        assert!(!close.isDescendantOf(&page) && !delete.isDescendantOf(&page));
        let fixed = (close.frame(), delete.frame());
        page.scrollPoint(NSPoint::new(0., 0.));
        assert!(!shown("task-planning"));
        assert!(
            shown("task-detail-title"),
            "At {width}pt, the task title should fit above Delete"
        );
        let title = field("task-detail-title");
        assert!(w.makeFirstResponder(Some(&title)));
        assert!(shown("task-detail-title"));
        let due = field("task-detail-due");
        assert!(w.makeFirstResponder(Some(&due)));
        assert!(shown("task-detail-due"));
        let due = due.downcast::<NSTextField>().expect("due date");
        assert_eq!(due.stringValue().to_string(), "2026-12-18");
        let needed = due.attributedStringValue().size().width.ceil();
        let available = due.visibleRect().size.width;
        println!("Task due date at {width}pt needs {needed}pt, has {available}pt");
        assert!(needed > 0. && available >= needed + 2.);
        let priority = field("task-detail-priority");
        assert!(w.makeFirstResponder(Some(&priority)));
        assert!(shown("task-detail-priority"));
        press(w, "task-detail-priority");
        control(w, "task-detail-menu");
        escape();
        assert!(focused("task-detail-priority"));
        let planning = field("task-planning");
        assert!(w.makeFirstResponder(Some(&planning)));
        assert!(shown("task-planning"));
        assert_eq!(fixed, (close.frame(), delete.frame()));
        capture(w, dir, name);
        send_key(w, " ", 49, Mod::empty());
        control(w, "task-repeat");
        escape();
        assert!(focused("task-planning"));
        press(w, "task-delete");
        assert!(focused("remove-cancel"));
        escape();
        assert!(focused("task-delete"));
        assert!(w.makeFirstResponder(Some(&title)));
        assert!(shown("task-detail-title"));
        println!("Verified {width}×{height} task controls, focus reveal and delete cancellation");
    }
}
