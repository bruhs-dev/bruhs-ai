use super::*;
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSWindow};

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
    press(window, "crew-lead");
    let leads = control(window, "crew-leads")
        .downcast::<NSTableView>()
        .expect("eligible leads");
    assert_eq!(leads.numberOfRows(), 3);
    assert_eq!(leads.selectedRow(), 1);
    for key in ["crew-name", "crew-members", "crew-lead", "crew-review"] {
        let item = control(window, key);
        assert!(
            !item.isHidden() && item.visibleRect().size.height >= 20.,
            "{key} hidden behind lead choices"
        );
    }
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
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-lead")));
    press(window, "crew-lead");
    enter(window);
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "crew-lead")));
}
