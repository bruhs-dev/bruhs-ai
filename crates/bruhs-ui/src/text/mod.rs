//! Shared Markdown and HTML documents, selection and platform presentation.
mod attributed;
mod layout;
mod stream;
pub use attributed::Prose;
pub use layout::{CodePanel, Layout};
pub use stream::MarkdownStream;
pub mod diff;
pub mod document;
mod state;
#[cfg(feature = "test-support")]
pub mod work;
pub use document::Link;
pub use state::{TextFormat, TextPosition, TextViewState};

#[cfg(feature = "gpui")]
mod platform;
#[cfg(feature = "gpui")]
mod style;
#[cfg(feature = "gpui")]
mod view;
#[cfg(feature = "gpui")]
pub use platform::{init, CopySelection, TextSelection};
#[cfg(feature = "gpui")]
pub use style::TextViewStyle;
#[cfg(feature = "gpui")]
pub use view::TextView;

#[cfg(feature = "gpui")]
/// A user activated an allowed HTTP(S) link in a rendered document.
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = text, no_json)]
pub struct OpenWebLink(pub String);
