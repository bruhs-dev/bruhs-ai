use super::*;
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSImageView, NSView, NSWindow};
use objc2_foundation::NSSize;

fn check_layout(window: &NSWindow) {
    let members = control(window, "crew-members")
        .enclosingScrollView()
        .expect("member list");
    let height = members.frame().size.height;
    let lead = control(window, "crew-lead");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*lead)
            .expect("lead and current selection")
            .to_string(),
        "Lead, Ada"
    );
    let review = control(window, "crew-save-room");
    let delete = control(window, "crew-delete-room");
    let cancel = control(window, "crew-cancel");
    let footer = review.frame().origin.y;
    assert_eq!(delete.frame().origin.y, footer);
    assert_eq!(cancel.frame().origin.y, footer);
    assert!(delete.frame().origin.x + delete.frame().size.width <= cancel.frame().origin.x);
    assert!((60.0..=76.).contains(&height), "Members took {height}pt");
    for key in [
        "crew-name",
        "crew-members",
        "crew-lead",
        "crew-save-room",
        "crew-cancel",
        "crew-delete-room",
    ] {
        let item = control(window, key);
        assert!(
            !item.isHidden() && item.visibleRect().size.height >= 20.,
            "{key} hidden in room settings"
        );
    }
    println!(
        "Room members {height}pt, lead {}pt, footer {footer}pt",
        lead.frame().size.height
    );
}

fn review_name(window: &NSWindow, directory: &Path) {
    let escape = || send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(window.makeFirstResponder(Some(&*control(window, "crew-name"))));
    type_field(window, "crew-name", "Name", "Harvest plan");
    let save = control(window, "crew-save-room")
        .downcast::<NSButton>()
        .expect("Save");
    assert_eq!(save.title().to_string(), "Save");
    capture(window, directory, "room-name-edit");
    let name = control(window, "crew-name")
        .downcast::<NSTextField>()
        .expect("room name");
    assert!(name.currentEditor().is_some());
    assert_eq!(name.stringValue().to_string(), "Harvest plan");
    escape();
    press(window, "crew-discard");
    press(window, "crew-edit");
    assert_eq!(
        control(window, "crew-name")
            .downcast::<NSTextField>()
            .expect("unchanged room name")
            .stringValue()
            .to_string(),
        "Harvest"
    );
}

fn check_members(window: &NSWindow) {
    let members = control(window, "crew-members")
        .downcast::<NSTableView>()
        .expect("member checklist");
    let stride = members.rectOfRow(1).origin.y - members.rectOfRow(0).origin.y;
    assert_eq!(stride, 34.);
    let viewport = members
        .enclosingScrollView()
        .expect("member viewport")
        .documentVisibleRect();
    assert!(
        viewport.size.height >= 2. * stride,
        "Two room members should fit without scrolling"
    );

    for (index, name) in [(0, "Ada"), (1, "Sol")] {
        let cell = members
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("member");
        let checkbox = cell
            .subviews()
            .iter()
            .find_map(|view| view.downcast::<NSButton>().ok())
            .expect("member checkbox");
        assert_eq!(checkbox.state(), NSControlStateValueOn);
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*checkbox)
                .expect("member name")
                .to_string(),
            name
        );
        let picture = artwork(&cell, 20.).expect("member portrait");
        let text = visible_name(&cell, name);
        assert!(checkbox.frame().origin.x + checkbox.frame().size.width <= picture.origin.x);
        assert!(picture.origin.x + picture.size.width <= text.origin.x);
        println!(
            "Room member {name}, portrait {}pt, stride {stride}pt, text {}pt",
            picture.size.width, text.size.width
        );
    }
}

fn visible_name(cell: &NSView, name: &str) -> objc2_foundation::NSRect {
    let displayed = cell
        .subviews()
        .iter()
        .find_map(|view| view.downcast::<NSTextField>().ok())
        .expect("visible name");
    assert!(!displayed.isHidden() && !displayed.isAccessibilityElement());
    assert_eq!(displayed.stringValue().to_string(), name);
    assert!(displayed.frame().size.width >= displayed.intrinsicContentSize().width);
    assert!(displayed.visibleRect().size.width >= displayed.intrinsicContentSize().width);
    displayed.frame()
}

fn artwork(cell: &NSView, size: f64) -> Option<objc2_foundation::NSRect> {
    let mut result = None;
    for icon in cell
        .subviews()
        .iter()
        .filter_map(|view| view.downcast::<NSImageView>().ok())
    {
        assert!(!icon.isHidden() && !icon.isAccessibilityElement());
        assert!(icon.image().is_some());
        println!(
            "Artwork frame {:?} exposed {:?} in {:?}",
            icon.frame(),
            icon.visibleRect(),
            cell.frame()
        );
        assert_eq!(icon.frame().size, NSSize::new(size, size));
        assert!(icon.visibleRect().size.width >= size && icon.visibleRect().size.height >= size);
        assert!(result.replace(icon.frame()).is_none());
    }
    result
}

