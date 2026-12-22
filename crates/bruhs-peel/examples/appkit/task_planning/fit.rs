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
    let mut dependencies_visible = true;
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
        assert!(find_control(w, "task-planning").is_none());
        assert!(!shown("task-estimate"));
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
        let estimate = field("task-estimate");
        assert!(w.makeFirstResponder(Some(&estimate)));
        assert!(shown("task-estimate"));
        send_key(w, "\t", 48, Mod::empty());
        assert!(focused("task-repeat") && shown("task-repeat"));
        assert_eq!(
            field("task-repeat")
                .accessibilityLabel()
                .expect("recurrence")
                .to_string(),
            "Cycle task recurrence, Weekdays"
        );
        let heading = field("task-planning-label");
        let section = heading.convertRect_toView(heading.bounds(), Some(&page));
        page.scrollPoint(NSPoint::new(0., section.origin.y - 5.));
        assert!(shown("task-estimate") && shown("task-cycle") && shown("task-waiting-on"));
        capture(w, dir, &name.replace("-scroll", "-planning"));
        let picker = field("task-dependencies");
        assert!(w.makeFirstResponder(Some(&picker)));
        assert!(shown("task-dependencies"));
        press(w, "task-dependencies");
        assert!(focused("task-add-dependency"));
        escape();
        assert!(focused("task-dependencies") && shown("task-dependencies"));
        send_key(w, "\u{f701}", 125, Mod::empty());
        assert!(focused("task-dependency-0"));
        assert_eq!(
            field("task-dependency-0")
                .accessibilityLabel()
                .expect("linked task")
                .to_string(),
            "Remove dependency: Review style"
        );
        page.scrollPoint(NSPoint::new(0., page.frame().size.height));
        assert!(shown("task-dependency-0") && shown("task-focus-blocks"));
        let blocks = field("task-focus-blocks")
            .downcast::<NSTextField>()
            .expect("scheduled focus blocks");
        assert_eq!(
            blocks.stringValue().to_string(),
            "Scheduled in 2 focus block(s)"
        );
        let needed = blocks.attributedStringValue().size().width.ceil();
        let available = blocks.visibleRect().size.width;
        assert!(
            needed > 0. && available >= needed,
            "Focus summary needs {needed}pt in {available}pt"
        );
        assert_eq!(fixed, (close.frame(), delete.frame()));
        let heading = field("task-dependencies-label");
        let inset = heading
            .convertRect_toView(heading.bounds(), Some(&page))
            .origin
            .y
            - page.visibleRect().origin.y;
        let chip = field("task-dependency-0");
        let button = field("task-dependencies");
        let picker = button.convertRect_toView(button.bounds(), Some(&page));
        let gap = chip.convertRect_toView(chip.bounds(), Some(&page)).origin.y
            - picker.origin.y
            - picker.size.height;
        println!("Task dependencies at {width}pt, heading inset {inset}pt, gap to chip {gap}pt");
        dependencies_visible &= shown("task-dependencies-label") && shown("task-dependencies");
        capture(w, dir, name);
        println!("Verified {width}pt inline planning, dependency Escape and {needed}pt focus summary in {available}pt");
        if width == 390. {
            assert!(w.makeFirstResponder(Some(&estimate)));
            send_key(w, " ", 49, Mod::empty());
            assert_eq!(
                field("task-estimate")
                    .accessibilityLabel()
                    .expect("estimate")
                    .to_string(),
                "Cycle task estimate, 15 minutes"
            );
        }
        press(w, "task-delete");
        assert!(focused("remove-cancel"));
        escape();
        assert!(focused("task-delete"));
        assert!(w.makeFirstResponder(Some(&title)));
        assert!(shown("task-detail-title"));
        println!("Verified {width}×{height} task controls, focus reveal and delete cancellation");
    }
    assert!(
        dependencies_visible,
        "Dependencies heading clipped above the picker at scroll end"
    );
}
