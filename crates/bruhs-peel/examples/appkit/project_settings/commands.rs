use super::*;
use objc2_app_kit::{NSAccessibility, NSWindow};
use objc2_foundation::NSSize;

pub(super) fn check(w: &NSWindow, dir: &Path) {
    const EDIT: &str = "settings-project-edit";
    const REMOVE: &str = "settings-project-remove";
    let focused = |key: &str| w.firstResponder().as_deref() == Some(&*control(w, key));
    let verify = |key: &str, caption: &str| {
        assert_eq!(
            control(w, key)
                .accessibilityLabel()
                .expect("command name")
                .to_string(),
            caption
        );
    };
    assert!(focused(EDIT));
    assert!(find_control(w, "settings-project-actions").is_none());
    assert!(find_control(w, "settings-environment-edit").is_none());
    verify(EDIT, "Edit Check orchard");
    verify(REMOVE, "Remove Check orchard");
    verify("settings-project-run", "Run Check orchard");
    verify("settings-environment-run", "Run Check environment");
    capture(w, dir, "saved");
    for (name, width, height) in [("wide", 1280., 900.), ("narrow", 880., 760.)] {
        w.setContentSize(NSSize::new(width, height));
        assert!(w.makeFirstResponder(Some(&control(w, EDIT))));
        capture(w, dir, &format!("{name}-saved"));
        send_key(w, "\t", 48, Mod::empty());
        assert!(focused(REMOVE));
        send_key(w, "\t", 48, Mod::Shift);
        assert!(focused(EDIT));
        send_key(w, "\t", 48, Mod::empty());
        send_key(w, " ", 49, Mod::empty());
        assert!(focused("script-cancel"));
        assert_eq!(
            control(w, "script-delete")
                .downcast::<objc2_app_kit::NSButton>()
                .expect("delete")
                .title()
                .to_string(),
            "Confirm delete"
        );
        capture(w, dir, &format!("{name}-confirm"));
        send_key(w, "\u{1b}", 53, Mod::empty());
        assert!(focused(REMOVE));
        send_key(w, "\t", 48, Mod::Shift);
        assert!(focused(EDIT));
    }
    send_key(w, " ", 49, Mod::empty());
    type_field(w, "script-preview", "https://example.invalid");
    press(w, "script-save");
    assert!(focused(EDIT));
    verify("settings-project-preview", "Preview Check orchard");
    capture(w, dir, "narrow-preview");
    w.setContentSize(NSSize::new(1280., 900.));
    capture(w, dir, "wide-preview");
    press(w, EDIT);
    println!("Project action rows checked direct buttons, accessible labels, Tab, Shift-Tab, Space, cancel, preview and focus");
}
