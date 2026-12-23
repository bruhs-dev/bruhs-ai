//! Peel is a retained Rust UI runtime. A view describes controls, and actions
//! mutate the model. The same [Session] accepts input from tests and AppKit.
//!
//! ```
//! use peel::*;
//! struct Counter(u32);
//! impl App for Counter {
//!     type Action = ();
//!     fn view(&self) -> View<()> {
//!         column([label("value", self.0.to_string()), button("add", "Add", ())])
//!     }
//!     fn update(&mut self, (): (), _: &mut Context<()>) { self.0 += 1; }
//! }
//! let mut ui = Session::new(Counter(0), 300., 200.);
//! ui.input("add", Input::Activate);
//! assert_eq!(ui.model().0, 1);
//! ```
pub mod edit;
pub mod reference;
#[cfg(all(
    feature = "native",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
mod search;
mod style;
pub use style::*;
mod text;
pub use text::*;
#[cfg(any(test, all(feature = "native", target_os = "windows")))]
mod dib;
mod transfer;
pub use transfer::{ImageFormat, PastedImage, Transfer};
mod drawing;
#[cfg(any(test, all(feature = "native", target_os = "macos")))]
mod retained;
pub use drawing::*;
mod scene;
pub use scene::*;
mod secure;
pub use secure::{secure_input, FieldChange, SecretText};
mod list;
mod runtime;
mod view;
pub use list::*;
pub use runtime::*;
pub use view::*;

#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "native"))]
mod apple_alert;
#[cfg(all(target_os = "macos", feature = "native"))]
mod macos;

#[cfg(all(target_os = "macos", feature = "native"))]
/// Read the application color scheme before creating a window. Returns
/// `None` off the main thread or if AppKit cannot match an appearance.
pub fn system_dark() -> Option<bool> {
    use objc2_app_kit::{NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication};
    use objc2_foundation::{MainThreadMarker, NSArray};

    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    // SAFETY: AppKit owns these immutable appearance names for the process lifetime.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[light, dark]);
    app.effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&names)
        .map(|name| &*name == dark)
}

#[cfg(all(target_os = "macos", feature = "test-support"))]
/// Draw Peel windows as key and main without activating the app, so a check
/// can capture the active appearance while another app keeps focus. Call it
/// before [`run`]; the window opens behind other apps.
pub fn assume_key_window(on: bool) {
    macos::ASSUME_KEY.store(on, std::sync::atomic::Ordering::Relaxed);
}

mod web;
pub use web::{WebAppearance, WebOptions, WebSession};

#[cfg(all(target_os = "ios", feature = "native"))]
mod ios;

#[cfg(all(target_os = "ios", feature = "native"))]
/// UIKit's current Dynamic Type multiplier on the window thread.
pub fn ios_text_scale() -> f64 {
    ios::text_scale()
}

#[cfg(all(target_os = "ios", feature = "native"))]
pub fn ios_keyboard_visible() -> bool {
    ios::keyboard_visible()
}

#[cfg(all(target_os = "ios", feature = "native", feature = "test-support"))]
thread_local! {
    static TEST_BOARD: std::cell::RefCell<Option<objc2::rc::Retained<objc2_ui_kit::UIPasteboard>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(all(target_os = "ios", feature = "native", feature = "test-support"))]
pub fn open_test_url(url: &str) -> bool {
    ios::open_test_url(url)
}

#[cfg(all(target_os = "ios", feature = "native", feature = "test-support"))]
pub fn set_test_pasteboard(board: Option<objc2::rc::Retained<objc2_ui_kit::UIPasteboard>>) {
    TEST_BOARD.replace(board);
}

#[cfg(all(target_os = "ios", feature = "native"))]
/// Write a user-selected text fragment to the system pasteboard on the UI thread.
pub fn copy_text(text: &str) {
    objc2_foundation::MainThreadMarker::new().expect("copy from a UI action");
    let value = objc2_foundation::NSString::from_str(text);
    #[cfg(feature = "test-support")]
    let board = TEST_BOARD
        .with_borrow(Clone::clone)
        .unwrap_or_else(objc2_ui_kit::UIPasteboard::generalPasteboard);
    #[cfg(not(feature = "test-support"))]
    let board = objc2_ui_kit::UIPasteboard::generalPasteboard();
    // SAFETY: The caller is on the main thread and the setter copies its input.
    unsafe { board.setString(Some(&value)) };
}

#[cfg(all(target_os = "linux", feature = "native"))]
mod linux;
#[cfg(all(target_os = "windows", feature = "native"))]
mod windows;

/// Open one window on the main thread. Headless builds return an error.
pub fn run<M: App>(title: &str, width: u16, height: u16, model: M) -> std::io::Result<()> {
    #[cfg(all(target_os = "macos", feature = "native"))]
    {
        macos::run(title, width, height, model)
    }
    #[cfg(all(target_os = "ios", feature = "native"))]
    {
        ios::run(title, width, height, model)
    }
    #[cfg(all(target_os = "linux", feature = "native"))]
    {
        linux::run(title, width, height, model)
    }
    #[cfg(all(target_os = "windows", feature = "native"))]
    {
        windows::run(title, width, height, model)
    }
    #[cfg(not(all(
        any(
            target_os = "macos",
            target_os = "ios",
            target_os = "linux",
            target_os = "windows"
        ),
        feature = "native"
    )))]
    {
        let _ = (title, width, height, model);
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Peel requires a supported platform and the native feature",
        ))
    }
}
