use super::{TextFormat, TextViewState};
use gpui::{actions, App, ClipboardItem, Context, Global, KeyBinding, WeakEntity};

actions!(text_view, [CopySelection]);

impl TextViewState {
    pub fn markdown(source: &str, _cx: &mut Context<'_, Self>) -> Self {
        Self::new(TextFormat::Markdown, source)
    }

    pub fn html(source: &str, _cx: &mut Context<'_, Self>) -> Self {
        Self::new(TextFormat::Html, source)
    }

    /// Show `source`. The whole text is parsed again: a streamed document
    /// always matches one parsed fresh, and parsing is cheap next to laying
    /// the text out.
    pub fn set_text(&mut self, source: &str, cx: &mut Context<'_, Self>) {
        if self.replace(source) {
            cx.notify();
        }
    }

    /// Append `more` to the source, as a stream does.
    pub fn push_str(&mut self, more: &str, cx: &mut Context<'_, Self>) {
        if more.is_empty() {
            return;
        }
        let source = format!("{}{more}", self.source());
        self.set_text(&source, cx);
    }

    pub fn clear_selection(&mut self, cx: &mut Context<'_, Self>) {
        if self.selection.take().is_some() {
            cx.notify();
        }
    }
}

#[derive(Default)]
struct ActiveSelection(Option<WeakEntity<TextViewState>>);

impl Global for ActiveSelection {}

pub(super) fn make_active(state: &gpui::Entity<TextViewState>, cx: &mut App) {
    let previous = cx
        .try_global::<ActiveSelection>()
        .and_then(|active| active.0.clone());
    if let Some(previous) = previous.and_then(|weak| weak.upgrade()) {
        if previous != *state {
            previous.update(cx, |previous, cx| previous.clear_selection(cx));
        }
    }
    cx.set_global(ActiveSelection(Some(state.downgrade())));
}

/// The app's text selection.
pub struct TextSelection;

impl TextSelection {
    /// The text selected in any text view of the app, or an empty string.
    pub fn selected_text(_window: &mut gpui::Window, cx: &mut App) -> String {
        Self::current(cx)
    }

    fn current(cx: &App) -> String {
        cx.try_global::<ActiveSelection>()
            .and_then(|active| active.0.clone())
            .and_then(|weak| weak.upgrade())
            .map(|state| state.read(cx).selected_text())
            .unwrap_or_default()
    }
}

/// Bind ⌘C / Ctrl-C to copy the selected text. Fields that edit text bind
/// their own copy deeper in the key context, so theirs wins while one has
/// focus.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", CopySelection, Some("Root")),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-c", CopySelection, Some("Root")),
    ]);
    let copy = |cx: &mut App| {
        let text = TextSelection::current(cx);
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    };
    cx.on_action(move |_: &CopySelection, cx: &mut App| copy(cx));
    cx.on_action(move |_: &crate::input::Copy, cx: &mut App| copy(cx));
}
