//! What AppKit reports and draws for shared control semantics.
use super::mac::control;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCheckBoxRole, NSAccessibilityToggleSubrole, NSButton,
    NSControl, NSWindow,
};
use objc2_foundation::NSNumber;

fn button(window: &NSWindow, key: &str) -> Retained<NSButton> {
    control(window, key).downcast::<NSButton>().expect("button")
}

/// Exactly `selected` of these choices is announced as pressed.
pub(super) fn check_selected(window: &NSWindow, keys: &[&str], selected: &str) {
    for key in keys {
        let choice = button(window, key);
        // SAFETY: AppKit owns these constant names.
        let (role, subrole) =
            unsafe { (NSAccessibilityCheckBoxRole, NSAccessibilityToggleSubrole) };
        assert_eq!(choice.accessibilityRole().as_deref(), Some(role), "{key}");
        assert_eq!(
            choice.accessibilitySubrole().as_deref(),
            Some(subrole),
            "{key}"
        );
        let value = choice
            .accessibilityValue()
            .and_then(|value| value.downcast::<NSNumber>().ok())
            .map(|value| value.boolValue());
        assert_eq!(value, Some(*key == selected), "{key}");
    }
}

/// A name or layout hint leaves the control its theme font.
pub(super) fn check_theme_font(window: &NSWindow, key: &str, plain: &str) {
    let font = |key| {
        let font = control(window, key)
            .downcast::<NSControl>()
            .expect("text control")
            .font()
            .expect("control font");
        (font.fontName().to_string(), font.pointSize())
    };
    assert_eq!(font(key), font(plain), "{key} lost the theme font");
}

/// A named button looks like the unnamed one beside it.
pub(super) fn check_named_button(window: &NSWindow, key: &str, plain: &str) {
    check_theme_font(window, key, plain);
    assert!(button(window, plain).isBordered(), "{plain}");
    assert!(button(window, key).isBordered(), "{key} lost its frame");
}
