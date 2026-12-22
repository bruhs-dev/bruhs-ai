use super::{control, enter, press, send_key, Mod};
use objc2_app_kit::{NSAccessibility, NSButton, NSWindow};

pub(super) fn check(window: &NSWindow, folder: Option<&std::path::Path>) {
    press(window, "settings-show-search");
    send_key(window, "word wrap", 13, Mod::empty());
    enter(window);
    let initial = control(window, "wrap-default");
    assert!(window.firstResponder().as_deref() == Some(initial.as_ref()));
    for key in ["wrap-off", "wrap-on", "wrap-default"] {
        press(window, key);
        let choice = control(window, key)
            .downcast::<NSButton>()
            .expect("word wrap");
        assert!(choice.title().to_string().contains('✓'));
        let label = choice
            .accessibilityLabel()
            .expect("spoken wrap setting")
            .to_string();
        assert!(
            label.starts_with("Word wrap, ") && label.ends_with(", selected"),
            "{label}"
        );
        if key == "wrap-off" {
            if let Some(dir) = folder {
                super::super::mac::save_window(window, &dir.join("wrap-compact.png"));
            }
        }
    }
    println!("AppKit compact Word wrap search, selected labels and restore passed");
}