fn check_choices(leads: &NSTableView, selected: isize) {
    let stride = leads.rectOfRow(1).origin.y - leads.rectOfRow(0).origin.y;
    assert_eq!(stride, 32.);
    for (index, name) in [(0, "No lead"), (1, "Ada"), (2, "Sol")] {
        let cell = leads
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("lead option");
        let text = visible_name(&cell, name);
        assert!(cell.isAccessibilityElement() && !cell.isAccessibilityHidden());
        let expected = if index == selected {
            format!("{name}, Selected")
        } else {
            name.to_string()
        };
        assert_eq!(row_name(leads, index), expected);
        let check = artwork(&cell, 12.);
        assert_eq!(check.is_some(), index == selected);
        if let Some(frame) = check {
            assert!(text.origin.x + text.size.width <= frame.origin.x);
            println!(
                "Lead check {expected}, cursor {}, stride {stride}pt, text {}pt",
                leads.selectedRow(),
                text.size.width
            );
        }
    }
}

fn short_picker(window: &NSWindow, directory: &Path) {
    let size = window.contentView().expect("window content").frame().size;
    window.setContentSize(NSSize::new(380., 350.));
    press(window, "crew-lead");
    let list = || {
        control(window, "crew-leads")
            .downcast::<NSTableView>()
            .expect("lead choices")
    };
    capture(window, directory, "room-leads-fallback");
    check_choices(&list(), 1);
    send_key(window, "\u{f701}", 125, Mod::empty());
    enter(window);
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-lead")));
    press(window, "crew-lead");
    let leads = list();
    assert!(find_control(window, "crew-name").is_none());
    assert_eq!(leads.selectedRow(), 2);
    capture(window, directory, "room-leads-short");
    check_choices(&leads, 2);
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-lead")));
    send_key(window, "\u{1b}", 53, Mod::empty());
    window.setContentSize(size);
    press(window, "crew-discard");
    press(window, "crew-edit");
    check_layout(window);
}

pub(super) fn review(window: &NSWindow, directory: &Path) {
    capture(window, directory, "room-settings");
    check_members(window);
    check_layout(window);
    press(window, "crew-lead");
    let leads = control(window, "crew-leads")
        .downcast::<NSTableView>()
        .expect("eligible leads");
    assert_eq!(leads.numberOfRows(), 3);
    assert_eq!(leads.selectedRow(), 1);
    check_layout(window);
    capture(window, directory, "room-leads");
    check_choices(&leads, 1);
    assert!(window.firstResponder().as_deref() == Some(&*leads));
    send_key(window, "\u{f701}", 125, Mod::empty());
    assert_eq!(leads.selectedRow(), 2);
    capture(window, directory, "room-leads-next");
    let size = window.contentView().expect("window content").frame().size;
    window.setContentSize(NSSize::new(390., 480.));
    capture(window, directory, "room-leads-compact");
    check_members(window);
    check_choices(&leads, 1);
    check_layout(window);
    assert!(window.firstResponder().as_deref() == Some(&*leads));
    assert_eq!(leads.selectedRow(), 2);
    send_key(window, "\u{1b}", 53, Mod::empty());
    check_layout(window);
    capture(window, directory, "room-settings-compact");
    window.setContentSize(size);
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-lead")));
    press(window, "crew-lead");
    enter(window);
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-lead")));
    review_name(window, directory);
    short_picker(window, directory);
}
pub(super) fn try_save(window: &NSWindow, directory: &Path) {
    let esc = || send_key(window, "\u{1b}", 53, Mod::empty());
    press(window, "crew-delete-room");
    assert!(control(window, "crew-review-text")
        .downcast::<NSTextView>()
        .expect("delete warning")
        .string()
        .to_string()
        .contains("unsent draft"));
    capture(window, directory, "delete-room");
    esc();
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-delete-room")));
    esc();
    assert_eq!(
        control(window, "crew-write")
            .downcast::<NSTextView>()
            .expect("draft")
            .string()
            .to_string(),
        "@Sol Please check the forecast."
    );

    press(window, "crew-edit");
    type_field(window, "crew-name", "Name", "Harvest retry");
    enter(window);
}

pub(super) fn check_recovery(window: &NSWindow, directory: &Path) {
    let name = control(window, "crew-name")
        .downcast::<NSTextField>()
        .expect("room name");
    assert!(name.currentEditor().is_some());
    assert_eq!(name.stringValue().to_string(), "Harvest retry");
    let error = control(window, "crew-dialog-error")
        .downcast::<NSTextField>()
        .expect("room error");
    assert!(error
        .stringValue()
        .to_string()
        .contains("verify this change"));
    assert!(error.visibleRect().size.height >= 20.);
    capture(window, directory, "room-not-saved");
    send_key(window, "\u{1b}", 53, Mod::empty());
    press(window, "crew-discard");
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-refresh")));
    press(window, "crew-refresh");
}

pub(super) fn resume(window: &NSWindow, directory: &Path) {
    assert_eq!(
        control(window, "crew-write")
            .downcast::<NSTextView>()
            .expect("draft")
            .string()
            .to_string(),
        "@Sol Please check the forecast."
    );
    assert!(shortcut(window, "b", 11, true));
    let rail = control(window, "crew-list")
        .downcast::<NSTableView>()
        .expect("room rail");
    assert!(window.firstResponder().as_deref() == Some(&*rail));
    assert_eq!(rail.selectedRow(), 0);
    assert!(control(window, "crew-transcript")
        .downcast::<NSTextView>()
        .expect("transcript")
        .string()
        .to_string()
        .contains("scheduled for Friday"));
    capture(window, directory, "room-focus");
    press(window, "agents-workflows");
}
