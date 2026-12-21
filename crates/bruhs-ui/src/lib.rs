//! Shared Bruhs typography, colors, rich documents and composer behavior.
//! [controls] provides Peel components. The optional `gpui` feature adds
//! the fallback desktop and mobile controls.

#[cfg(feature = "gpui")]
pub mod actions;
#[cfg(feature = "gpui")]
pub mod animated_number;
#[cfg(feature = "gpui")]
pub mod badge;
#[cfg(feature = "gpui")]
pub mod banner;
#[cfg(feature = "gpui")]
pub mod breadcrumb;
pub mod browser;
#[cfg(feature = "gpui")]
pub mod button;
pub mod calendar;
#[cfg(feature = "gpui")]
pub mod card;
#[cfg(feature = "gpui")]
pub mod checkbox;
#[cfg(feature = "device-clock")]
pub mod clock_format;
#[cfg(feature = "gpui")]
pub mod composer;
pub mod controls;
#[cfg(feature = "gpui")]
pub mod copy_feedback;
#[cfg(feature = "gpui")]
pub mod date_picker;
#[cfg(feature = "gpui")]
pub mod dialog;
pub mod diff;
#[cfg(feature = "gpui")]
pub mod disclosure;
#[cfg(feature = "gpui")]
pub mod dropdown;
#[cfg(feature = "gpui")]
pub mod empty_state;
#[cfg(feature = "gpui")]
pub mod eyebrow;
#[cfg(feature = "gpui")]
pub mod field;
pub mod icons;
pub mod input;
#[cfg(feature = "gpui")]
pub mod kbd;
#[cfg(feature = "gpui")]
pub mod line_chart;
#[cfg(feature = "gpui")]
pub mod menu_popover;
#[cfg(feature = "gpui")]
pub mod motion;
#[cfg(feature = "gpui")]
pub mod native_blur;
#[cfg(feature = "gpui")]
pub mod notice_stack;
#[cfg(feature = "gpui")]
pub mod page_header;
#[cfg(feature = "gpui")]
pub mod phone;
#[cfg(feature = "gpui")]
pub mod press;
#[cfg(feature = "gpui")]
pub mod resizable;
#[cfg(feature = "gpui")]
pub mod resize_handle;
#[cfg(feature = "gpui")]
pub mod root;
#[cfg(feature = "gpui")]
pub mod scroll;
pub mod shortcuts;
#[cfg(feature = "gpui")]
pub mod slider;
pub mod snooze;
#[cfg(feature = "gpui")]
pub mod spinner;
#[cfg(feature = "gpui")]
pub mod stepper;
#[cfg(feature = "gpui")]
pub mod switch;
#[cfg(feature = "gpui")]
pub mod tabs;
pub mod text;
#[cfg(feature = "gpui")]
pub mod text_field;
#[cfg(feature = "gpui")]
pub mod theme;
#[cfg(feature = "gpui")]
pub mod title_bar;
pub mod tokens;
#[cfg(feature = "gpui")]
pub mod tooltip;
#[cfg(feature = "gpui")]
pub mod touch;
#[cfg(feature = "gpui")]
pub mod zoom;

#[cfg(feature = "gpui")]
pub use icons::Icon;
pub use icons::IconName;
#[cfg(feature = "gpui")]
pub use input::{Sizable, Size, WindowExt};
#[cfg(feature = "gpui")]
pub use root::{FocusTrapElement, Root};
#[cfg(feature = "gpui")]
pub use theme::{ActiveTheme, Theme, ThemeMode};

/// Set up the Bruhs theme, in-app prompts, and key bindings for the window
/// root, text fields and text selection.
#[cfg(feature = "gpui")]
pub fn init(cx: &mut gpui::App) {
    cx.default_global::<Theme>();
    cx.set_prompt_builder(dialog::render_prompt);
    root::init(cx);
    input::init(cx);
    text::init(cx);
}
#[cfg(feature = "gpui")]
pub use title_bar::TitleBar;
