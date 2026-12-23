use super::{
    control, enter, find_control, press, send_key, Mod, NSRange, NSString, NSTextField,
    NSTextInputClient, NSTextView,
};
use objc2_app_kit::{NSAccessibility, NSButton, NSWindow};
use objc2_foundation::NSSize;
pub(super) fn check(window: &NSWindow, folder: Option<&std::path::Path>) {
    if find_control(window, "booking-title").is_none() {
        press(window, "booking-toggle");
    }
    let field = control(window, "booking-title")
        .downcast::<NSTextField>()
        .expect("link title");
    assert!(window.makeFirstResponder(Some(&field)));
    let input = field
        .currentEditor()
        .expect("empty booking title editor")
        .downcast::<NSTextView>()
        .expect("field editor");
    // SAFETY: The fixture just focused its empty title field on the main thread.
    unsafe {
        input.insertText_replacementRange(&NSString::from_str("Local demo"), NSRange::new(0, 0));
    }
    press(window, "booking-create");
    let links = control(window, "booking-links");
    assert!(window.makeFirstResponder(Some(&links)));
    send_key(window, "\u{f701}", 125, Mod::Function);
    enter(window);
    super::super::local_inbox::type_field(window, "booking-name", "Ada");
    let capture = |file: &str| {
        if let Some(dir) = folder {
            super::super::mac::save_view(
                &window.contentView().expect("calendar content"),
                &dir.join(file),
            );
        }
    };
    let original = window.contentView().expect("window content").bounds().size;
    window.setContentSize(NSSize::new(620., 410.));
    let last = control(window, "booking-slot-5")
        .downcast::<NSButton>()
        .expect("sixth slot");
    assert!(NSAccessibility::accessibilityLabel(&*last)
        .is_some_and(|name| name.to_string().starts_with("Book ")));
    assert!(window.makeFirstResponder(Some(&last)));
    last.scrollRectToVisible(last.bounds());
    assert!(last.visibleRect().size.height >= last.bounds().size.height - 1.);
    capture("booking-short.png");
    window.setContentSize(original);
    capture("booking.png");
    press(window, "booking-slot-0");
    control(window, "booking-status");
    assert!(find_control(window, "booking-slot-0").is_none());
    capture("booking-confirmation.png");
    press(window, "booking-back");
}
