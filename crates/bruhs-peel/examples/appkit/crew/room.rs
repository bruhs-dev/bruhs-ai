use super::*;
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSWindow};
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
    let review = control(window, "crew-review");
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
        "crew-review",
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
    enter(window);
    let summary = control(window, "crew-review-text")
        .downcast::<NSTextView>()
        .expect("room summary");
    let text = summary.string().to_string();
    assert!(
        text.starts_with("Harvest plan") && text.ends_with("Lead\nAda"),
        "{text}"
    );
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-cancel")));
    capture(window, directory, "room-name-review");
    escape();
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

pub(super) fn review(window: &NSWindow, directory: &Path) {
    let members = control(window, "crew-members")
        .downcast::<NSTableView>()
        .expect("member checklist");
    for (index, name) in [(0, "Ada"), (1, "Sol")] {
        let checkbox = members
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("member")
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
    }
    capture(window, directory, "room-settings");
    check_layout(window);
    press(window, "crew-lead");
    let leads = control(window, "crew-leads")
        .downcast::<NSTableView>()
        .expect("eligible leads");
    assert_eq!(leads.numberOfRows(), 3);
    assert_eq!(leads.selectedRow(), 1);
    check_layout(window);
    capture(window, directory, "room-leads");
    for (index, name) in [(0, "No lead"), (1, "Ada"), (2, "Sol")] {
        let cell = leads
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("lead option");
        let announced = cell
            .subviews()
            .iter()
            .filter_map(|view| view.downcast::<NSTextField>().ok())
            .filter(|field| {
                !field.isHidden()
                    && field.isAccessibilityElement()
                    && !field.isAccessibilityHidden()
            })
            .filter_map(|field| field.accessibilityValue())
            .filter_map(|value| value.downcast::<objc2_foundation::NSString>().ok())
            .map(|value| value.to_string())
            .collect::<Vec<_>>();
        assert!(
            announced.iter().any(|label| label == name),
            "{name} missing from {announced:?}"
        );
        assert_eq!(
            announced.iter().any(|label| label == "Selected"),
            index == 1
        );
    }
    assert!(window.firstResponder().as_deref() == Some(&*leads));
    send_key(window, "\u{f701}", 125, Mod::empty());
    assert_eq!(leads.selectedRow(), 2);
    capture(window, directory, "room-leads-next");
    let size = window.contentView().expect("window content").frame().size;
    window.setContentSize(NSSize::new(390., 480.));
    capture(window, directory, "room-leads-compact");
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
    press(window, "crew-review");
    press(window, "crew-confirm");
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
