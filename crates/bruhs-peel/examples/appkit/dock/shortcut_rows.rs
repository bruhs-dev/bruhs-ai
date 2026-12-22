use super::control;
use objc2_app_kit::{NSAccessibility, NSButton, NSImageView, NSTextField, NSWindow};
use std::path::Path;

pub(super) fn check(window: &NSWindow, folder: Option<&Path>) {
    let bindings = control(window, "keyboard-list")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("keyboard rows");
    let cell = bindings
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("command row");
    let views = cell.subviews().to_vec();
    assert!(
        bindings.rectOfRow(0).size.height > bindings.rectOfRow(1).size.height,
        "missing space for the first shortcut section"
    );
    let labels = views
        .iter()
        .filter(|v| v.downcast_ref::<NSTextField>().is_some())
        .collect::<Vec<_>>();
    let mut buttons = views
        .iter()
        .filter_map(|view| view.downcast_ref::<NSButton>());
    let capture = buttons.next().expect("clickable command shortcut");
    assert!(buttons.next().is_none(), "duplicate shortcut target");
    assert!(capture.isEnabled() && capture.isAccessibilityElement());
    assert_eq!(
        capture
            .accessibilityLabel()
            .expect("shortcut label")
            .to_string(),
        "Change Open command palette shortcut, Command + K"
    );
    assert_eq!(
        views
            .iter()
            .filter(|v| v.downcast_ref::<NSImageView>().is_some())
            .count(),
        1,
        "missing options mark"
    );
    assert!(capture.frame().size.height >= 24.);
    assert!(
        labels.iter().skip(2).all(|key| {
            let frame = key.frame();
            frame.origin.x >= capture.frame().origin.x
                && frame.origin.x + frame.size.width
                    <= capture.frame().origin.x + capture.frame().size.width
        }),
        "shortcut target must cover both keycaps"
    );
    let titles = labels
        .iter()
        .filter_map(|v| v.downcast_ref::<NSTextField>())
        .map(|field| field.stringValue().to_string())
        .collect::<Vec<_>>();
    assert_eq!(titles, ["Navigation", "Open command palette", "⌘", "K"]);
    let bounds = labels.last().expect("shortcut keycap").frame();
    let edge = bounds.origin.x + bounds.size.width;
    assert!(
        edge <= bindings.visibleRect().size.width - 7.,
        "key label ends at {edge} with {:?} visible",
        bindings.visibleRect()
    );
    use objc2_app_kit::NSScrollerStyle;
    let scroll = bindings.enclosingScrollView().expect("scroll container");
    let style = scroll.scrollerStyle();
    let inset = bindings.visibleRect().size.width - edge;
    let mut overlay = None;
    for mode in [NSScrollerStyle::Overlay, NSScrollerStyle::Legacy, style] {
        scroll.setScrollerStyle(mode);
        scroll.layoutSubtreeIfNeeded();
        bindings.layoutSubtreeIfNeeded();
        let row = bindings
            .viewAtColumn_row_makeIfNecessary(0, 0, true)
            .expect("resized command row");
        let trailing = row
            .subviews()
            .to_vec()
            .iter()
            .rev()
            .find(|v| v.downcast_ref::<NSTextField>().is_some())
            .expect("resized shortcut keycap")
            .frame();
        let width = bindings.visibleRect().size.width;
        if mode == NSScrollerStyle::Overlay {
            overlay = Some(width);
        } else {
            assert_eq!(width, overlay.expect("overlay width"));
        }
        assert_eq!(
            width - trailing.origin.x - trailing.size.width,
            inset,
            "shortcut gap changed at width {width} with {mode:?}"
        );
    }
    println!("AppKit shortcut inset stayed {inset} pt across scroller styles");
    let texts = |row: isize| {
        bindings
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .expect("shortcut row")
            .subviews()
            .to_vec()
            .into_iter()
            .filter_map(|v| {
                let field = v.downcast::<NSTextField>().ok()?;
                Some((field.stringValue().to_string(), field.frame()))
            })
            .collect::<Vec<_>>()
    };
    let plain = bindings.rectOfRow(1).size.height;
    let rows = (0..bindings.numberOfRows()).map(|r| (r, texts(r)));
    let (threads, scoped) = rows.fold((None, None), |(threads, scoped), (r, t)| {
        let section = t.first().is_some_and(|(s, _)| s == "Threads");
        let back = t.iter().any(|(s, _)| s == "Go back");
        (
            threads.or(section.then_some(r)),
            scoped.or(back.then_some((r, t))),
        )
    });
    let threads = threads.expect("Threads section title on its first row");
    assert!(bindings.rectOfRow(threads).size.height > plain);
    let (back, labels) = scoped.expect("Go back row");
    let cap = labels
        .iter()
        .find(|(s, _)| s == "[")
        .expect("Go back keycap")
        .1;
    let when = labels
        .iter()
        .find(|(s, _)| s == "Outside terminal")
        .expect("Go back condition caption")
        .1;
    assert!(
        when.origin.y + when.size.height <= cap.origin.y + 1.,
        "condition caption {when:?} must sit under its keycap {cap:?}"
    );
    assert!(bindings.rectOfRow(back).size.height > plain);
    if let Some(dir) = folder {
        bindings.scrollRowToVisible(threads);
        super::super::mac::save_window(window, &dir.join("keyboard-sections.png"));
        bindings.scrollRowToVisible(0);
    }
    println!("AppKit shortcut sections and condition captions passed");
}
