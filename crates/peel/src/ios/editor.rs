use crate::{
    edit::{self, Command, CommandHandler},
    Key,
};
use objc2::rc::Retained;
use objc2_foundation::{NSRange, NSString};
use objc2_ui_kit::{UITextInput, UITextRange, UITextView};
use std::{cell::Cell, ops::Range};

#[derive(Default)]
pub(super) struct Commands {
    pub handler: Cell<Option<CommandHandler>>,
    replacing: Cell<bool>,
}

pub(super) fn native_range(
    view: &UITextView,
    source: &str,
    range: Range<usize>,
) -> Option<Retained<UITextRange>> {
    let beginning = view.beginningOfDocument();
    let position = |byte| {
        view.positionFromPosition_offset(
            &beginning,
            isize::try_from(edit::to_utf16(source, byte)).ok()?,
        )
    };
    let start = position(range.start)?;
    let end = position(range.end)?;
    view.textRangeFromPosition_toPosition(&start, &end)
}

impl Commands {
    pub fn should_change(
        &self,
        key: Key,
        view: &UITextView,
        range: NSRange,
        text: &NSString,
    ) -> bool {
        let Some(handler) = self.handler.get() else {
            return true;
        };
        if self.replacing.get() || text.length() != 1 || view.markedTextRange().is_some() {
            return true;
        }
        let command = match text.to_string().as_str() {
            "\n" => Command::Enter,
            "\t" => Command::Tab,
            _ => return true,
        };
        let source = view.text().to_string();
        let bytes = |i| edit::from_utf16(&source, i);
        let selected = bytes(range.location)..bytes(range.location.saturating_add(range.length));
        let Some((edit, next)) = edit::resolve_command(handler, &source, selected, command) else {
            return true;
        };
        let Some(replacement) = native_range(view, &source, edit.range) else {
            return true;
        };
        self.replacing.set(true);
        view.replaceRange_withText(&replacement, &NSString::from_str(&edit.text));
        self.replacing.set(false);
        if view.text().to_string() == next {
            if let Some(selection) = native_range(view, &next, edit.selection) {
                view.setSelectedTextRange(Some(&selection));
            }
            super::send_edit(key, view, next);
        }
        false
    }
}

pub(super) fn reveal_caret_after_resize(view: &UITextView, resized: bool) {
    if !resized
        || !view.isFirstResponder()
        || view.isTracking()
        || view.isDecelerating()
        || view.markedTextRange().is_some()
    {
        return;
    }
    let Some(selection) = view.selectedTextRange().filter(|range| range.isEmpty()) else {
        return;
    };
    view.layoutIfNeeded();
    let caret = view.caretRectForPosition(&selection.end());
    let height = view.bounds().size.height;
    let mut offset = view.contentOffset();
    let top = caret.origin.y;
    let bottom = top + caret.size.height;
    if top < offset.y {
        offset.y = top;
    } else if bottom > offset.y + height {
        offset.y = (bottom - height).min(top);
    } else {
        return;
    }
    offset.y = offset
        .y
        .clamp(0., (view.contentSize().height - height).max(0.));
    view.setContentOffset(offset);
}
