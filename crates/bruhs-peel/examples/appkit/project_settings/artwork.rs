use super::*;
use objc2_app_kit::{NSAccessibility, NSWindow};
use objc2_foundation::NSSize;

pub(super) fn check(w: &NSWindow, dir: &Path) {
    const OPEN: &str = "choose-project-emoji";
    const INPUT: &str = "custom-project-emoji";
    let value = |key: &str| {
        control(w, key)
            .downcast::<NSTextField>()
            .expect("project text")
            .stringValue()
            .to_string()
    };
    let pair = |name: &str| {
        capture(w, dir, &format!("wide-{name}"));
        w.setContentSize(NSSize::new(880., 760.));
        capture(w, dir, &format!("narrow-{name}"));
        w.setContentSize(NSSize::new(1280., 900.));
    };
    assert_eq!(value("project-heading-icon"), "OR");
    pair("selected");
    press(w, OPEN);
    assert!(find_control(w, "reset-project-icon").is_none());
    assert!(find_control(w, "choose-project-image").is_some());
    assert_eq!(
        control(w, "project-icon-rocket")
            .accessibilityLabel()
            .expect("spoken sample")
            .to_string(),
        "Choose 🚀"
    );
    pair("chooser");
    super::super::creation::type_field(w, INPUT, "Custom project emoji", "two");
    enter(w);
    assert_eq!(value("project-icon-error"), "Choose one emoji or symbol.");
    pair("invalid");
    super::super::creation::type_field(w, INPUT, "Custom project emoji", "  👩🏽‍💻  ");
    enter(w);
    assert!(w.firstResponder().as_deref() == Some(&*control(w, OPEN)));
    assert_eq!(value("project-heading-icon"), "👩🏽‍💻");
    assert_eq!(value("settings-project-icon"), "👩🏽‍💻");
    pair("chosen");
    press(w, OPEN);
    pair("reset");
    press(w, "reset-project-icon");
    assert_eq!(value("project-heading-icon"), "OR");
    type_field(w, "settings-project-name", "Orchard draft");
    press(w, OPEN);
    send_key(w, "\u{1b}", 53, Mod::empty());
    assert_eq!(value("settings-project-name"), "Orchard draft");
    assert!(w.firstResponder().as_deref() == Some(&*control(w, OPEN)));
    press(w, OPEN);
    press(w, "project-icon-rocket");
    assert_eq!(value("project-heading-icon"), "🚀");
    assert_eq!(value("settings-project-name"), "Orchard draft");
    println!("Project icon chooser checked keyboard validation, focus, reset, sample and retained name draft");
}
