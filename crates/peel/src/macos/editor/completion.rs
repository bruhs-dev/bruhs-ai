use super::*;
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct Preview(RefCell<Option<Proposal>>);

struct Proposal {
    text: String,
    hint: Retained<Hint>,
    origin: NSRect,
}

fn suffix<'a>(view: &NSTextView, text: &'a str) -> Option<&'a str> {
    let range = view.selectedRange();
    if view.hasMarkedText() || range.length != 0 || range.location != view.string().length() {
        return None;
    }
    let source = view.string().to_string();
    text.strip_prefix(&source).filter(|s| !s.is_empty())
}

impl Preview {
    pub(super) fn sync(&self, editor: &Editor, proposal: Option<&str>) {
        if proposal.is_none() && self.0.borrow().is_none() {
            return;
        }
        let next = proposal.map(|text| Proposal {
            text: text.to_owned(),
            hint: editor.hint.clone(),
            origin: editor.hint.frame(),
        });
        self.0.replace(next);
        if proposal.is_some() {
            self.layout(&editor.view);
        } else {
            editor.view.setAccessibilityHelp(None);
        }
    }

    pub(super) fn layout(&self, view: &NSTextView) {
        let Ok(state) = self.0.try_borrow() else {
            return;
        };
        let Some(proposal) = state.as_ref() else {
            return;
        };
        let hint = &proposal.hint;
        let Some(rest) = suffix(view, &proposal.text) else {
            hint.setHidden(true);
            view.setAccessibilityHelp(None);
            return;
        };
        let mut frame = proposal.origin;
        let range = view.selectedRange();
        if range.location > 0 {
            let Some(window) = view.window() else {
                return;
            };
            // SAFETY: The selection is the validated end of this view. No output range is requested.
            let caret =
                unsafe { view.firstRectForCharacterRange_actualRange(range, std::ptr::null_mut()) };
            let rect = view.convertRect_fromView(window.convertRectFromScreen(caret), None);
            let end = frame.origin.x + frame.size.width;
            frame.origin.x = (rect.origin.x - 2.).max(frame.origin.x);
            frame.origin.y =
                rect.origin.y + (proposal.origin.origin.y - view.textContainerOrigin().y);
            frame.size.width = (end - frame.origin.x).max(0.);
            frame.size.height = rect.size.height.max(frame.size.height.min(24.));
            hint.setUsesSingleLineMode(true);
            hint.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        }
        hint.setStringValue(&NSString::from_str(rest));
        hint.setFrame(frame);
        hint.setHidden(frame.size.width < 4.);
        view.setAccessibilityHelp(Some(&NSString::from_str(&format!(
            "Suggested completion: {rest}. Press Tab to accept or Escape to dismiss."
        ))));
    }

    pub(super) fn accept(&self, view: &NSTextView) -> bool {
        let Some(rest) = self.0.borrow().as_ref().and_then(|proposal| {
            if proposal.hint.isHidden() {
                return None;
            }
            suffix(view, &proposal.text).map(NSString::from_str)
        }) else {
            return false;
        };
        let range = view.selectedRange();
        self.0.take();
        view.setAccessibilityHelp(None);
        view.breakUndoCoalescing();
        if let Some(undo) = view.undoManager() {
            if undo.groupsByEvent()
                && undo.groupingLevel() == 1
                && !undo.isUndoing()
                && !undo.isRedoing()
            {
                undo.endUndoGrouping();
                undo.beginUndoGrouping();
            }
        }
        // SAFETY: The selection is collapsed at the checked UTF-16 end of this editor and the payload is an NSString.
        unsafe {
            view.insertText_replacementRange(&rest, range);
        }
        view.breakUndoCoalescing();
        true
    }
}
